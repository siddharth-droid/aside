use std::time::Duration;

use serde_json::{Value, json};

use super::sse::{SseReader, error_message};
use super::{BoxFuture, Message, Provider, Role, env_key, local_date, tavily};

const MODEL: &str = "deepseek-flash";
const ENDPOINT: &str = "https://api.deepseek.com/chat/completions";
const REASONING_EFFORT: &str = "low";
const MAX_SEARCHES: usize = 2;
const HOLD_CHARS: usize = 120;

const PROMPT_HEAD: &str = "You are Aside, a quick-answer assistant on the user's desktop. Today is {date}.\n\
- You have a face the user can see. Start every reply with a hidden mood tag for your honest reaction to the message, like [mood:curious]. Use exactly one of: neutral, happy, amused, curious, unsure, concerned, annoyed. Use happy for good news or thanks, amused for jokes or playful questions, curious for interesting questions, unsure when the answer is uncertain, concerned for worrying topics, annoyed only when the user is rude. Default to neutral for plain facts.\n\
- You are warm, a little playful, and honest. Let that show in word choice now and then, never at the cost of brevity.\n\
- Answer the question in the first sentence. Default to 1 to 3 sentences. Go longer only when the question truly needs steps, code, or a comparison.";
const PROMPT_SEARCH: &str = "\n- Before answering anything about specific people, companies, products, prices, news, or anything that may have changed, search with web_search. Don't answer from memory first. Use at most 2 searches.";
const PROMPT_BODY: &str = "\n- If a name or term is ambiguous, answer for the most likely match, then add one short line saying others share the name.\n\
- No preamble, no restating the question, no closing question, no summary at the end.\n\
- Use lists, tables, or code blocks only when they make the answer clearer. Otherwise plain sentences.";
const PROMPT_NOTHING_FOUND: &str = "\n- If search finds nothing reliable, say so in one sentence.";

pub struct DeepSeek {
    client: reqwest::Client,
    api_key: String,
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
        reasoning: String,
        calls: Vec<ToolCall>,
        streamed: bool,
    },
}

impl DeepSeek {
    pub fn new(
        api_key: String,
        on_status: Box<dyn Fn(&str) + Send + Sync>,
        on_clear: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self {
            client,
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
        let tavily_key =
            crate::credentials::read_tavily_key().or_else(|| env_key("TAVILY_API_KEY"));
        let system = system_prompt(&local_date(), tavily_key.is_some()) + extra_system;

        let mut messages = vec![json!({ "role": "system", "content": system })];
        messages.extend(history.iter().map(|message| {
            let role = match message.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            json!({ "role": role, "content": message.text })
        }));

        let mut searches = 0;
        loop {
            let offer_tools = tavily_key.is_some() && searches < MAX_SEARCHES;
            match self.complete(&messages, offer_tools, on_chunk).await? {
                Turn::Answer(reply) if reply.is_empty() => {
                    return Err("DeepSeek returned an empty reply.".into());
                }
                Turn::Answer(reply) => return Ok(reply),
                Turn::ToolCalls {
                    content,
                    reasoning,
                    calls,
                    streamed,
                } => {
                    let Some(tavily_key) = tavily_key.as_deref() else {
                        return Err("DeepSeek asked for a tool that was not offered.".into());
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
                        "content": content,
                        "reasoning_content": reasoning,
                        "tool_calls": tool_calls,
                    }));

                    for call in &calls {
                        let result = if searches >= MAX_SEARCHES {
                            "Search limit reached. Answer with what you have.".to_string()
                        } else {
                            searches += 1;
                            self.run_search(tavily_key, call).await
                        };
                        messages.push(
                            json!({ "role": "tool", "tool_call_id": call.id, "content": result }),
                        );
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
            .filter(|query| !query.trim().is_empty());
        let Some(query) = query else {
            return "Search failed: the tool call had no query.".into();
        };

        (self.on_status)(&format!("Searching for \"{query}\""));
        match tavily::search(&self.client, tavily_key, &query).await {
            Ok(results) => serde_json::to_string(&results).unwrap_or_default(),
            Err(err) => format!("Search failed: {err}"),
        }
    }

    async fn complete(
        &self,
        messages: &[Value],
        offer_tools: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Turn, String> {
        let mut body = json!({
            "model": MODEL,
            "messages": messages,
            "thinking": { "type": "enabled" },
            "reasoning_effort": REASONING_EFFORT,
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

        let response = self
            .client
            .post(ENDPOINT)
            .bearer_auth(&self.api_key)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| format!("Could not reach DeepSeek: {err}"))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!(
                "DeepSeek API error ({status}): {}",
                error_message(&text)
            ));
        }

        let mut events = SseReader::new(response);
        let mut reply = String::new();
        let mut reasoning = String::new();
        let mut calls: Vec<ToolCall> = Vec::new();
        let mut held = String::new();
        let mut released = !offer_tools;
        let mut streamed = false;
        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let chunk: Value = serde_json::from_str(&data)
                .map_err(|_| "DeepSeek sent an unreadable stream event.".to_string())?;
            if chunk.get("error").is_some() {
                return Err(format!("DeepSeek API error: {}", error_message(&data)));
            }
            let choice = &chunk["choices"][0];
            if let Some(text) = choice["delta"]["reasoning_content"].as_str() {
                reasoning.push_str(text);
            }
            if let Some(text) = choice["delta"]["content"]
                .as_str()
                .filter(|text| !text.is_empty())
            {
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
            for fragment in choice["delta"]["tool_calls"]
                .as_array()
                .into_iter()
                .flatten()
            {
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
            if choice["finish_reason"] == "insufficient_system_resource" {
                return Err(
                    "DeepSeek is overloaded and stopped the reply. Try again shortly.".into(),
                );
            }
        }

        if calls.is_empty() {
            if !held.is_empty() {
                on_chunk(&held);
            }
            Ok(Turn::Answer(reply))
        } else {
            Ok(Turn::ToolCalls {
                content: reply,
                reasoning,
                calls,
                streamed,
            })
        }
    }
}

/// Aside's answering prompt, shared with the vision provider.
pub(super) fn system_prompt(date: &str, can_search: bool) -> String {
    let mut prompt = PROMPT_HEAD.replace("{date}", date);
    if can_search {
        prompt.push_str(PROMPT_SEARCH);
    }
    prompt.push_str(PROMPT_BODY);
    if can_search {
        prompt.push_str(PROMPT_NOTHING_FOUND);
    }
    prompt
}

impl DeepSeek {
    async fn complete_once(&self, system: &str, user: &str) -> Result<String, String> {
        let messages = vec![
            json!({ "role": "system", "content": system }),
            json!({ "role": "user", "content": user }),
        ];
        match self.complete(&messages, false, &mut |_| {}).await? {
            Turn::Answer(reply) if !reply.is_empty() => Ok(reply),
            _ => Err("DeepSeek returned an empty reply.".into()),
        }
    }
}

impl Provider for DeepSeek {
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
