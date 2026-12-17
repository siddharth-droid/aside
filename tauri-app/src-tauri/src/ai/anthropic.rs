//! Native Anthropic Claude Messages API client (streaming + vision captures + MCP/web tool calls + one-shot completion).

use std::time::Duration;

use serde_json::{Value, json};
use tauri::AppHandle;

use super::sse::{SseReader, error_message};
use super::tools::{MAX_TOOL_ROUNDS, ToolRunner};
use super::vision::PROMPT_VISION;
use super::{BoxFuture, Message, Provider, Role, deepseek, local_date};

const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2023-06-01";

pub struct Anthropic {
    app: AppHandle,
    client: reqwest::Client,
    api_key: String,
    model: String,
    on_status: Box<dyn Fn(&str) + Send + Sync>,
    on_clear: Box<dyn Fn() + Send + Sync>,
}

struct ClaudeToolCall {
    id: String,
    name: String,
    input_json: String,
}

enum ClaudeTurn {
    Answer(String),
    ToolUse {
        text: String,
        calls: Vec<ClaudeToolCall>,
    },
}

impl Anthropic {
    pub fn new(
        app: AppHandle,
        api_key: String,
        model: String,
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
            model,
            on_status,
            on_clear,
        }
    }

    async fn stream_turn(
        &self,
        messages: &[Value],
        system: &str,
        tools: &[Value],
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<ClaudeTurn, String> {
        let mut body = json!({
            "model": self.model,
            "max_tokens": 1024,
            "system": system,
            "messages": messages,
            "stream": true,
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools.to_vec());
        }

        let response = self
            .client
            .post(ENDPOINT)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| format!("Could not reach Claude: {err}"))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!("Claude API error ({status}): {}", error_message(&text)));
        }

        let mut events = SseReader::new(response);
        let mut reply = String::new();
        let mut calls: Vec<ClaudeToolCall> = Vec::new();
        let mut active_tool_idx: Option<usize> = None;

        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let event: Value = match serde_json::from_str(&data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            match event["type"].as_str() {
                Some("content_block_start") => {
                    if event["content_block"]["type"].as_str() == Some("tool_use") {
                        let id = event["content_block"]["id"].as_str().unwrap_or_default().to_string();
                        let name = event["content_block"]["name"].as_str().unwrap_or_default().to_string();
                        calls.push(ClaudeToolCall {
                            id,
                            name,
                            input_json: String::new(),
                        });
                        active_tool_idx = Some(calls.len() - 1);
                    } else {
                        active_tool_idx = None;
                    }
                }
                Some("content_block_delta") => match event["delta"]["type"].as_str() {
                    Some("text_delta") | None => {
                        if let Some(text) = event["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                            reply.push_str(text);
                            on_chunk(text);
                        }
                    }
                    Some("input_json_delta") => {
                        if let (Some(idx), Some(partial)) = (active_tool_idx, event["delta"]["partial_json"].as_str()) {
                            calls[idx].input_json.push_str(partial);
                        }
                    }
                    _ => {}
                },
                Some("content_block_stop") => {
                    active_tool_idx = None;
                }
                Some("error") => {
                    return Err(format!("Claude API error: {}", error_message(&data)));
                }
                Some("message_stop") => break,
                _ => {}
            }
        }

        if !calls.is_empty() {
            Ok(ClaudeTurn::ToolUse { text: reply, calls })
        } else if reply.is_empty() {
            Err("Claude returned an empty reply.".into())
        } else {
            Ok(ClaudeTurn::Answer(reply))
        }
    }

    async fn answer(
        &self,
        history: &[Message],
        extra_system: &str,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let has_image = history.iter().any(|m| m.image.is_some());
        let runner = ToolRunner::prepare(self.app.clone(), !has_image).await;

        let mut system = deepseek::system_prompt(&local_date(), runner.has_web_search());
        if has_image {
            system.push_str(PROMPT_VISION);
        }
        system.push_str(&runner.prompt_hint());
        system.push_str(extra_system);

        let mut messages: Vec<Value> = history
            .iter()
            .map(|message| match (message.role, &message.image) {
                (Role::User, Some(png)) => json!({
                    "role": "user",
                    "content": [
                        {
                            "type": "image",
                            "source": { "type": "base64", "media_type": "image/png", "data": png },
                        },
                        { "type": "text", "text": message.text },
                    ],
                }),
                (Role::User, None) => json!({ "role": "user", "content": message.text }),
                (Role::Assistant, _) => json!({ "role": "assistant", "content": message.text }),
            })
            .collect();

        let tools_json = runner.anthropic_tools();
        let mut rounds = 0;
        loop {
            let offered = if runner.has_any() && rounds < MAX_TOOL_ROUNDS {
                tools_json.as_slice()
            } else {
                &[]
            };
            match self.stream_turn(&messages, &system, offered, on_chunk).await? {
                ClaudeTurn::Answer(reply) => return Ok(reply),
                ClaudeTurn::ToolUse { text, calls } => {
                    if !text.is_empty() {
                        (self.on_clear)();
                    }
                    let mut assistant_blocks = Vec::new();
                    if !text.is_empty() {
                        assistant_blocks.push(json!({ "type": "text", "text": text }));
                    }
                    for call in &calls {
                        let input: Value = serde_json::from_str(&call.input_json).unwrap_or_else(|_| json!({}));
                        assistant_blocks.push(json!({
                            "type": "tool_use",
                            "id": call.id,
                            "name": call.name,
                            "input": input,
                        }));
                    }
                    messages.push(json!({ "role": "assistant", "content": assistant_blocks }));

                    let mut result_blocks = Vec::new();
                    for call in &calls {
                        let result = if rounds >= MAX_TOOL_ROUNDS {
                            "Tool limit reached. Answer with what you have.".to_string()
                        } else {
                            rounds += 1;
                            runner
                                .execute(&self.client, &call.name, &call.input_json, &*self.on_status)
                                .await
                        };
                        result_blocks.push(json!({
                            "type": "tool_result",
                            "tool_use_id": call.id,
                            "content": result,
                        }));
                    }
                    messages.push(json!({ "role": "user", "content": result_blocks }));
                }
            }
        }
    }

    async fn complete_once(&self, system: &str, user: &str) -> Result<String, String> {
        let messages = [json!({ "role": "user", "content": user })];
        match self.stream_turn(&messages, system, &[], &mut |_| {}).await? {
            ClaudeTurn::Answer(reply) => Ok(reply),
            ClaudeTurn::ToolUse { .. } => Err("Claude returned an empty reply.".into()),
        }
    }
}

impl Provider for Anthropic {
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        extra_system: &'a str,
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.answer(history, extra_system, on_chunk))
    }

    fn complete<'a>(&'a self, system: &'a str, user: &'a str) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.complete_once(system, user))
    }
}
