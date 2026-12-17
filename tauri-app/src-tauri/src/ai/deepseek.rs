use std::time::Duration;

use serde_json::{Value, json};
use tauri::AppHandle;

use super::sse::{SseReader, error_message};
use super::tools::{MAX_TOOL_ROUNDS, ToolRunner};
use super::{BoxFuture, Message, Provider, Role, local_date};

const MODEL: &str = "deepseek-flash";
const ENDPOINT: &str = "https://api.deepseek.com/chat/completions";
const REASONING_EFFORT: &str = "low";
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
    app: AppHandle,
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
        app: AppHandle,
        api_key: String,
        on_status: Box<dyn Fn(&str) + Send + Sync>,
        on_clear: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self {
            app,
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
        let runner = ToolRunner::prepare(self.app.clone(), true).await;
        let system = system_prompt(&local_date(), runner.has_web_search())
            + &runner.prompt_hint()
            + extra_system;

        let mut messages = vec![json!({ "role": "system", "content": system })];
        messages.extend(history.iter().map(|message| {
            let role = match message.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            json!({ "role": role, "content": message.text })
        }));

        let tools_json = runner.openai_tools();
        let mut rounds = 0;
        loop {
            let offered = if runner.has_any() && rounds < MAX_TOOL_ROUNDS {
                tools_json.as_slice()
            } else {
                &[]
            };
            match self.complete(&messages, offered, on_chunk).await? {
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
                    if !runner.has_any() {
                        return Err("DeepSeek asked for a tool that was not offered.".into());
                    }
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
                        let result = if rounds >= MAX_TOOL_ROUNDS {
                            "Tool limit reached. Answer with what you have.".to_string()
                        } else {
                            rounds += 1;
                            runner
                                .execute(&self.client, &call.name, &call.arguments, &*self.on_status)
                                .await
                        };
                        messages.push(
                            json!({ "role": "tool", "tool_call_id": call.id, "content": result }),
                        );
                    }
                }
            }
        }
    }

    async fn complete(
        &self,
        messages: &[Value],
        tools: &[Value],
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Turn, String> {
        let offer_tools = !tools.is_empty();
        let mut body = json!({
            "model": MODEL,
            "messages": messages,
            "thinking": { "type": "enabled" },
            "reasoning_effort": REASONING_EFFORT,
            "stream": true,
        });
        if offer_tools {
            body["tools"] = Value::Array(tools.to_vec());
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
        match self.complete(&messages, &[], &mut |_| {}).await? {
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
