use std::time::Duration;

use serde_json::{Value, json};

use super::sse::{SseReader, error_message};
use super::{BoxFuture, Message, Provider, Role, SYSTEM_INSTRUCTION};

const MODEL: &str = "gemini-3.8-flash";
const ENDPOINT: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";
const API_REVISION: &str = "2026-05-20";

pub struct Gemini {
    client: reqwest::Client,
    api_key: String,
}

impl Gemini {
    pub fn new(api_key: String) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { client, api_key }
    }

    async fn stream(
        &self,
        history: &[Message],
        system: &str,
        search: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let input: Vec<Value> = history
            .iter()
            .map(|message| {
                let step_type = match message.role {
                    Role::User => "user_input",
                    Role::Assistant => "model_output",
                };
                json!({ "type": step_type, "content": [{ "type": "text", "text": message.text }] })
            })
            .collect();

        let mut body = json!({
            "model": MODEL,
            "input": input,
            "system_instruction": system,
            "stream": true,
            "store": false,
        });
        if search {
            body["tools"] = json!([{ "type": "google_search" }]);
        }

        let response = self
            .client
            .post(ENDPOINT)
            .header("x-goog-api-key", &self.api_key)
            .header("Content-Type", "application/json")
            .header("Api-Revision", API_REVISION)
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| format!("Could not reach Gemini: {err}"))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!(
                "Gemini API error ({status}): {}",
                error_message(&text)
            ));
        }

        let mut events = SseReader::new(response);
        let mut reply = String::new();
        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let event: Value = serde_json::from_str(&data)
                .map_err(|_| "Gemini sent an unreadable stream event.".to_string())?;
            match event["event_type"].as_str() {
                Some("step.delta") => {
                    let delta = &event["delta"];
                    if delta["type"] == "text" {
                        if let Some(text) = delta["text"].as_str() {
                            reply.push_str(text);
                            on_chunk(text);
                        }
                    }
                }
                Some("interaction.completed") => break,
                Some("error") => return Err(format!("Gemini API error: {}", error_message(&data))),
                _ => {}
            }
        }

        if reply.is_empty() {
            Err("Gemini returned an empty reply.".into())
        } else {
            Ok(reply)
        }
    }
}

impl Gemini {
    async fn answer(
        &self,
        history: &[Message],
        extra_system: &str,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let system = format!("{SYSTEM_INSTRUCTION}{extra_system}");
        self.stream(history, &system, true, on_chunk).await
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
