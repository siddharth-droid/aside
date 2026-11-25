//! Universal OpenAI-compatible chat completions client (OpenAI, OpenRouter, Ollama, Custom, DeepSeek).
//! Supports streaming, base64 PNG screen captures (with Show Me grounding), Tavily web search, and one-shot completions.

use std::time::Duration;

use serde_json::{Value, json};

use super::sse::{SseReader, error_message};
use super::vision::PROMPT_VISION;
use super::{BoxFuture, Message, Provider, Role, deepseek, env_key, local_date, tavily};

const MAX_SEARCHES: usize = 2;
const HOLD_CHARS: usize = 120;

pub struct OpenAiCompat {
    client: reqwest::Client,
    label: String,
    base_url: String,
    model: String,
    api_key: Option<String>,
    on_status: Box<dyn Fn(&str) + Send + Sync>,
    on_clear: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct ToolCall {
    id: String,
    name: String,
    arguments: String,
}

enum Turn {
    Answer(String),
    ToolCalls {
        content: String,
        calls: Vec<ToolCall>,
        streamed: bool,
    },
}

impl OpenAiCompat {
    pub fn new(
        label: impl Into<String>,
        base_url: String,
        model: String,
        api_key: Option<String>,
        on_status: Box<dyn Fn(&str) + Send + Sync>,
        on_clear: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self {
            client,
            label: label.into(),
            base_url,
            model,
            api_key,
            on_status,
            on_clear,
        }
    }

    async fn stream(
        &self,
        history: &[Message],
        extra_system: &str,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let has_image = history.iter().any(|m| m.image.is_some());
        let tavily_key = if has_image {
            None
        } else {
            crate::credentials::read_tavily_key().or_else(|| env_key("TAVILY_API_KEY"))
        };

        let mut system = deepseek::system_prompt(&local_date(), tavily_key.is_some());
        if has_image {
            system.push_str(PROMPT_VISION);
        }
        system.push_str(extra_system);

        let mut messages = vec![json!({ "role": "system", "content": system })];
        messages.extend(history.iter().map(|message| match (message.role, &message.image) {
            (Role::User, Some(png)) => json!({
                "role": "user",
                "content": [
                    { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{png}") } },
                    { "type": "text", "text": message.text },
                ],
            }),
            (Role::User, None) => json!({ "role": "user", "content": message.text }),
            (Role::Assistant, _) => json!({ "role": "assistant", "content": message.text }),
        }));

        let mut searches = 0;
        loop {
            let offer_tools = tavily_key.is_some() && searches < MAX_SEARCHES;
            match self.complete_stream(&messages, offer_tools, on_chunk).await? {
                Turn::Answer(reply) if reply.is_empty() => {
                    return Err(format!("{} returned an empty reply.", self.label));
                }
                Turn::Answer(reply) => return Ok(reply),
                Turn::ToolCalls { content, calls, streamed } => {
                    let Some(tavily_key) = tavily_key.as_deref() else {
                        return Err(format!("{} asked for a tool that was not offered.", self.label));
                    };
                    if streamed {
                        (self.on_clear)();
                    }
                    let tool_calls: Vec<Value> = calls
                        .iter()
                        .map(|call| {
                            json!({
                                "id": call.id,
                                "type": "function",
                                "function": { "name": call.name, "arguments": call.arguments },
                            })
                        })
                        .collect();
                    messages.push(json!({
                        "role": "assistant",
                        "content": if content.is_empty() { Value::Null } else { json!(content) },
                        "tool_calls": tool_calls,
                    }));

                    for call in &calls {
                        let result = if searches >= MAX_SEARCHES {
                            "Search limit reached. Answer with what you have.".to_string()
                        } else {
                            searches += 1;
                            self.run_search(tavily_key, call).await
                        };
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": call.id,
                            "content": result,
                        }));
                    }
                }
            }
        }
    }

    async fn run_search(&self, tavily_key: &str, call: &ToolCall) -> String {
        if call.name != "web_search" {
            return format!("Unknown tool: {}", call.name);
        }
        let query = serde_json::from_str::<Value>(&call.arguments)
            .ok()
            .and_then(|args| args["query"].as_str().map(str::to_owned))
            .filter(|q| !q.trim().is_empty());
        let Some(query) = query else {
            return "Search failed: the tool call had no query.".into();
        };

        (self.on_status)(&format!("Searching for \"{query}\""));
        match tavily::search(&self.client, tavily_key, &query).await {
            Ok(results) => serde_json::to_string(&results).unwrap_or_default(),
            Err(err) => format!("Search failed: {err}"),
        }
    }

    async fn complete_stream(
        &self,
        messages: &[Value],
        offer_tools: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Turn, String> {
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "stream": true,
        });
        if offer_tools {
            body["tools"] = json!([{
                "type": "function",
                "function": {
                    "name": "web_search",
                    "description": "Search the web for current information.",
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "The search query." }
                        },
                        "required": ["query"],
                    },
                },
            }]);
        }

        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut req = self.client.post(&url).header("Content-Type", "application/json");
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let response = req
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| format!("Could not reach {}: {err}", self.label))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!("{} error ({status}): {}", self.label, error_message(&text)));
        }

        let mut events = SseReader::new(response);
        let mut reply = String::new();
        let mut calls: Vec<ToolCall> = Vec::new();
        let mut held = String::new();
        let mut released = !offer_tools;
        let mut streamed = false;

        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let chunk: Value = serde_json::from_str(&data)
                .map_err(|_| format!("{} sent an unreadable stream event.", self.label))?;
            if chunk.get("error").is_some() {
                return Err(format!("{} error: {}", self.label, error_message(&data)));
            }
            let choice = &chunk["choices"][0];
            if let Some(text) = choice["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
                reply.push_str(text);
                if released {
                    on_chunk(text);
                    streamed = true;
                } else if calls.is_empty() {
                    held.push_str(text);
                    if held.chars().count() >= HOLD_CHARS {
                        on_chunk(&held);
                        held.clear();
                        released = true;
                        streamed = true;
                    }
                }
            }
            for fragment in choice["delta"]["tool_calls"].as_array().into_iter().flatten() {
                let index = fragment["index"].as_u64().unwrap_or(0) as usize;
                if calls.len() <= index {
                    calls.resize_with(index + 1, ToolCall::default);
                }
                let call = &mut calls[index];
                if let Some(id) = fragment["id"].as_str() {
                    call.id.push_str(id);
                }
                if let Some(name) = fragment["function"]["name"].as_str() {
                    call.name.push_str(name);
                }
                if let Some(arguments) = fragment["function"]["arguments"].as_str() {
                    call.arguments.push_str(arguments);
                }
            }
        }

        if calls.is_empty() {
            if !held.is_empty() {
                on_chunk(&held);
            }
            Ok(Turn::Answer(reply))
        } else {
            Ok(Turn::ToolCalls { content: reply, calls, streamed })
        }
    }

    async fn complete_once(&self, system: &str, user: &str) -> Result<String, String> {
        let messages = vec![
            json!({ "role": "system", "content": system }),
            json!({ "role": "user", "content": user }),
        ];
        match self.complete_stream(&messages, false, &mut |_| {}).await? {
            Turn::Answer(reply) if !reply.is_empty() => Ok(reply),
            _ => Err(format!("{} returned an empty reply.", self.label)),
        }
    }
}

impl Provider for OpenAiCompat {
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        extra_system: &'a str,
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.stream(history, extra_system, on_chunk))
    }

    fn complete<'a>(&'a self, system: &'a str, user: &'a str) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.complete_once(system, user))
    }
}
