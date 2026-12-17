use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

pub const SETTINGS_LABEL: &str = "settings";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Modifiers {
    pub fn any(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Middle,
    X1,
    X2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Input {
    Mouse { button: MouseButton },
    Key { vk: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trigger {
    pub modifiers: Modifiers,
    pub input: Input,
}

impl Default for Trigger {
    fn default() -> Self {
        Self {
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::default()
            },
            input: Input::Mouse {
                button: MouseButton::X2,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    NeedsModifier,
    ClickNotAllowed,
}

impl Rejection {
    pub fn message(self) -> &'static str {
        match self {
            Rejection::NeedsModifier => {
                "Add a modifier (Ctrl, Alt, Shift or Win). Only Middle, Mouse 4 and Mouse 5 work alone."
            }
            Rejection::ClickNotAllowed => "Left and right click can't be used.",
        }
    }
}

impl Trigger {
    pub fn validate(&self) -> Result<(), Rejection> {
        match self.input {
            Input::Mouse { .. } => Ok(()),
            Input::Key { vk } if vk == 0 || is_modifier_vk(vk) => Err(Rejection::NeedsModifier),
            Input::Key { .. } if self.modifiers.any() => Ok(()),
            Input::Key { .. } => Err(Rejection::NeedsModifier),
        }
    }

    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let m = self.modifiers;
        for (on, name) in [
            (m.ctrl, "Ctrl"),
            (m.alt, "Alt"),
            (m.shift, "Shift"),
            (m.win, "Win"),
        ] {
            if on {
                parts.push(name.into());
            }
        }
        parts.push(match self.input {
            Input::Mouse {
                button: MouseButton::Middle,
            } => "Middle click".into(),
            Input::Mouse {
                button: MouseButton::X1,
            } => "Mouse 4".into(),
            Input::Mouse {
                button: MouseButton::X2,
            } => "Mouse 5".into(),
            Input::Key { vk } => key_name(vk),
        });
        parts.join(" + ")
    }
}

pub fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

#[cfg(windows)]
fn key_name(vk: u16) -> String {
    crate::trigger::key_name(vk)
}

#[cfg(not(windows))]
fn key_name(vk: u16) -> String {
    format!("Key 0x{vk:02X}")
}

/// Which AI provider answers. `Auto` picks the first provider with a saved key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderChoice {
    #[default]
    Auto,
    Openai,
    Anthropic,
    Gemini,
    Grok,
    Deepseek,
    Openrouter,
    Ollama,
    Lmstudio,
    #[serde(rename = "claude_cli")]
    ClaudeCli,
    #[serde(rename = "codex_cli")]
    CodexCli,
    #[serde(rename = "gemini_cli")]
    GeminiCli,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AiConfig {
    pub provider: ProviderChoice,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub separate_vision: bool,
}

/// Speech-to-text backend for voice input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SttProvider {
    #[default]
    Local,
    Openai,
    Groq,
    Elevenlabs,
}

/// Text-to-speech backend for reading answers aloud.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TtsProvider {
    #[default]
    #[serde(alias = "kokoro")]
    Local,
    Windows,
    Openai,
    Elevenlabs,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VoiceConfig {
    /// Hold the global shortcut to talk. Off by default so Aside never opens the microphone unexpectedly.
    #[serde(default)]
    pub hold_to_talk: bool,
    #[serde(default)]
    pub stt_provider: SttProvider,
    #[serde(default)]
    pub stt_model: String,
    /// Read answers to spoken questions aloud.
    #[serde(default)]
    pub read_aloud: bool,
    #[serde(default)]
    pub tts_provider: TtsProvider,
    #[serde(default)]
    pub tts_model: String,
    #[serde(default)]
    pub tts_voice: String,
}

/// The OpenAI-compatible endpoint that answers questions about screen captures when `separate_vision` is enabled.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VisionSettings {
    pub base_url: String,
    pub model: String,
}

impl Default for VisionSettings {
    fn default() -> Self {
        Self {
            base_url: crate::ai::vision::DEFAULT_BASE_URL.into(),
            model: crate::ai::vision::DEFAULT_MODEL.into(),
        }
    }
}

/// User-defined one-key selection action (PRODUCT.md v5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickAction {
    pub id: String,
    pub label: String,
    pub instruction: String,
    /// When true and context came from a text selection, automatically paste the answer back.
    #[serde(default)]
    pub replace: bool,
}

const MAX_QUICK_ACTIONS: usize = 4;

#[derive(Serialize, Deserialize)]
struct SettingsFile {
    trigger: Trigger,
    #[serde(default)]
    provider: ProviderChoice,
    #[serde(default)]
    model: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    separate_vision: bool,
    #[serde(default)]
    theme: ThemeChoice,
    #[serde(default)]
    vision: VisionSettings,
    /// Whether the first-run Welcome has been finished.
    #[serde(default)]
    onboarded: bool,
    /// The language translations go into; empty means the remembered one, else English.
    #[serde(default)]
    translate_language: String,
    /// Where the orb sits on the edge: its centre, as a share of the screen height.
    #[serde(default = "orb_y_default")]
    orb_y: f64,
    /// Read answers to spoken questions aloud (legacy top-level flag, mirrored into `voice`).
    #[serde(default)]
    read_aloud: bool,
    #[serde(default)]
    voice: VoiceConfig,
    #[serde(default)]
    custom_actions: Vec<QuickAction>,
}

fn orb_y_default() -> f64 {
    0.3
}

pub struct SettingsState {
    path: Option<PathBuf>,
    pub trigger: Arc<Mutex<Trigger>>,
    pub provider: Mutex<ProviderChoice>,
    model: Mutex<String>,
    base_url: Mutex<String>,
    separate_vision: Mutex<bool>,
    theme: Mutex<ThemeChoice>,
    vision: Mutex<VisionSettings>,
    onboarded: Mutex<bool>,
    translate_language: Mutex<String>,
    orb_y: Mutex<f64>,
    voice: Mutex<VoiceConfig>,
    custom_actions: Mutex<Vec<QuickAction>>,
}

impl SettingsState {
    pub fn load(app: &AppHandle) -> Self {
        let path = app
            .path()
            .app_config_dir()
            .ok()
            .map(|dir| dir.join("settings.json"));
        let file = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<SettingsFile>(&text).ok());
        let trigger = file
            .as_ref()
            .map(|file| file.trigger)
            .filter(|trigger| trigger.validate().is_ok())
            .unwrap_or_default();
        let provider = file.as_ref().map(|file| file.provider).unwrap_or_default();
        let model = file.as_ref().map(|file| file.model.clone()).unwrap_or_default();
        let base_url = file.as_ref().map(|file| file.base_url.clone()).unwrap_or_default();
        let separate_vision = file.as_ref().is_some_and(|file| file.separate_vision);
        let theme = file.as_ref().map(|file| file.theme).unwrap_or_default();
        let onboarded = file.as_ref().is_some_and(|file| file.onboarded);
        let translate_language = file.as_ref().map(|file| file.translate_language.clone()).unwrap_or_default();
        let orb_y = file.as_ref().map_or(orb_y_default(), |file| file.orb_y.clamp(0.05, 0.95));
        let mut voice = file.as_ref().map(|file| file.voice.clone()).unwrap_or_default();
        if file.as_ref().is_some_and(|file| file.read_aloud) {
            voice.read_aloud = true;
        }
        let custom_actions = file
            .as_ref()
            .map(|file| sanitize_quick_actions(file.custom_actions.clone()))
            .unwrap_or_default();
        let vision = file.map(|file| file.vision).unwrap_or_default();
        Self {
            path,
            trigger: Arc::new(Mutex::new(trigger)),
            provider: Mutex::new(provider),
            model: Mutex::new(model),
            base_url: Mutex::new(base_url),
            separate_vision: Mutex::new(separate_vision),
            theme: Mutex::new(theme),
            vision: Mutex::new(vision),
            onboarded: Mutex::new(onboarded),
            translate_language: Mutex::new(translate_language),
            orb_y: Mutex::new(orb_y),
            voice: Mutex::new(voice),
            custom_actions: Mutex::new(custom_actions),
        }
    }

    pub fn voice_config(&self) -> VoiceConfig {
        self.voice.lock().unwrap().clone()
    }

    pub fn ai_config(&self) -> AiConfig {
        AiConfig {
            provider: *self.provider.lock().unwrap(),
            model: self.model.lock().unwrap().clone(),
            base_url: self.base_url.lock().unwrap().clone(),
            separate_vision: *self.separate_vision.lock().unwrap(),
        }
    }

    pub fn onboarded(&self) -> bool {
        *self.onboarded.lock().unwrap()
    }

    pub fn set_onboarded(&self) -> Result<(), String> {
        *self.onboarded.lock().unwrap() = true;
        self.save()
    }

    pub fn translate_language(&self) -> String {
        self.translate_language.lock().unwrap().clone()
    }

    pub fn orb_y(&self) -> f64 {
        *self.orb_y.lock().unwrap()
    }

    /// The vision endpoint's base URL and model.
    pub fn vision(&self) -> (String, String) {
        let vision = self.vision.lock().unwrap();
        (vision.base_url.clone(), vision.model.clone())
    }

    fn save(&self) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("The app config folder could not be found.")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't save settings: {err}"))?;
        }
        let voice = self.voice.lock().unwrap().clone();
        let file = SettingsFile {
            trigger: *self.trigger.lock().unwrap(),
            provider: *self.provider.lock().unwrap(),
            model: self.model.lock().unwrap().clone(),
            base_url: self.base_url.lock().unwrap().clone(),
            separate_vision: *self.separate_vision.lock().unwrap(),
            theme: *self.theme.lock().unwrap(),
            vision: self.vision.lock().unwrap().clone(),
            onboarded: *self.onboarded.lock().unwrap(),
            translate_language: self.translate_language.lock().unwrap().clone(),
            orb_y: *self.orb_y.lock().unwrap(),
            read_aloud: voice.read_aloud,
            voice,
            custom_actions: self.custom_actions.lock().unwrap().clone(),
        };
        let text = serde_json::to_string_pretty(&file).map_err(|err| err.to_string())?;
        std::fs::write(path, text).map_err(|err| format!("Couldn't save settings: {err}"))
    }
}

