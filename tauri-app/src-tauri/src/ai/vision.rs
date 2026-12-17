//! Answers questions about a captured screen region, through any OpenAI-compatible chat endpoint
//! that accepts images: Qwen3-VL on DashScope by default, or OpenRouter, or a local Ollama.

use std::time::Duration;

use serde_json::{Value, json};

use super::sse::{SseReader, error_message};
use super::{BoxFuture, Message, Provider, Role, deepseek, local_date};

pub const DEFAULT_BASE_URL: &str = "https://dashscope-intl.aliyuncs.com/compatible-mode/v1";
pub const DEFAULT_MODEL: &str = "qwen3-vl-plus";

pub(super) const PROMPT_VISION: &str = "\n- The user may share a capture of part of their screen. Answer about what it shows; read any text in it carefully. Don't describe the image unless asked.\n\
- When the user asks where something is or how to do something in the capture, show them: right after each visible step, add a hidden tag marking the thing to look at or click, like [point: x1 y1 x2 y2 | Export button]. The four numbers are that element's bounding box on a 0-1000 scale relative to the capture's width and height (x1 y1 top-left, x2 y2 bottom-right). The label names it in 1 to 3 words. One tag per step, in order, at most 5. Only mark things actually visible in the capture; never guess a box for something hidden.\n\
- Multi-step follow-along: if clicking the last visible step will open a menu, dialog, tab or new view where more steps remain before the user's goal is finished, write ONLY the step(s) visible right now and end your reply with [guide: next]. Aside will re-capture that same region after the user clicks and ask you for the next step. Once all remaining steps are visible right now (or the goal is already complete on screen), end your reply with [guide: done].";

pub struct Vision {
    client: reqwest::Client,
    base_url: String,
    model: String,
    api_key: Option<String>,
}

impl Vision {
    pub fn new(base_url: String, model: String, api_key: Option<String>) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { client, base_url, model, api_key }
    }

    async fn stream(
        &self,
        history: &[Message],
        extra_system: &str,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let system = deepseek::system_prompt(&local_date(), false) + PROMPT_VISION + extra_system;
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

        let body = json!({ "model": self.model, "messages": messages, "stream": true });
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut request = self.client.post(&url).header("Content-Type", "application/json");
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        let response = request
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| format!("Could not reach the vision model: {err}"))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!("Vision model error ({status}): {}", error_message(&text)));
        }

        let mut events = SseReader::new(response);
        let mut reply = String::new();
        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let chunk: Value = serde_json::from_str(&data)
                .map_err(|_| "The vision model sent an unreadable stream event.".to_string())?;
            if chunk.get("error").is_some() {
                return Err(format!("Vision model error: {}", error_message(&data)));
            }
            if let Some(text) = chunk["choices"][0]["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
                reply.push_str(text);
                on_chunk(text);
            }
        }
        if reply.is_empty() {
            Err("The vision model returned an empty reply.".into())
        } else {
            Ok(reply)
        }
    }
}

impl Provider for Vision {
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        extra_system: &'a str,
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.stream(history, extra_system, on_chunk))
    }

    fn complete<'a>(&'a self, _system: &'a str, _user: &'a str) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Err("The vision model isn't used for one-shot completions.".to_string()) })
    }
}
