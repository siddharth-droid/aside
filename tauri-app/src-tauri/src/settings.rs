//! App settings (currently just the trigger), stored as settings.json in the app config folder,
//! plus the Tauri commands the Settings window uses to show and record the trigger.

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
    /// A Windows virtual-key code. Never a modifier key.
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

/// Why a recorded combo was not accepted.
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
    /// A key needs a modifier; the middle and side mouse buttons may be used alone.
    pub fn validate(&self) -> Result<(), Rejection> {
        match self.input {
            Input::Mouse { .. } => Ok(()),
            Input::Key { vk } if vk == 0 || is_modifier_vk(vk) => Err(Rejection::NeedsModifier),
            Input::Key { .. } if self.modifiers.any() => Ok(()),
            Input::Key { .. } => Err(Rejection::NeedsModifier),
        }
    }

    /// Readable form, e.g. "Alt + Mouse 5".
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let m = self.modifiers;
        for (on, name) in [(m.ctrl, "Ctrl"), (m.alt, "Alt"), (m.shift, "Shift"), (m.win, "Win")] {
            if on {
                parts.push(name.into());
            }
        }
        parts.push(match self.input {
            Input::Mouse { button: MouseButton::Middle } => "Middle click".into(),
            Input::Mouse { button: MouseButton::X1 } => "Mouse 4".into(),
            Input::Mouse { button: MouseButton::X2 } => "Mouse 5".into(),
            Input::Key { vk } => key_name(vk),
        });
        parts.join(" + ")
    }
}

/// Ctrl, Alt, Shift and Win keys (generic, left and right).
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

#[derive(Serialize, Deserialize)]
struct SettingsFile {
    trigger: Trigger,
}

pub struct SettingsState {
    path: Option<PathBuf>,
    /// The current trigger. Shared with the trigger listener, which reads it on every press.
    pub trigger: Arc<Mutex<Trigger>>,
}

impl SettingsState {
    /// Reads settings.json, falling back to the default trigger if it is missing or invalid.
    pub fn load(app: &AppHandle) -> Self {
        let path = app.path().app_config_dir().ok().map(|dir| dir.join("settings.json"));
        let trigger = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<SettingsFile>(&text).ok())
            .map(|file| file.trigger)
            .filter(|trigger| trigger.validate().is_ok())
            .unwrap_or_default();
        Self {
            path,
            trigger: Arc::new(Mutex::new(trigger)),
        }
    }

    fn save(&self, trigger: Trigger) -> Result<(), String> {
        let path = self.path.as_ref().ok_or("The app config folder could not be found.")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't save settings: {err}"))?;
        }
        let text = serde_json::to_string_pretty(&SettingsFile { trigger }).map_err(|err| err.to_string())?;
        std::fs::write(path, text).map_err(|err| format!("Couldn't save settings: {err}"))
    }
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

    use super::{SettingsState, SETTINGS_LABEL};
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

    /// Applies, saves and reports the outcome of a recording to the Settings window.
    pub fn handle(app: &AppHandle, event: Event) {
        match event {
            Event::Recorded(trigger) => {
                let state = app.state::<SettingsState>();
                *state.trigger.lock().unwrap() = trigger;
                let error = state.save(trigger).err();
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