fn sanitize_quick_actions(actions: Vec<QuickAction>) -> Vec<QuickAction> {
    actions
        .into_iter()
        .filter_map(|a| {
            let label: String = a.label.trim().chars().take(24).collect();
            let instruction: String = a.instruction.trim().chars().take(400).collect();
            if label.is_empty() || instruction.is_empty() {
                return None;
            }
            let id = if a.id.trim().is_empty() {
                format!("custom-{}", label.to_ascii_lowercase().replace(' ', "-"))
            } else {
                a.id.trim().chars().take(32).collect()
            };
            Some(QuickAction {
                id,
                label,
                instruction,
                replace: a.replace,
            })
        })
        .take(MAX_QUICK_ACTIONS)
        .collect()
}

#[tauri::command]
pub fn get_quick_actions(state: State<'_, SettingsState>) -> Vec<QuickAction> {
    state.custom_actions.lock().unwrap().clone()
}

#[tauri::command]
pub fn set_quick_actions(
    app: AppHandle,
    state: State<'_, SettingsState>,
    actions: Vec<QuickAction>,
) -> Result<Vec<QuickAction>, String> {
    let cleaned = sanitize_quick_actions(actions);
    *state.custom_actions.lock().unwrap() = cleaned.clone();
    state.save()?;
    let _ = app.emit("quick-actions-changed", &cleaned);
    Ok(cleaned)
}

