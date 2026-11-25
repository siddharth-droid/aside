//! Standard Google Gemini GenerateContent SSE client (works with any AI Studio key, supports images + Google Search).

use std::time::Duration;

use serde_json::{Value, json};

use super::sse::{SseReader, error_message};
use super::vision::PROMPT_VISION;
use super::{BoxFuture, Message, Provider, Role, deepseek, local_date};

pub const DEFAULT_MODEL: &str = "gemini-2.5-flash";

pub struct Gemini {
    client: reqwest::Client,
    api_key: String,
    model: String,
}

impl Gemini {
    pub fn new(api_key: String, model: String) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        let model = if model.trim().is_empty() { DEFAULT_MODEL.to_string() } else { model };
        Self { client, api_key, model }
    }

    async fn stream(
        &self,
        history: &[Message],
        system: &str,
        search: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let contents: Vec<Value> = history
            .iter()
            .map(|message| {
                let role = match message.role {
                    Role::User => "user",
                    Role::Assistant => "model",
                };
                let parts = match &message.image {
                    Some(png) => json!([
                        { "inlineData": { "mimeType": "image/png", "data": png } },
                        { "text": message.text },
                    ]),
                    None => json!([{ "text": message.text }]),
                };
                json!({ "role": role, "parts": parts })
            })
            .collect();

        let mut body = json!({
            "contents": contents,
            "systemInstruction": { "parts": [{ "text": system }] },
        });
        if search {
            body["tools"] = json!([{ "google_search": {} }]);
        }

        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse",
            self.model.trim()
        );
        let response = self
            .client
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| format!("Could not reach Gemini: {err}"))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!("Gemini API error ({status}): {}", error_message(&text)));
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
            if event.get("error").is_some() {
                return Err(format!("Gemini API error: {}", error_message(&data)));
            }
            if let Some(parts) = event["candidates"][0]["content"]["parts"].as_array() {
                for part in parts {
                    if let Some(text) = part["text"].as_str().filter(|t| !t.is_empty()) {
                        reply.push_str(text);
                        on_chunk(text);
                    }
                }
            }
        }

        if reply.is_empty() {
            Err("Gemini returned an empty reply.".into())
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
        let has_image = history.iter().any(|m| m.image.is_some());
        let mut system = deepseek::system_prompt(&local_date(), false);
        if has_image {
            system.push_str(PROMPT_VISION);
        }
        system.push_str(extra_system);
        self.stream(history, &system, !has_image, on_chunk).await
    }

    async fn complete_once(&self, system: &str, user: &str) -> Result<String, String> {
        let history = [Message { role: Role::User, text: user.to_string(), image: None }];
        self.stream(&history, system, false, &mut |_| {}).await
    }
}

impl Provider for Gemini {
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
