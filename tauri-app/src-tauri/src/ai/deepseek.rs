//! DeepSeek via its OpenAI-format chat completions endpoint, streamed over SSE.
//! Request and chunk shapes follow https://api-docs.deepseek.com/api/create-chat-completion.
//! When a Tavily key is saved in Settings (or `TAVILY_API_KEY` is set), DeepSeek gets a `web_search` tool backed by Tavily;
//! otherwise answers are not grounded.

use std::time::Duration;

use serde_json::{json, Value};

use super::sse::{error_message, SseReader};
use super::{env_key, tavily, BoxFuture, Message, Provider, Role, SYSTEM_INSTRUCTION};

const MODEL: &str = "deepseek-flash";
const ENDPOINT: &str = "https://api.deepseek.com/chat/completions";
const MAX_SEARCHES: usize = 2;

pub struct DeepSeek {
    client: reqwest::Client,
    api_key: String,
    on_status: Box<dyn Fn(&str) + Send + Sync>,
}

/// One tool call, assembled from streamed fragments.
#[derive(Default)]
struct ToolCall {
    id: String,
    name: String,
    arguments: String,
}

/// How one completion ended: with a final answer, or with tool calls to run.
enum Turn {
    Answer(String),
    ToolCalls { content: String, calls: Vec<ToolCall> },
}

impl DeepSeek {
    /// `on_status` receives progress text, such as the query being searched.
    pub fn new(api_key: String, on_status: Box<dyn Fn(&str) + Send + Sync>) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { client, api_key, on_status }
    }

    async fn stream(&self, history: &[Message], on_chunk: &mut (dyn FnMut(&str) + Send)) -> Result<String, String> {
        // Read per request, so saving or removing the key applies immediately.
        let tavily_key = crate::credentials::read_tavily_key().or_else(|| env_key("TAVILY_API_KEY"));
        let system = match tavily_key {
            Some(_) => format!(
                "{SYSTEM_INSTRUCTION} Today's date is {}. Use the web_search tool for anything recent, \
                 time-sensitive, or that you are unsure about.",
                local_date()
            ),
            None => SYSTEM_INSTRUCTION.to_string(),
        };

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
                Turn::Answer(reply) if reply.is_empty() => return Err("DeepSeek returned an empty reply.".into()),
                Turn::Answer(reply) => return Ok(reply),
                Turn::ToolCalls { content, calls } => {
                    let Some(tavily_key) = tavily_key.as_deref() else {
                        return Err("DeepSeek asked for a tool that was not offered.".into());
                    };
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
                    messages.push(json!({ "role": "assistant", "content": content, "tool_calls": tool_calls }));

                    // Every call needs a tool message in reply, even past the search limit.
                    for call in &calls {
                        let result = if searches >= MAX_SEARCHES {
                            "Search limit reached. Answer with what you have.".to_string()
                        } else {
                            searches += 1;
                            self.run_search(tavily_key, call).await
                        };
                        messages.push(json!({ "role": "tool", "tool_call_id": call.id, "content": result }));
                    }
                }
            }
        }
    }

    /// Runs one `web_search` call and returns the tool message content.
    /// Failures are returned as text so DeepSeek can still answer.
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

    /// Sends one streamed completion request, forwarding answer text to `on_chunk`.
    async fn complete(
        &self,
        messages: &[Value],
        offer_tools: bool,
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Turn, String> {
        let mut body = json!({
            "model": MODEL,
            "messages": messages,
            // Thinking is on by default; turn it off for brief, fast answers.
            "thinking": { "type": "disabled" },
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
            return Err(format!("DeepSeek API error ({status}): {}", error_message(&text)));
        }

        let mut events = SseReader::new(response);
        let mut reply = String::new();
        let mut calls: Vec<ToolCall> = Vec::new();
        while let Some(data) = events.next_data().await? {
            if data == "[DONE]" {
                break;
            }
            let chunk: Value =
                serde_json::from_str(&data).map_err(|_| "DeepSeek sent an unreadable stream event.".to_string())?;
            if chunk.get("error").is_some() {
                return Err(format!("DeepSeek API error: {}", error_message(&data)));
            }
            let choice = &chunk["choices"][0];
            if let Some(text) = choice["delta"]["content"].as_str().filter(|text| !text.is_empty()) {
                reply.push_str(text);
                on_chunk(text);
            }
            // The first fragment of each call carries its id and name; later ones carry argument text.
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
            if choice["finish_reason"] == "insufficient_system_resource" {
                return Err("DeepSeek is overloaded and stopped the reply. Try again shortly.".into());
            }
        }

        if calls.is_empty() {
            Ok(Turn::Answer(reply))
        } else {
            Ok(Turn::ToolCalls { content: reply, calls })
        }
    }
}

impl Provider for DeepSeek {
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.stream(history, on_chunk))
    }
}

/// Today's local date as YYYY-MM-DD.
#[cfg(windows)]
fn local_date() -> String {
    // SAFETY: GetLocalTime has no preconditions and only returns a struct.
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

/// Today's date as YYYY-MM-DD in UTC; std has no local time zone support.
#[cfg(not(windows))]
fn local_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Civil-from-days conversion (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}