#[tauri::command]
pub fn get_ai_config(state: State<'_, SettingsState>) -> AiConfig {
    state.ai_config()
}

#[tauri::command]
pub fn set_ai_config(state: State<'_, SettingsState>, config: AiConfig) -> Result<(), String> {
    let base_url = config.base_url.trim().to_string();
    if matches!(
        config.provider,
        ProviderChoice::Ollama | ProviderChoice::Lmstudio | ProviderChoice::Custom
    )
        && !base_url.is_empty()
        && !(base_url.starts_with("http://") || base_url.starts_with("https://"))
    {
        return Err("Enter a URL starting with http:// or https://.".into());
    }
    *state.provider.lock().unwrap() = config.provider;
    *state.model.lock().unwrap() = config.model.trim().to_string();
    *state.base_url.lock().unwrap() = base_url;
    *state.separate_vision.lock().unwrap() = config.separate_vision;
    state.save()
}

#[tauri::command]
pub fn get_theme(state: State<'_, SettingsState>) -> ThemeChoice {
    *state.theme.lock().unwrap()
}

#[tauri::command]
pub fn set_theme(app: AppHandle, state: State<'_, SettingsState>, theme: ThemeChoice) -> Result<(), String> {
    *state.theme.lock().unwrap() = theme;
    state.save()?;
    let _ = app.emit("aside-theme-changed", theme);
    Ok(())
}

#[tauri::command]
pub fn get_provider(state: State<'_, SettingsState>) -> ProviderChoice {
    *state.provider.lock().unwrap()
}

#[tauri::command]
pub fn set_provider(
    state: State<'_, SettingsState>,
    provider: ProviderChoice,
) -> Result<(), String> {
    *state.provider.lock().unwrap() = provider;
    state.save()
}

#[tauri::command]
pub fn get_vision_settings(state: State<'_, SettingsState>) -> VisionSettings {
    state.vision.lock().unwrap().clone()
}

