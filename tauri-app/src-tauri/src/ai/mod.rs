pub mod deepseek;
pub mod gemini;
mod mood;
mod sse;
mod tavily;
pub mod vision;

pub use mood::Point;

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const POPUP_LABEL: &str = "popup";
const SYSTEM_INSTRUCTION: &str = "Answer briefly and directly.";
const NO_KEY_MESSAGE: &str = "Add your DeepSeek API key in Settings to start asking.";
const NO_GEMINI_KEY_MESSAGE: &str = "Add your Gemini API key in Settings to start asking.";
const NO_VISION_KEY_MESSAGE: &str = "Add a vision model key in Settings to ask about screen captures.";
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

pub struct AiState {
    history: Mutex<Vec<Message>>,
    /// Memory notes the model left in this conversation, for the curator.
    notes: Mutex<Vec<String>>,
    /// How much of `history` the curator has already seen.
    curated: Mutex<usize>,
    /// A region the user just captured, waiting to go with their next question.
    pending_image: Mutex<Option<String>>,
    /// Bumped by every question; the idle curator only runs if nothing happened since it was scheduled.
    generation: AtomicU64,
}

impl AiState {
    pub fn new() -> Self {
        Self {
            history: Mutex::new(Vec::new()),
            notes: Mutex::new(Vec::new()),
            curated: Mutex::new(0),
            pending_image: Mutex::new(None),
            generation: AtomicU64::new(0),
        }
    }

    pub fn set_pending_image(&self, png: Option<String>) {
        *self.pending_image.lock().unwrap() = png;
    }
}

fn text_provider(app: &AppHandle) -> Box<dyn Provider> {
    use crate::settings::{ProviderChoice, SettingsState};

    let choice = *app.state::<SettingsState>().provider.lock().unwrap();
    let deepseek =
        || crate::credentials::read_deepseek_key().or_else(|| env_key("DEEPSEEK_API_KEY"));
    let gemini = || crate::credentials::read_gemini_key().or_else(|| env_key("GEMINI_API_KEY"));

    let make_deepseek = |key: String| -> Box<dyn Provider> {
        let status_app = app.clone();
        let on_status = Box::new(move |status: &str| {
            let _ = status_app.emit_to(POPUP_LABEL, "ai-status", StatusPayload { text: status });
        });
        let clear_app = app.clone();
        let on_clear = Box::new(move || {
            let _ = clear_app.emit_to(POPUP_LABEL, "ai-clear", ());
        });
        Box::new(deepseek::DeepSeek::new(key, on_status, on_clear))
    };
    let make_gemini = |key: String| -> Box<dyn Provider> { Box::new(gemini::Gemini::new(key)) };

    match choice {
        ProviderChoice::Auto => match (deepseek(), gemini()) {
            (Some(key), _) => make_deepseek(key),
            (None, Some(key)) => make_gemini(key),
            (None, None) => Box::new(MissingKey(NO_KEY_MESSAGE)),
        },
        ProviderChoice::Deepseek => deepseek().map_or_else(
            || Box::new(MissingKey(NO_KEY_MESSAGE)) as Box<dyn Provider>,
            make_deepseek,
        ),
        ProviderChoice::Gemini => gemini().map_or_else(
            || Box::new(MissingKey(NO_GEMINI_KEY_MESSAGE)) as Box<dyn Provider>,
            make_gemini,
        ),
    }
}

fn vision_provider(app: &AppHandle) -> Box<dyn Provider> {
    let (base_url, model) = app.state::<crate::settings::SettingsState>().vision();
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

/// What the user asked for, turned into the message the model sees.
fn compose(question: &str, selection: Option<&str>, action: Option<&str>, has_image: bool, language: &str) -> String {
    let instruction = match action {
        Some("explain") if has_image => "Explain what this shows, briefly.".to_string(),
        Some("explain") => "Explain this briefly.".to_string(),
        Some("translate") if !language.trim().is_empty() => format!("Translate this into {}. If it's already in {}, translate it into English instead. Reply with only the translation, no tags other than the mood tag.", language.trim(), language.trim()),
        Some("translate") => "Translate this into the user's preferred language if you know it, otherwise English. If it's already in that language, translate it into English instead. Reply with only the translation, no tags other than the mood tag.".to_string(),
        Some("rewrite") => "Rewrite this so it reads clearly and naturally, keeping its meaning, tone and language. Reply with only the rewritten text, no tags other than the mood tag.".to_string(),
        _ => question.trim().to_string(),
    };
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
    action: Option<String>,
    with_image: Option<bool>,
) -> Result<(), ()> {
    let image = if with_image.unwrap_or(false) {
        state.pending_image.lock().unwrap().take()
    } else {
        None
    };
    let language = app.state::<crate::settings::SettingsState>().translate_language();
    let content = compose(&text, selection.as_deref(), action.as_deref(), image.is_some(), &language);
    state.generation.fetch_add(1, Ordering::SeqCst);

    let history = {
        let mut history = state.history.lock().unwrap();
        history.push(Message { role: Role::User, text: content, image });
        history.clone()
    };

    // A new question clears whatever the last answer was pointing at.
    crate::points::hide(&app);

    let filter = Mutex::new(mood::MoodFilter::default());
    let tags = Mutex::new(mood::Tags::default());
    let emit_text = |text: &str| {
        if !text.is_empty() {
            let _ = app.emit_to(POPUP_LABEL, "ai-chunk", ChunkPayload { text });
        }
    };
    let mut on_chunk = |chunk: &str| {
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
        emit_text(&text);
    };

    // A conversation about a screen capture stays with the vision model for its follow-ups.
    let provider = if history.iter().any(|m| m.image.is_some()) {
        vision_provider(&app)
    } else {
        text_provider(&app)
    };
    let memory = app.state::<crate::memory::MemoryState>().prompt();
    let result = provider.stream_reply(&history, &memory, &mut on_chunk).await;
    emit_text(&filter.lock().unwrap().finish());

    let mut stored = state.history.lock().unwrap();
    match result {
        Ok(reply) => {
            stored.push(Message { role: Role::Assistant, text: mood::strip(&reply), image: None });
            state.notes.lock().unwrap().extend(tags.into_inner().unwrap().notes);
            let _ = app.emit_to(POPUP_LABEL, "ai-done", ());
            drop(stored);
            schedule_idle_curator(&app, state.generation.load(Ordering::SeqCst));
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

fn error_copy(message: &str) -> String {
    match message.trim() {
        NO_KEY_MESSAGE | NO_GEMINI_KEY_MESSAGE | NO_VISION_KEY_MESSAGE => message.trim().to_string(),
        "" => "Couldn't get an answer. Check your connection and try again.".to_string(),
        detail => format!("Couldn't get an answer: {detail}"),
    }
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

#[tauri::command]
pub fn new_chat(app: AppHandle, state: State<'_, AiState>) {
    crate::points::hide(&app);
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
    use super::compose;

    #[test]
    fn wraps_the_selection_around_the_question() {
        let message = compose("what is this?", Some("  E_ACCESSDENIED  "), None, false, "");
        assert!(message.contains("<selection>\nE_ACCESSDENIED\n</selection>"));
        assert!(message.ends_with("what is this?"));
    }

    #[test]
    fn actions_replace_the_question() {
        let message = compose("", Some("Hola"), Some("translate"), false, "");
        assert!(message.contains("Translate this"));
        assert!(compose("", Some("Hola"), Some("translate"), false, "German").contains("into German"));
        assert_eq!(compose("hi", None, None, false, ""), "hi");
    }
}
