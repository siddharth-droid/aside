//! Reads answers aloud with Windows' built-in voices (SAPI), on this computer. Off by default
//! (Settings → Voice → Read answers aloud); only answers to spoken questions are read.

use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};

enum Command {
    Speak(String),
    Stop,
}

static SPEAKER: OnceLock<Mutex<Option<Sender<Command>>>> = OnceLock::new();

fn sender() -> Option<Sender<Command>> {
    let slot = SPEAKER.get_or_init(|| Mutex::new(start()));
    slot.lock().ok()?.clone()
}

/// Starts the speech thread: SAPI's voice object lives on it, created once.
fn start() -> Option<Sender<Command>> {
    let (tx, rx) = mpsc::channel::<Command>();
    std::thread::Builder::new()
        .name("aside-speech".into())
        .spawn(move || platform::run(rx))
        .ok()?;
    Some(tx)
}

pub fn speak(text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if let Some(tx) = sender() {
        let _ = tx.send(Command::Speak(text.to_string()));
    }
}

pub fn stop() {
    // Don't start the speech thread just to stop it.
    if let Some(Ok(slot)) = SPEAKER.get().map(|s| s.lock()) {
        if let Some(tx) = slot.as_ref() {
            let _ = tx.send(Command::Stop);
        }
    }
}

#[tauri::command]
pub fn speak_answer(text: String) {
    speak(&text);
}

#[tauri::command]
pub fn stop_speaking() {
    stop();
}

#[cfg(windows)]
mod platform {
    use std::sync::mpsc::Receiver;

    use windows::Win32::Media::Speech::{ISpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK, SpVoice};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::core::{HSTRING, PCWSTR};

    use super::Command;

    pub fn run(rx: Receiver<Command>) {
        let voice: ISpVoice = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            match CoCreateInstance(&SpVoice, None, CLSCTX_ALL) {
                Ok(voice) => voice,
                Err(err) => {
                    crate::diag::error(format!("speech: no Windows voice available: {err}"));
                    return;
                }
            }
        };
        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
        for command in rx {
            let text = match command {
                Command::Speak(text) => HSTRING::from(text),
                Command::Stop => HSTRING::new(),
            };
            unsafe {
                let _ = voice.Speak(PCWSTR(text.as_ptr()), flags, None);
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::sync::mpsc::Receiver;

    use super::Command;

    pub fn run(rx: Receiver<Command>) {
        for _ in rx {}
    }
}
