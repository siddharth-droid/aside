//! A small local diagnostics log (Settings → About → Open log folder).
//!
//! It records what Aside did and what went wrong, so problems can be found without guessing:
//! "summoned with a selection (243 chars)", "vision error 401", "voice: model loaded in 0.4s".
//! It never records questions, selections, answers, memory or keys.
//! One file, kept under 1 MB (the previous one is kept as aside.old.log).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use tauri::{AppHandle, Manager};

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_MESSAGE: usize = 500;

struct Log {
    path: PathBuf,
    file: Option<File>,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

/// Opens the log and records crashes into it.
pub fn init(app: &AppHandle) {
    let Ok(dir) = app.path().app_log_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("aside.log");
    let _ = LOG.set(Mutex::new(Log { file: open(&path), path }));

    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        write("PANIC", &panic.to_string());
        default(panic);
    }));
    info(format!(
        "Aside {} started on {} {}",
        app.package_info().version,
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
}

fn open(path: &PathBuf) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path).ok()
}

pub fn folder(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_log_dir().ok()
}

fn write(level: &str, message: &str) {
    let Some(log) = LOG.get() else {
        return;
    };
    let Ok(mut log) = log.lock() else {
        return;
    };
    // Keep the file small: roll over to aside.old.log at 1 MB.
    if log.file.as_ref().and_then(|f| f.metadata().ok()).is_some_and(|m| m.len() > MAX_BYTES) {
        let old = log.path.with_file_name("aside.old.log");
        log.file = None;
        let _ = std::fs::rename(&log.path, old);
        log.file = open(&log.path);
    }
    let message: String = message.chars().take(MAX_MESSAGE).collect::<String>().replace('\n', " ");
    let line = format!("{} {level:5} {message}\n", timestamp());
    if let Some(file) = log.file.as_mut() {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn info(message: impl AsRef<str>) {
    write("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}

#[cfg(windows)]
fn timestamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

#[cfg(not(windows))]
fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{} {}", crate::ai::local_date(), secs % 86_400)
}

/// Errors from the webviews (uncaught exceptions, failed commands), so they land in the same place.
#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    match level.as_str() {
        "error" => error(format!("ui: {message}")),
        "warn" => warn(format!("ui: {message}")),
        _ => info(format!("ui: {message}")),
    }
}

#[tauri::command]
pub async fn open_log_folder(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = folder(&app).ok_or("The log folder could not be found.")?;
    let _ = std::fs::create_dir_all(&dir);
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|err| err.to_string())
}
