//! Auto-update (PRODUCT.md v3): a quiet check against the GitHub release feed, shortly after launch
//! and every six hours. Nothing installs on its own: Settings offers "Restart to update".
//! Updates are signed; the app only accepts ones signed with Aside's key (`plugins.updater.pubkey`).

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;

const FIRST_CHECK_AFTER: Duration = Duration::from_secs(15);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
pub struct UpdateState {
    /// The newer version on offer, if a check found one.
    available: Mutex<Option<String>>,
}

#[derive(Clone, Serialize)]
pub struct UpdateInfo {
    current: String,
    available: Option<String>,
}

async fn check(app: &AppHandle) {
    let Ok(updater) = app.updater() else {
        return;
    };
    // Offline, or no release published yet: try again next time.
    match updater.check().await {
        Ok(Some(update)) => {
            crate::diag::info(format!("update available: {}", update.version));
            *app.state::<UpdateState>().available.lock().unwrap() = Some(update.version.clone());
            let _ = app.emit("update-available", update.version);
        }
        Ok(None) => crate::diag::info("up to date"),
        Err(err) => crate::diag::warn(format!("update check failed: {err}")),
    }
}

/// Starts the background checks.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK_AFTER);
        loop {
            tauri::async_runtime::block_on(check(&app));
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

#[tauri::command]
pub fn get_update_info(app: AppHandle, state: State<'_, UpdateState>) -> UpdateInfo {
    UpdateInfo {
        current: app.package_info().version.to_string(),
        available: state.available.lock().unwrap().clone(),
    }
}

/// Downloads and installs the waiting update, then restarts Aside.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let update = app
        .updater()
        .map_err(|err| err.to_string())?
        .check()
        .await
        .map_err(|err| format!("Couldn't check for updates: {err}"))?
        .ok_or("Aside is already up to date.")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|err| format!("Couldn't install the update: {err}"))?;
    app.restart();
}
