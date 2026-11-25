//! Native Anthropic Claude Messages API client (streaming + vision captures + one-shot completion).

use std::time::Duration;

use serde_json::{Value, json};

use super::sse::{SseReader, error_message};
use super::vision::PROMPT_VISION;
use super::{BoxFuture, Message, Provider, Role, deepseek, local_date};

const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2023-06-01";

pub struct Anthropic {
    client: reqwest::Client,
    api_key: String,
    model: String,
}

impl Anthropic {
    pub fn new(api_key: String, model: String) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { client, api_key, model }
    }

    async fn stream_with_system(
        &self,
        history: &[Message],
        system: &str,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let messages: Vec<Value> = history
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

        let body = json!({
            "model": self.model,
            "max_tokens": 1024,
            "system": system,
            "messages": messages,
            "stream": true,
        });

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
        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let event: Value = match serde_json::from_str(&data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            match event["type"].as_str() {
                Some("content_block_delta") => {
                    if let Some(text) = event["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                        reply.push_str(text);
                        on_chunk(text);
                    }
                }
                Some("error") => {
                    return Err(format!("Claude API error: {}", error_message(&data)));
                }
                Some("message_stop") => break,
                _ => {}
            }
        }

        if reply.is_empty() {
            Err("Claude returned an empty reply.".into())
        } else {
            Ok(reply)
        }
    }

    async fn answer(
        &self,
        history: &[Message],
        extra_system: &str,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let mut system = deepseek::system_prompt(&local_date(), false);
        if history.iter().any(|m| m.image.is_some()) {
            system.push_str(PROMPT_VISION);
        }
        system.push_str(extra_system);
        self.stream_with_system(history, &system, on_chunk).await
    }

    async fn complete_once(&self, system: &str, user: &str) -> Result<String, String> {
        let history = [Message { role: Role::User, text: user.to_string(), image: None }];
        self.stream_with_system(&history, system, &mut |_| {}).await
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
