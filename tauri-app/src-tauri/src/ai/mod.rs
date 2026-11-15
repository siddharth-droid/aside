//! Provider-agnostic chat: conversation history, the provider trait, and Tauri commands.

pub mod deepseek;
pub mod gemini;
mod sse;
mod tavily;

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

const POPUP_LABEL: &str = "popup";
const SYSTEM_INSTRUCTION: &str = "Answer briefly and directly.";
const NO_KEY_MESSAGE: &str = "Add your DeepSeek API key in Settings to start asking.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone)]
pub struct Message {
    pub role: Role,
    pub text: String,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A chat model that streams its reply as text chunks.
pub trait Provider: Send + Sync {
    /// Streams the reply to `history` (which ends with the user's latest message),
    /// calling `on_chunk` for each piece of text. Returns the full reply, or a
    /// readable error message.
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>>;
}

pub struct AiState {
    history: Mutex<Vec<Message>>,
}

impl AiState {
    pub fn new() -> Self {
        Self {
            history: Mutex::new(Vec::new()),
        }
    }
}

/// Picks the provider for this request, so saving or removing a key applies immediately:
/// DeepSeek with the saved key, else DeepSeek via `DEEPSEEK_API_KEY`, else Gemini via `GEMINI_API_KEY`.
fn current_provider(app: &AppHandle) -> Box<dyn Provider> {
    if let Some(key) = crate::credentials::read_deepseek_key().or_else(|| env_key("DEEPSEEK_API_KEY")) {
        let app = app.clone();
        let on_status = Box::new(move |status: &str| {
            let _ = app.emit_to(POPUP_LABEL, "ai-status", StatusPayload { text: status });
        });
        Box::new(deepseek::DeepSeek::new(key, on_status))
    } else if let Some(key) = env_key("GEMINI_API_KEY") {
        Box::new(gemini::Gemini::new(key))
    } else {
        Box::new(MissingKey)
    }
}

fn env_key(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|key| !key.trim().is_empty())
}

/// Used when no API key is set, so asking reports the problem instead of failing silently.
struct MissingKey;

impl Provider for MissingKey {
    fn stream_reply<'a>(
        &'a self,
        _history: &'a [Message],
        _on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err(NO_KEY_MESSAGE.to_string())
        })
    }
}

#[derive(Clone, Serialize)]
struct ChunkPayload<'a> {
    text: &'a str,
}

#[derive(Clone, Serialize)]
struct StatusPayload<'a> {
    text: &'a str,
}

#[derive(Clone, Serialize)]
struct ErrorPayload {
    message: String,
}

/// Appends the user's message, streams the reply to the popup as `ai-chunk`
/// events (with `ai-status` progress such as web searches), then sends `ai-done` (reply stored) or `ai-error` (user message dropped).
#[tauri::command]
pub async fn ask(app: AppHandle, state: State<'_, AiState>, text: String) -> Result<(), ()> {
    let history = {
        let mut history = state.history.lock().unwrap();
        history.push(Message {
            role: Role::User,
            text,
        });
        history.clone()
    };

    let mut on_chunk = |chunk: &str| {
        let _ = app.emit_to(POPUP_LABEL, "ai-chunk", ChunkPayload { text: chunk });
    };
    let provider = current_provider(&app);
    let result = provider.stream_reply(&history, &mut on_chunk).await;

    let mut stored = state.history.lock().unwrap();
    match result {
        Ok(reply) => {
            stored.push(Message {
                role: Role::Assistant,
                text: reply,
            });
            let _ = app.emit_to(POPUP_LABEL, "ai-done", ());
        }
        Err(message) => {
            if stored.last().is_some_and(|m| m.role == Role::User) {
                stored.pop();
            }
            let message = error_copy(&message);
            let _ = app.emit_to(POPUP_LABEL, "ai-error", ErrorPayload { message });
        }
    }
    Ok(())
}

/// Wording shown in the popup for a failed request.
fn error_copy(message: &str) -> String {
    match message.trim() {
        NO_KEY_MESSAGE => NO_KEY_MESSAGE.to_string(),
        "" => "Couldn't get an answer. Check your connection and try again.".to_string(),
        detail => format!("Couldn't get an answer: {detail}"),
    }
}

#[tauri::command]
pub fn new_chat(state: State<'_, AiState>) {
    state.history.lock().unwrap().clear();
}
