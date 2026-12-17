pub mod anthropic;
pub mod cli_bridge;
pub mod deepseek;
pub mod gemini;
mod mood;
pub mod openai_compat;
pub mod setup;
mod sse;
mod tavily;
mod tools;
pub mod vision;

pub use mood::Point;

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::settings::{AiConfig, ProviderChoice, SettingsState};

const POPUP_LABEL: &str = "popup";
const NO_KEY_MESSAGE: &str = "Add an API key in Settings to start asking.";
const NO_VISION_KEY_MESSAGE: &str = "Add a vision key in Settings, or switch to a multimodal model (OpenAI, Claude, Gemini, OpenRouter).";
const DEEPSEEK_NO_VISION_MESSAGE: &str = "DeepSeek doesn't accept images. Switch to a multimodal model or turn on Separate vision model in Settings.";
/// After this long without a new question, the conversation is handed to the memory curator.
const IDLE_CURATE_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone)]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// A captured screen region (base64 PNG), only on the user message it was asked with.
    pub image: Option<String>,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Provider: Send + Sync {
    /// Streams a reply to the conversation. `extra_system` is appended to the provider's own prompt
    /// (memory, mostly).
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        extra_system: &'a str,
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>>;

    /// One request, one reply, with the caller's own system prompt and no tools (the memory curator).
    fn complete<'a>(&'a self, system: &'a str, user: &'a str) -> BoxFuture<'a, Result<String, String>>;
}

/// Maximum number of automatic post-click re-captures in one follow-along walkthrough.
const MAX_GUIDE_STEPS: usize = 10;

pub struct AiState {
    history: Mutex<Vec<Message>>,
    /// Memory notes the model left in this conversation, for the curator.
    notes: Mutex<Vec<String>>,
    /// How much of `history` the curator has already seen.
    curated: Mutex<usize>,
    /// A region the user just captured, waiting to go with their next question.
    pending_image: Mutex<Option<String>>,
    /// Bumped by every question or stop; cancels late chunks and guards the idle curator.
    generation: AtomicU64,
    /// Follow-along re-captures completed in the current walkthrough.
    guide_steps: AtomicUsize,
    /// Consecutive follow-along re-captures where the captured region did not visually change.
    unchanged_streak: AtomicUsize,
}

impl AiState {
    pub fn new() -> Self {
        Self {
            history: Mutex::new(Vec::new()),
            notes: Mutex::new(Vec::new()),
            curated: Mutex::new(0),
            pending_image: Mutex::new(None),
            generation: AtomicU64::new(0),
            guide_steps: AtomicUsize::new(0),
            unchanged_streak: AtomicUsize::new(0),
        }
    }

    pub fn set_pending_image(&self, png: Option<String>) {
        *self.pending_image.lock().unwrap() = png;
    }
}

fn status_callbacks(app: &AppHandle) -> (Box<dyn Fn(&str) + Send + Sync>, Box<dyn Fn() + Send + Sync>) {
    let status_app = app.clone();
    let on_status = Box::new(move |status: &str| {
        let _ = status_app.emit_to(POPUP_LABEL, "ai-status", StatusPayload { text: status });
    });
    let clear_app = app.clone();
    let on_clear = Box::new(move || {
        let _ = clear_app.emit_to(POPUP_LABEL, "ai-clear", ());
    });
    (on_status, on_clear)
}

fn key_for(provider: &str, env_var: &str) -> Option<String> {
    crate::credentials::read_provider_key(provider).or_else(|| env_key(env_var))
}

fn pick_model(configured: &str, fallback: &str) -> String {
    let trimmed = configured.trim();
    if trimmed.is_empty() { fallback.to_string() } else { trimmed.to_string() }
}

