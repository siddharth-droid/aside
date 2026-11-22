use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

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

/// Which AI provider answers. `Auto` keeps the old behaviour: DeepSeek if it has a key, else Gemini.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderChoice {
    #[default]
    Auto,
    Deepseek,
    Gemini,
}

/// The OpenAI-compatible endpoint that answers questions about screen captures.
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

#[derive(Serialize, Deserialize)]
struct SettingsFile {
    trigger: Trigger,
    #[serde(default)]
    provider: ProviderChoice,
    #[serde(default)]
    vision: VisionSettings,
}

pub struct SettingsState {
    path: Option<PathBuf>,
    pub trigger: Arc<Mutex<Trigger>>,
    pub provider: Mutex<ProviderChoice>,
    vision: Mutex<VisionSettings>,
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
        let vision = file.map(|file| file.vision).unwrap_or_default();
        Self {
            path,
            trigger: Arc::new(Mutex::new(trigger)),
            provider: Mutex::new(provider),
            vision: Mutex::new(vision),
        }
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
        let file = SettingsFile {
            trigger: *self.trigger.lock().unwrap(),
            provider: *self.provider.lock().unwrap(),
            vision: self.vision.lock().unwrap().clone(),
        };
        let text = serde_json::to_string_pretty(&file).map_err(|err| err.to_string())?;
        std::fs::write(path, text).map_err(|err| format!("Couldn't save settings: {err}"))
    }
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

    use super::{SETTINGS_LABEL, SettingsState};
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
                let _ = app.emit_to(SETTINGS_LABEL, "trigger-recorded", payload);
            }
            Event::Rejected(rejection) => {
                let payload = ErrorPayload {
                    message: rejection.message().into(),
                };
                let _ = app.emit_to(SETTINGS_LABEL, "trigger-record-error", payload);
            }
            Event::Cancelled => {
                let _ = app.emit_to(SETTINGS_LABEL, "trigger-record-cancelled", ());
            }
            Event::Pressed => {}
        }
    }
}

#[cfg(windows)]
pub use recording_events::handle as handle_recording_event;