#[tauri::command]
pub fn set_vision_settings(
    state: State<'_, SettingsState>,
    base_url: String,
    model: String,
) -> Result<(), String> {
    let base_url = base_url.trim();
    let model = model.trim();
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        return Err("Enter a URL starting with http:// or https://.".into());
    }
    if model.is_empty() {
        return Err("Enter a model name.".into());
    }
    *state.vision.lock().unwrap() = VisionSettings { base_url: base_url.into(), model: model.into() };
    state.save()
}

#[tauri::command]
pub fn get_translate_language(state: State<'_, SettingsState>) -> String {
    state.translate_language()
}

#[tauri::command]
pub fn set_translate_language(state: State<'_, SettingsState>, language: String) -> Result<(), String> {
    let language: String = language.trim().chars().take(40).collect();
    *state.translate_language.lock().unwrap() = language;
    state.save()
}

#[tauri::command]
pub fn get_voice_config(state: State<'_, SettingsState>) -> VoiceConfig {
    state.voice_config()
}

#[tauri::command]
pub fn set_voice_config(
    app: AppHandle,
    state: State<'_, SettingsState>,
    mut config: VoiceConfig,
) -> Result<(), String> {
    config.stt_model = config.stt_model.trim().to_string();
    config.tts_model = config.tts_model.trim().to_string();
    config.tts_voice = config.tts_voice.trim().to_string();
    if !config.read_aloud {
        crate::speech::stop_all(&app);
    }
    *state.voice.lock().unwrap() = config.clone();
    state.save()?;
    let _ = app.emit("voice-config-changed", config);
    Ok(())
}

#[tauri::command]
pub fn get_read_aloud(state: State<'_, SettingsState>) -> bool {
    state.voice.lock().unwrap().read_aloud
}

#[tauri::command]
pub fn set_read_aloud(app: AppHandle, state: State<'_, SettingsState>, enabled: bool) -> Result<(), String> {
    let config = {
        let mut voice = state.voice.lock().unwrap();
        voice.read_aloud = enabled;
        voice.clone()
    };
    if !enabled {
        crate::speech::stop_all(&app);
    }
    state.save()?;
    let _ = app.emit("voice-config-changed", config);
    Ok(())
}

#[tauri::command]
pub fn get_orb_y(state: State<'_, SettingsState>) -> f64 {
    state.orb_y()
}

#[tauri::command]
pub fn set_orb_y(state: State<'_, SettingsState>, y: f64) -> Result<(), String> {
    if !y.is_finite() {
        return Err("Invalid position.".into());
    }
    *state.orb_y.lock().unwrap() = y.clamp(0.05, 0.95);
    state.save()
}

#[tauri::command]
pub fn get_trigger(state: State<'_, SettingsState>) -> String {
    state.trigger.lock().unwrap().label()
}

#[tauri::command]
pub fn start_recording(app: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    if let Some(listener) = app.try_state::<Mutex<crate::trigger::Listener>>() {
        listener.lock().unwrap().start_recording();
        return Ok(());
    }
    let _ = app;
    Err("The trigger listener is not running.".into())
}

#[tauri::command]
pub fn cancel_recording(app: AppHandle) {
    #[cfg(windows)]
    if let Some(listener) = app.try_state::<Mutex<crate::trigger::Listener>>() {
        listener.lock().unwrap().cancel_recording();
    }
    let _ = app;
}

#[cfg(windows)]
mod recording_events {
    use serde::Serialize;
    use tauri::{AppHandle, Emitter, Manager};

    use super::SettingsState;
    use crate::trigger::Event;

    #[derive(Clone, Serialize)]
    struct RecordedPayload {
        label: String,
        error: Option<String>,
    }

    #[derive(Clone, Serialize)]
    struct ErrorPayload {
        message: String,
    }

    pub fn handle(app: &AppHandle, event: Event) {
        match event {
            Event::Recorded(trigger) => {
                let state = app.state::<SettingsState>();
                *state.trigger.lock().unwrap() = trigger;
                let error = state.save().err();
                let payload = RecordedPayload {
                    label: trigger.label(),
                    error,
                };
                let _ = app.emit("trigger-recorded", payload);
            }
            Event::Rejected(rejection) => {
                let payload = ErrorPayload {
                    message: rejection.message().into(),
                };
                let _ = app.emit("trigger-record-error", payload);
            }
            Event::Cancelled => {
                let _ = app.emit("trigger-record-cancelled", ());
            }
            Event::Pressed | Event::Released | Event::StopGuiding => {}
        }
    }
}

#[cfg(windows)]
pub use recording_events::handle as handle_recording_event;