fn build_provider(app: &AppHandle, choice: ProviderChoice, config: &AiConfig) -> Result<Box<dyn Provider>, &'static str> {
    match choice {
        ProviderChoice::Openai => {
            let key = key_for("openai", "OPENAI_API_KEY").ok_or("Add your OpenAI API key in Settings.")?;
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(openai_compat::OpenAiCompat::new(
                app.clone(),
                "OpenAI",
                "https://api.openai.com/v1".into(),
                pick_model(&config.model, "gpt-4o-mini"),
                Some(key),
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Anthropic => {
            let key = key_for("anthropic", "ANTHROPIC_API_KEY").ok_or("Add your Claude API key in Settings.")?;
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(anthropic::Anthropic::new(
                app.clone(),
                key,
                pick_model(&config.model, "claude-sonnet-4-5"),
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Gemini => {
            let key = key_for("gemini", "GEMINI_API_KEY").ok_or("Add your Gemini API key in Settings.")?;
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(gemini::Gemini::new(
                app.clone(),
                key,
                pick_model(&config.model, gemini::DEFAULT_MODEL),
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Grok => {
            let key = key_for("grok", "XAI_API_KEY").ok_or("Add your Grok (xAI) API key in Settings.")?;
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(openai_compat::OpenAiCompat::new(
                app.clone(),
                "Grok",
                "https://api.x.ai/v1".into(),
                pick_model(&config.model, "grok-3"),
                Some(key),
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Deepseek => {
            let key = key_for("deepseek", "DEEPSEEK_API_KEY").ok_or("Add your DeepSeek API key in Settings.")?;
            let (on_status, on_clear) = status_callbacks(app);
            let m = config.model.trim();
            if m.is_empty() || m == "deepseek-flash" {
                Ok(Box::new(deepseek::DeepSeek::new(app.clone(), key, on_status, on_clear)))
            } else {
                Ok(Box::new(openai_compat::OpenAiCompat::new(
                    app.clone(),
                    "DeepSeek",
                    "https://api.deepseek.com/v1".into(),
                    m.to_string(),
                    Some(key),
                    on_status,
                    on_clear,
                )))
            }
        }
        ProviderChoice::Openrouter => {
            let key = key_for("openrouter", "OPENROUTER_API_KEY").ok_or("Add your OpenRouter API key in Settings.")?;
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(openai_compat::OpenAiCompat::new(
                app.clone(),
                "OpenRouter",
                "https://openrouter.ai/api/v1".into(),
                pick_model(&config.model, "openai/gpt-4o-mini"),
                Some(key),
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Ollama => {
            let base = if config.base_url.trim().is_empty() {
                "http://localhost:11434/v1".to_string()
            } else {
                config.base_url.trim().to_string()
            };
            let model = if config.model.trim().is_empty() {
                setup::first_local_model(true).unwrap_or_else(|| "qwen3:8b".to_string())
            } else {
                config.model.trim().to_string()
            };
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(openai_compat::OpenAiCompat::new(
                app.clone(),
                "Ollama",
                base,
                model,
                None,
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Lmstudio => {
            let base = if config.base_url.trim().is_empty() {
                "http://localhost:1234/v1".to_string()
            } else {
                config.base_url.trim().to_string()
            };
            let model = if config.model.trim().is_empty() {
                setup::first_local_model(false).unwrap_or_else(|| "local-model".to_string())
            } else {
                config.model.trim().to_string()
            };
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(openai_compat::OpenAiCompat::new(
                app.clone(),
                "LM Studio",
                base,
                model,
                None,
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::ClaudeCli => Ok(Box::new(cli_bridge::CliBridge::new(
            cli_bridge::CliKind::Claude,
            config.model.clone(),
        ))),
        ProviderChoice::CodexCli => Ok(Box::new(cli_bridge::CliBridge::new(
            cli_bridge::CliKind::Codex,
            config.model.clone(),
        ))),
        ProviderChoice::GeminiCli => Ok(Box::new(cli_bridge::CliBridge::new(
            cli_bridge::CliKind::Gemini,
            config.model.clone(),
        ))),
        ProviderChoice::Custom => {
            if config.base_url.trim().is_empty() {
                return Err("Set your custom endpoint URL in Settings.");
            }
            let key = key_for("custom", "CUSTOM_API_KEY");
            let local = config.base_url.contains("localhost") || config.base_url.contains("127.0.0.1");
            if key.is_none() && !local {
                return Err("Add your API key for the custom endpoint in Settings.");
            }
            let (on_status, on_clear) = status_callbacks(app);
            Ok(Box::new(openai_compat::OpenAiCompat::new(
                app.clone(),
                "Custom model",
                config.base_url.trim().to_string(),
                pick_model(&config.model, "gpt-4o-mini"),
                key,
                on_status,
                on_clear,
            )))
        }
        ProviderChoice::Auto => {
            for candidate in [
                ProviderChoice::Openai,
                ProviderChoice::Anthropic,
                ProviderChoice::Gemini,
                ProviderChoice::Grok,
                ProviderChoice::Deepseek,
                ProviderChoice::Openrouter,
            ] {
                if let Ok(p) = build_provider(app, candidate, config) {
                    return Ok(p);
                }
            }
            Err(NO_KEY_MESSAGE)
        }
    }
}

fn resolved_choice(config: &AiConfig) -> Option<ProviderChoice> {
    if config.provider != ProviderChoice::Auto {
        return Some(config.provider);
    }
    for (choice, name, env) in [
        (ProviderChoice::Openai, "openai", "OPENAI_API_KEY"),
        (ProviderChoice::Anthropic, "anthropic", "ANTHROPIC_API_KEY"),
        (ProviderChoice::Gemini, "gemini", "GEMINI_API_KEY"),
        (ProviderChoice::Grok, "grok", "XAI_API_KEY"),
        (ProviderChoice::Deepseek, "deepseek", "DEEPSEEK_API_KEY"),
        (ProviderChoice::Openrouter, "openrouter", "OPENROUTER_API_KEY"),
    ] {
        if key_for(name, env).is_some() {
            return Some(choice);
        }
    }
    None
}

fn text_provider(app: &AppHandle) -> Box<dyn Provider> {
    let config = app.state::<SettingsState>().ai_config();
    match build_provider(app, config.provider, &config) {
        Ok(provider) => provider,
        Err(message) => Box::new(MissingKey(message)),
    }
}

fn vision_provider(app: &AppHandle) -> Box<dyn Provider> {
    let settings = app.state::<SettingsState>();
    let config = settings.ai_config();

    if !config.separate_vision {
        if let Some(choice) = resolved_choice(&config) {
            if choice != ProviderChoice::Deepseek {
                return match build_provider(app, choice, &config) {
                    Ok(provider) => provider,
                    Err(message) => Box::new(MissingKey(message)),
                };
            }
            // DeepSeek is text-only: fall back to dedicated vision config if present, else explain clearly.
            let (base_url, model) = settings.vision();
            let key = crate::credentials::read_vision_key()
                .or_else(|| env_key("VISION_API_KEY"))
                .or_else(|| env_key("DASHSCOPE_API_KEY"));
            let local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
            if key.is_some() || local {
                return Box::new(vision::Vision::new(base_url, model, key));
            }
            return Box::new(MissingKey(DEEPSEEK_NO_VISION_MESSAGE));
        }
    }

    let (base_url, model) = settings.vision();
    let key = crate::credentials::read_vision_key()
        .or_else(|| env_key("VISION_API_KEY"))
        .or_else(|| env_key("DASHSCOPE_API_KEY"));
    let local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
    if key.is_none() && !local {
        return Box::new(MissingKey(NO_VISION_KEY_MESSAGE));
    }
    Box::new(vision::Vision::new(base_url, model, key))
}

pub(crate) fn env_key(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|key| !key.trim().is_empty())
}

struct MissingKey(&'static str);

impl Provider for MissingKey {
    fn stream_reply<'a>(
        &'a self,
        _history: &'a [Message],
        _extra_system: &'a str,
        _on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        let message = self.0;
        Box::pin(async move { Err(message.to_string()) })
    }

    fn complete<'a>(&'a self, _system: &'a str, _user: &'a str) -> BoxFuture<'a, Result<String, String>> {
        let message = self.0;
        Box::pin(async move { Err(message.to_string()) })
    }
}

/// One-shot completion on the user's text model, for background work like the memory curator.
pub async fn complete_once(app: &AppHandle, system: &str, user: &str) -> Option<String> {
    text_provider(app).complete(system, user).await.ok()
}

#[derive(Clone, Serialize)]
struct ChunkPayload<'a> {
    text: &'a str,
}

#[derive(Clone, Serialize)]
struct MoodPayload<'a> {
    mood: &'a str,
}

#[derive(Clone, Serialize)]
struct StatusPayload<'a> {
    text: &'a str,
}

#[derive(Clone, Serialize)]
struct ErrorPayload {
    message: String,
}

#[derive(Clone, Serialize)]
struct GuideStepPayload {
    thumb: String,
}

const FOLLOW_ALONG_PROMPT: &str = "The user clicked the highlighted step, and this is the updated capture of that same screen region. Give ONLY the next visible step(s) toward their original goal in one short sentence, marking each visible target with [point: x1 y1 x2 y2 | label]. End with [guide: next] if more steps will open after clicking, or [guide: done] if all remaining steps are visible now or the goal is already complete.";

const FOLLOW_ALONG_UNCHANGED_PROMPT: &str = "The user clicked the highlighted step, and this is the updated capture of that same screen region (very little changed visually inside this box). If the next control is visible here, mark it with [point: x1 y1 x2 y2 | label] and end with [guide: next] or [guide: done]. If a menu or dialog probably opened outside the captured box, tell the user in one short sentence and end with [guide: done].";

/// Keeps the initial capture and the latest two captures in the payload so multi-step vision stays fast.
fn prune_old_images(history: &[Message]) -> Vec<Message> {
    let image_indices: Vec<usize> = history
        .iter()
        .enumerate()
        .filter_map(|(i, m)| m.image.as_ref().map(|_| i))
        .collect();
    if image_indices.len() <= 3 {
        return history.to_vec();
    }
    let first = image_indices[0];
    let tail_start = image_indices[image_indices.len() - 2];
    history
        .iter()
        .enumerate()
        .map(|(i, m)| {
            if m.image.is_some() && i != first && i < tail_start {
                Message { role: m.role, text: m.text.clone(), image: None }
            } else {
                m.clone()
            }
        })
        .collect()
}

/// Stops any active Show me halos or in-flight follow-along step immediately.
pub fn stop_guide_now(app: &AppHandle) {
    let state = app.state::<AiState>();
    state.generation.fetch_add(1, Ordering::SeqCst);
    state.guide_steps.store(0, Ordering::SeqCst);
    state.unchanged_streak.store(0, Ordering::SeqCst);
    crate::points::hide(app);
    crate::speech::stop_all(app);
    let _ = app.emit_to(POPUP_LABEL, "ai-guide-stopped", ());
}

#[tauri::command]
pub fn stop_guide(app: AppHandle) {
    stop_guide_now(&app);
}

/// What the user asked for, turned into the message the model sees.
/// With a selection, file, or capture and nothing typed, Aside infers what the user most likely needs.
fn compose(
    question: &str,
    selection: Option<&str>,
    file: Option<(&str, &str)>,
    action: Option<&str>,
    replace: bool,
    has_image: bool,
    language: &str,
) -> String {
    let trimmed = question.trim();
    let target_lang = if language.trim().is_empty() {
        "the user's preferred language (or English)".to_string()
    } else {
        language.trim().to_string()
    };

    let instruction = match action.map(str::trim).filter(|a| !a.is_empty()) {
        Some("explain") if has_image => "Explain what this shows, briefly.".to_string(),
        Some("explain") => "Explain this briefly.".to_string(),
        Some("translate") => format!(
            "Translate this into {target_lang}. If it's already in {target_lang}, translate it into English instead. Reply with only the translation, no tags other than the mood tag."
        ),
        Some("rewrite") => "Rewrite this so it reads clearly and naturally, keeping its meaning, tone and language. Reply with only the rewritten text, no tags other than the mood tag.".to_string(),
        Some(custom) => {
            if replace {
                format!("{custom}\nReply with only the resulting text, no tags other than the mood tag.")
            } else {
                custom.to_string()
            }
        }
        None if trimmed.is_empty() && has_image => {
            "The user captured this part of their screen without typing a question. Infer what they most likely need: briefly explain what it shows, answer any visible question or error, or point out what to click if it's a UI task.".to_string()
        }
        None if trimmed.is_empty() && file.is_some() => {
            "The user dropped this file without typing a question. Summarize what it is and highlight the most important details, issues, or next steps in 2 to 4 short sentences.".to_string()
        }
        None if trimmed.is_empty() => format!(
            "The user selected this text and pressed Enter without typing a question. Infer the single most helpful response:\n\
            - If it is in a foreign language (not {target_lang}), translate it naturally into {target_lang} and reply with only the translation.\n\
            - If it is a code snippet, stack trace, or error message, briefly explain the cause and give the direct fix.\n\
            - If it is a rough, wordy, or awkward draft sentence, rewrite it clearly and naturally while keeping its meaning and tone (reply with only the improved text).\n\
            - Otherwise, explain or answer it clearly in 1 to 3 sentences."
        ),
        None => trimmed.to_string(),
    };

    if let Some((name, content)) = file.filter(|(_, c)| !c.trim().is_empty()) {
        return format!(
            "The user dropped a file named \"{name}\":\n<file name=\"{name}\">\n{}\n</file>\n\n{instruction}",
            content.trim()
        );
    }

    match selection.map(str::trim).filter(|s| !s.is_empty()) {
        Some(selection) => format!("The user selected this text in another app:\n<selection>\n{selection}\n</selection>\n\n{instruction}"),
        None => instruction,
    }
}

#[tauri::command]
pub async fn ask(
    app: AppHandle,
    state: State<'_, AiState>,
    text: String,
    selection: Option<String>,
    file_name: Option<String>,
    file_content: Option<String>,
    action: Option<String>,
    replace: Option<bool>,
    with_image: Option<bool>,
) -> Result<(), ()> {
    let image = if with_image.unwrap_or(false) {
        state.pending_image.lock().unwrap().take()
    } else {
        None
    };
    let language = app.state::<SettingsState>().translate_language();
    let file_pair = match (file_name.as_deref(), file_content.as_deref()) {
        (Some(name), Some(content)) => Some((name, content)),
        _ => None,
    };
    let content = compose(
        &text,
        selection.as_deref(),
        file_pair,
        action.as_deref(),
        replace.unwrap_or(false),
        image.is_some(),
        &language,
    );
    state.guide_steps.store(0, Ordering::SeqCst);
    state.unchanged_streak.store(0, Ordering::SeqCst);
    let my_gen = state.generation.fetch_add(1, Ordering::SeqCst) + 1;

    let history = {
        let mut history = state.history.lock().unwrap();
        history.push(Message { role: Role::User, text: content, image });
        prune_old_images(&history)
    };

    // A new question clears whatever the last answer was pointing at, stops speech, and cancels pending tool approvals.
    crate::points::hide(&app);
    crate::speech::stop_all(&app);
    crate::mcp::cancel_pending_approvals(&app);

    let filter = Mutex::new(mood::MoodFilter::default());
    let tags = Mutex::new(mood::Tags::default());
    let emit_text = |text: &str| {
        if !text.is_empty() && state.generation.load(Ordering::SeqCst) == my_gen {
            let _ = app.emit_to(POPUP_LABEL, "ai-chunk", ChunkPayload { text });
        }
    };
    let mut on_chunk = |chunk: &str| {
        if state.generation.load(Ordering::SeqCst) != my_gen {
            return;
        }
        let mut tags = tags.lock().unwrap();
        let (moods, points) = (tags.moods.len(), tags.points.len());
        let text = filter.lock().unwrap().push(chunk, &mut tags);
        for mood in &tags.moods[moods..] {
            let _ = app.emit_to(POPUP_LABEL, "ai-mood", MoodPayload { mood });
        }
        // Light points up as they stream in, so the first step shows while the rest is written.
        if tags.points.len() > points {
            crate::points::show(&app, &tags.points);
        }
        if tags.guide == Some(mood::Guide::Next) && !tags.points.is_empty() {
            crate::points::set_guiding(&app, true, false);
        }
        emit_text(&text);
    };

    // A conversation about a screen capture stays with the vision-capable provider for its follow-ups.
    let with_capture = history.iter().any(|m| m.image.is_some());
    let provider = if with_capture { vision_provider(&app) } else { text_provider(&app) };
    crate::diag::info(format!(
        "asking ({}, selection: {}, action: {}, turn {})",
        if with_capture { "vision" } else { "text" },
        selection.is_some(),
        action.as_deref().unwrap_or("infer"),
        history.iter().filter(|m| m.role == Role::User).count(),
    ));
    let started = std::time::Instant::now();
    let memory = app.state::<crate::memory::MemoryState>().prompt();
    let result = provider.stream_reply(&history, &memory, &mut on_chunk).await;
    emit_text(&filter.lock().unwrap().finish());

    if state.generation.load(Ordering::SeqCst) != my_gen {
        return Ok(());
    }

    let mut stored = state.history.lock().unwrap();
    match result {
        Ok(reply) => {
            crate::diag::info(format!("answered in {:.1}s ({} chars)", started.elapsed().as_secs_f32(), reply.chars().count()));
            stored.push(Message { role: Role::Assistant, text: mood::strip(&reply), image: None });
            let final_tags = tags.into_inner().unwrap();
            let more = matches!(final_tags.guide, Some(mood::Guide::Next)) && !final_tags.points.is_empty();
            crate::points::set_guiding(&app, more, false);
            state.notes.lock().unwrap().extend(final_tags.notes);
            let _ = app.emit_to(POPUP_LABEL, "ai-done", ());
            drop(stored);
            schedule_idle_curator(&app, my_gen);
        }
        Err(message) => {
            crate::diag::error(format!("answer failed after {:.1}s: {message}", started.elapsed().as_secs_f32()));
            crate::points::set_guiding(&app, false, false);
            if stored.last().is_some_and(|m| m.role == Role::User) {
                stored.pop();
            }
            let message = error_copy(&message);
            let _ = app.emit_to(POPUP_LABEL, "ai-error", ErrorPayload { message });
        }
    }
    Ok(())
}

/// Triggered when the user clicks the final visible step of a `[guide: next]` turn:
/// waits for the target app UI to settle, re-captures the approved region, and lights up the next step.
#[tauri::command]
pub async fn advance_guide(app: AppHandle, state: State<'_, AiState>) -> Result<(), ()> {
    if !crate::points::GUIDING.load(Ordering::SeqCst) {
        return Ok(());
    }
    let step = state.guide_steps.fetch_add(1, Ordering::SeqCst) + 1;
    if step > MAX_GUIDE_STEPS {
        stop_guide_now(&app);
        return Ok(());
    }

    let my_gen = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    crate::points::hide_overlay_now(&app);
    crate::speech::stop_all(&app);
    crate::points::set_guiding(&app, true, true);

    let capture_state = std::sync::Arc::clone(&app.state::<std::sync::Arc<crate::capture::CaptureState>>());
    let recaptured = tauri::async_runtime::spawn_blocking(move || {
        crate::capture::recapture_settled(&capture_state)
    })
    .await
    .ok()
    .flatten();

    if state.generation.load(Ordering::SeqCst) != my_gen || !crate::points::GUIDING.load(Ordering::SeqCst) {
        return Ok(());
    }

    let Some(recaptured) = recaptured else {
        crate::points::set_guiding(&app, false, false);
        let _ = app.emit_to(
            POPUP_LABEL,
            "ai-error",
            ErrorPayload { message: "Couldn't re-capture that area of the screen.".into() },
        );
        return Ok(());
    };

    let streak = if recaptured.unchanged {
        state.unchanged_streak.fetch_add(1, Ordering::SeqCst) + 1
    } else {
        state.unchanged_streak.store(0, Ordering::SeqCst);
        0
    };

    if streak >= 2 {
        crate::points::set_guiding(&app, false, false);
        let note = "Nothing changed inside the captured area. Capture the new menu or window if it opened outside.";
        let _ = app.emit_to(POPUP_LABEL, "ai-guide-step", GuideStepPayload { thumb: recaptured.thumb_url });
        let _ = app.emit_to(POPUP_LABEL, "ai-chunk", ChunkPayload { text: note });
        let _ = app.emit_to(POPUP_LABEL, "ai-done", ());
        return Ok(());
    }

    let prompt = if recaptured.unchanged {
        FOLLOW_ALONG_UNCHANGED_PROMPT.to_string()
    } else {
        FOLLOW_ALONG_PROMPT.to_string()
    };

    let history = {
        let mut history = state.history.lock().unwrap();
        history.push(Message {
            role: Role::User,
            text: prompt,
            image: Some(recaptured.png_b64),
        });
        prune_old_images(&history)
    };

    let _ = app.emit_to(POPUP_LABEL, "ai-guide-step", GuideStepPayload { thumb: recaptured.thumb_url });

    let filter = Mutex::new(mood::MoodFilter::default());
    let tags = Mutex::new(mood::Tags::default());
    let emit_text = |text: &str| {
        if !text.is_empty() && state.generation.load(Ordering::SeqCst) == my_gen {
            let _ = app.emit_to(POPUP_LABEL, "ai-chunk", ChunkPayload { text });
        }
    };
    let mut on_chunk = |chunk: &str| {
        if state.generation.load(Ordering::SeqCst) != my_gen {
            return;
        }
        let mut tags = tags.lock().unwrap();
        let (moods, points) = (tags.moods.len(), tags.points.len());
        let text = filter.lock().unwrap().push(chunk, &mut tags);
        for mood in &tags.moods[moods..] {
            let _ = app.emit_to(POPUP_LABEL, "ai-mood", MoodPayload { mood });
        }
        if tags.points.len() > points {
            crate::points::show(&app, &tags.points);
        }
        emit_text(&text);
    };

    let provider = vision_provider(&app);
    crate::diag::info(format!("follow-along step {step} (unchanged: {})", recaptured.unchanged));
    let started = std::time::Instant::now();
    let memory = app.state::<crate::memory::MemoryState>().prompt();
    let result = provider.stream_reply(&history, &memory, &mut on_chunk).await;
    emit_text(&filter.lock().unwrap().finish());

    if state.generation.load(Ordering::SeqCst) != my_gen {
        return Ok(());
    }

    let mut stored = state.history.lock().unwrap();
    match result {
        Ok(reply) => {
            crate::diag::info(format!("follow-along step {step} answered in {:.1}s", started.elapsed().as_secs_f32()));
            stored.push(Message { role: Role::Assistant, text: mood::strip(&reply), image: None });
            let final_tags = tags.into_inner().unwrap();
            let more = matches!(final_tags.guide, Some(mood::Guide::Next))
                && !final_tags.points.is_empty()
                && step < MAX_GUIDE_STEPS;
            crate::points::set_guiding(&app, more, false);
            state.notes.lock().unwrap().extend(final_tags.notes);
            let _ = app.emit_to(POPUP_LABEL, "ai-done", ());
            drop(stored);
            schedule_idle_curator(&app, my_gen);
        }
        Err(message) => {
            crate::diag::error(format!("follow-along step {step} failed: {message}"));
            crate::points::set_guiding(&app, false, false);
            if stored.last().is_some_and(|m| m.role == Role::User) {
                stored.pop();
            }
            let message = error_copy(&message);
            let _ = app.emit_to(POPUP_LABEL, "ai-error", ErrorPayload { message });
        }
    }
    Ok(())
}

fn error_copy(message: &str) -> String {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return "Couldn't get an answer. Check your connection and try again.".to_string();
    }
    if trimmed.contains("Settings") {
        return trimmed.to_string();
    }
    format!("Couldn't get an answer: {trimmed}")
}

/// Hands what the curator hasn't seen yet to it, in the background.
fn curate_now(app: &AppHandle) {
    let state = app.state::<AiState>();
    let transcript: Vec<Message> = {
        let history = state.history.lock().unwrap();
        let mut curated = state.curated.lock().unwrap();
        let fresh = history[(*curated).min(history.len())..].to_vec();
        *curated = history.len();
        fresh
    };
    let notes = std::mem::take(&mut *state.notes.lock().unwrap());
    if transcript.is_empty() && notes.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::memory::curate(&app, &transcript, &notes).await;
    });
}

fn schedule_idle_curator(app: &AppHandle, generation: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(IDLE_CURATE_AFTER);
        if app.state::<AiState>().generation.load(Ordering::SeqCst) == generation {
            curate_now(&app);
        }
    });
}

/// Drops a staged capture or dropped image before it is sent.
#[tauri::command]
pub fn clear_pending_image(state: State<'_, AiState>) {
    state.set_pending_image(None);
}

#[tauri::command]
pub fn new_chat(app: AppHandle, state: State<'_, AiState>) {
    stop_guide_now(&app);
    crate::mcp::cancel_pending_approvals(&app);
    curate_now(&app);
    state.history.lock().unwrap().clear();
    *state.curated.lock().unwrap() = 0;
    state.notes.lock().unwrap().clear();
    *state.pending_image.lock().unwrap() = None;
}

#[cfg(windows)]
pub fn local_date() -> String {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

#[cfg(not(windows))]
pub fn local_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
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

#[cfg(test)]
mod tests {
    use super::{Message, Role, compose, prune_old_images};

    #[test]
    fn wraps_the_selection_around_the_question() {
        let message = compose("what is this?", Some("  E_ACCESSDENIED  "), None, None, false, false, "");
        assert!(message.contains("<selection>\nE_ACCESSDENIED\n</selection>"));
        assert!(message.ends_with("what is this?"));
    }

    #[test]
    fn infers_intent_when_selection_has_no_question() {
        let message = compose("", Some("Hola mundo"), None, None, false, false, "English");
        assert!(message.contains("Infer the single most helpful response"));
        assert!(message.contains("Hola mundo"));
        assert_eq!(compose("hi", None, None, None, false, false, ""), "hi");
    }

    #[test]
    fn wraps_dropped_file_and_custom_replace_action() {
        let file_msg = compose("", None, Some(("notes.md", "hello")), None, false, false, "");
        assert!(file_msg.contains("<file name=\"notes.md\">\nhello\n</file>"));
        assert!(file_msg.contains("Summarize what it is"));

        let custom = compose("", Some("Fix dis"), None, Some("Fix grammar"), true, false, "");
        assert!(custom.contains("Fix grammar"));
        assert!(custom.contains("Reply with only the resulting text"));
    }

    #[test]
    fn prunes_middle_captures_while_keeping_first_and_latest_two() {
        let img = |n: usize| Message {
            role: Role::User,
            text: format!("step {n}"),
            image: Some(format!("png-{n}")),
        };
        let history = vec![img(1), img(2), img(3), img(4), img(5)];
        let pruned = prune_old_images(&history);
        let present: Vec<bool> = pruned.iter().map(|m| m.image.is_some()).collect();
        assert_eq!(present, vec![true, false, false, true, true]);
    }
}
