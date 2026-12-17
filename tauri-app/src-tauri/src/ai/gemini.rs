//! Standard Google Gemini GenerateContent SSE client (works with any AI Studio key,
//! supports images, built-in Google Search grounding, and opt-in MCP / Tavily function calling).

use std::time::Duration;

use serde_json::{Value, json};
use tauri::AppHandle;

use super::sse::{SseReader, error_message};
use super::tools::{MAX_TOOL_ROUNDS, ToolRunner};
use super::vision::PROMPT_VISION;
use super::{BoxFuture, Message, Provider, Role, deepseek, local_date};

pub const DEFAULT_MODEL: &str = "gemini-2.5-flash";

pub struct Gemini {
    app: AppHandle,
    client: reqwest::Client,
    api_key: String,
    model: String,
    on_status: Box<dyn Fn(&str) + Send + Sync>,
    on_clear: Box<dyn Fn() + Send + Sync>,
}

struct GeminiFunctionCall {
    name: String,
    args_json: String,
}

enum GeminiTurn {
    Answer(String),
    FunctionCalls {
        text: String,
        model_parts: Vec<Value>,
        calls: Vec<GeminiFunctionCall>,
    },
}

enum GeminiTools<'a> {
    None,
    GoogleSearch,
    Functions(&'a [Value]),
}

impl Gemini {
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
        let model = if model.trim().is_empty() { DEFAULT_MODEL.to_string() } else { model };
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
        contents: &[Value],
        system: &str,
        tools: GeminiTools<'_>,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<GeminiTurn, String> {
        let mut body = json!({
            "contents": contents,
            "systemInstruction": { "parts": [{ "text": system }] },
        });
        match tools {
            GeminiTools::None => {}
            GeminiTools::GoogleSearch => {
                body["tools"] = json!([{ "google_search": {} }]);
            }
            GeminiTools::Functions(decls) if !decls.is_empty() => {
                body["tools"] = json!([{ "functionDeclarations": decls }]);
            }
            GeminiTools::Functions(_) => {}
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
        let mut model_parts: Vec<Value> = Vec::new();
        let mut calls: Vec<GeminiFunctionCall> = Vec::new();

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
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc["name"].as_str().unwrap_or_default().to_string();
                        if !name.is_empty() {
                            let args_json = fc
                                .get("args")
                                .map(|a| a.to_string())
                                .unwrap_or_else(|| "{}".into());
                            calls.push(GeminiFunctionCall { name, args_json });
                            model_parts.push(part.clone());
                        }
                    } else if let Some(text) = part["text"].as_str().filter(|t| !t.is_empty()) {
                        reply.push_str(text);
                        on_chunk(text);
                    }
                }
            }
        }

        if !calls.is_empty() {
            Ok(GeminiTurn::FunctionCalls {
                text: reply,
                model_parts,
                calls,
            })
        } else if reply.is_empty() {
            Err("Gemini returned an empty reply.".into())
        } else {
            Ok(GeminiTurn::Answer(reply))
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
        let use_functions = runner.has_mcp_tools();

        let mut system = deepseek::system_prompt(&local_date(), use_functions && runner.has_web_search());
        if has_image {
            system.push_str(PROMPT_VISION);
        }
        system.push_str(&runner.prompt_hint());
        system.push_str(extra_system);

        let mut contents: Vec<Value> = history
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

        if !use_functions {
            let tools = if has_image {
                GeminiTools::None
            } else {
                GeminiTools::GoogleSearch
            };
            return match self.stream_turn(&contents, &system, tools, on_chunk).await? {
                GeminiTurn::Answer(reply) => Ok(reply),
                GeminiTurn::FunctionCalls { .. } => Err("Gemini returned an unexpected tool call.".into()),
            };
        }

        let decls = runner.gemini_function_declarations();
        let mut rounds = 0;
        loop {
            let offered = if rounds < MAX_TOOL_ROUNDS {
                GeminiTools::Functions(decls.as_slice())
            } else {
                GeminiTools::None
            };
            match self.stream_turn(&contents, &system, offered, on_chunk).await? {
                GeminiTurn::Answer(reply) => return Ok(reply),
                GeminiTurn::FunctionCalls {
                    text,
                    mut model_parts,
                    calls,
                } => {
                    if !text.is_empty() {
                        (self.on_clear)();
                        model_parts.insert(0, json!({ "text": text }));
                    }
                    contents.push(json!({ "role": "model", "parts": model_parts }));

                    let mut response_parts = Vec::with_capacity(calls.len());
                    for call in &calls {
                        let result = if rounds >= MAX_TOOL_ROUNDS {
                            "Tool limit reached. Answer with what you have.".to_string()
                        } else {
                            rounds += 1;
                            runner
                                .execute(&self.client, &call.name, &call.args_json, &*self.on_status)
                                .await
                        };
                        response_parts.push(json!({
                            "functionResponse": {
                                "name": call.name,
                                "response": { "result": result },
                            }
                        }));
                    }
                    contents.push(json!({ "role": "user", "parts": response_parts }));
                }
            }
        }
    }

    async fn complete_once(&self, system: &str, user: &str) -> Result<String, String> {
        let contents = [json!({ "role": "user", "parts": [{ "text": user }] })];
        match self
            .stream_turn(&contents, system, GeminiTools::None, &mut |_| {})
            .await?
        {
            GeminiTurn::Answer(reply) => Ok(reply),
            GeminiTurn::FunctionCalls { .. } => Err("Gemini returned an empty reply.".into()),
        }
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
