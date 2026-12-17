mod ai;
mod capture;
mod credentials;
mod diag;
mod files;
mod mcp;
mod memory;
mod piper;
mod points;
mod popup;
mod selection;
mod settings;
mod speech;
#[cfg(windows)]
mod trigger;
mod updates;
mod voice;

use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;

use std::sync::atomic::Ordering;

use tauri::{
    AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};

use popup::POPUP_LABEL;

#[derive(Clone, serde::Serialize)]
struct Summoned {
    /// Text the user had selected in their app, sent along as context.
    selection: Option<String>,
}

/// Reads the selection from the user's app (off the main thread: it takes a moment), then summons.
fn summon_with_selection(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let target = app.state::<Arc<popup::HitTest>>().previous();
        let selection = selection::copy_selection(target);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = summon(&handle, selection);
        });
    });
}

/// Opens the panel out of the docked orb, on the monitor under the cursor.
pub(crate) fn summon(app: &AppHandle, selection: Option<String>) -> tauri::Result<()> {
    diag::info(match &selection {
        Some(text) => format!("summoned with a selection ({} chars)", text.chars().count()),
        None => "summoned".to_string(),
    });
    let Some(window) = app.get_webview_window(POPUP_LABEL) else {
        return Ok(());
    };

    let under_cursor = match popup::cursor_position() {
        Some((x, y)) => app.monitor_from_point(x as f64, y as f64)?,
        None => None,
    };
    if let Some(monitor) = under_cursor.or(window.primary_monitor()?) {
        popup::place_strip(&window, &monitor)?;
    }

    app.state::<Arc<popup::HitTest>>().open.store(true, Ordering::SeqCst);
    window.set_focus()?;
    window.emit("popup-shown", Summoned { selection })?;
    Ok(())
}

fn toggle(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(POPUP_LABEL) else {
        return Ok(());
    };
    if app.state::<Arc<popup::HitTest>>().open.load(Ordering::SeqCst) {
        window.emit("popup-hide-request", ())
    } else {
        summon_with_selection(app);
        Ok(())
    }
}

/// A click on the docked orb.
#[tauri::command]
fn summon_command(app: AppHandle) {
    summon_with_selection(&app);
}

/// Summons Aside directly with pre-loaded text context (used by Welcome's interactive try-it button).
#[tauri::command]
fn summon_with_text(app: AppHandle, text: String) -> Result<(), String> {
    let trimmed = text.trim();
    let selection = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    summon(&app, selection).map_err(|err| err.to_string())
}

/// Pastes an answer over the user's selection in the app they came from, and closes the panel.
#[tauri::command]
fn replace_selection(app: AppHandle, text: String) {
    diag::info(format!("replacing the selection ({} chars)", text.chars().count()));
    let hit_test = Arc::clone(&app.state::<Arc<popup::HitTest>>());
    hit_test.open.store(false, Ordering::SeqCst);
    let target = hit_test.previous();
    std::thread::spawn(move || selection::paste(target, &text));
}

const WELCOME_LABEL: &str = "welcome";

/// Opens the first-run Welcome (also from the tray's "Getting started").
fn open_welcome(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(WELCOME_LABEL) {
        window.unminimize()?;
        return window.set_focus();
    }
    let window = WebviewWindowBuilder::new(app, WELCOME_LABEL, WebviewUrl::default())
        .title("Welcome to Aside")
        .inner_size(520.0, 640.0)
        .resizable(false)
        .center()
        .build()?;
    #[cfg(windows)]
    {
        let handle = app.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::Destroyed = event {
                if let Some(listener) = handle.try_state::<Mutex<trigger::Listener>>() {
                    listener.lock().unwrap().cancel_recording();
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = window;
    Ok(())
}

/// The user finished the Welcome: don't show it again.
#[tauri::command]
async fn finish_welcome(app: AppHandle) -> Result<(), String> {
    app.state::<settings::SettingsState>().set_onboarded()?;
    if let Some(window) = app.get_webview_window(WELCOME_LABEL) {
        window.close().map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Async: creating a window inside a synchronous command deadlocks the main thread on Windows.
#[tauri::command]
async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    open_settings(&app).map_err(|err| err.to_string())
}

fn open_settings(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(settings::SETTINGS_LABEL) {
        window.unminimize()?;
        return window.set_focus();
    }
    let window = WebviewWindowBuilder::new(app, settings::SETTINGS_LABEL, WebviewUrl::default())
        .title("Aside settings")
        .inner_size(540.0, 720.0)
        .resizable(false)
        .center()
        .build()?;

    #[cfg(windows)]
    {
        let handle = app.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::Destroyed = event {
                if let Some(listener) = handle.try_state::<Mutex<trigger::Listener>>() {
                    listener.lock().unwrap().cancel_recording();
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = window;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = dotenvy::dotenv();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::UpdateState::default())
        .manage(voice::VoiceState::default())
        .manage(ai::AiState::new())
        .manage(popup::HitTest::new())
        .manage(capture::CaptureState::new())
        .invoke_handler(tauri::generate_handler![
            ai::ask,
            ai::clear_pending_image,
            ai::new_chat,
            open_settings_window,
            summon_command,
            summon_with_text,
            replace_selection,
            finish_welcome,
            voice::get_voice_status,
            voice::prepare_voice,
            voice::start_listening,
            voice::stop_listening,
            voice::cancel_listening,
            speech::speak_answer,
            speech::stop_speaking,
            piper::get_local_tts_status,
            piper::prepare_local_tts,
            settings::get_voice_config,
            settings::set_voice_config,
            settings::get_read_aloud,
            settings::set_read_aloud,
            diag::log_frontend,
            diag::open_log_folder,
            updates::get_update_info,
            updates::install_update,
            popup::set_hit_hold,
            settings::get_translate_language,
            settings::set_translate_language,
            settings::get_orb_y,
            settings::set_orb_y,
            capture::start_capture,
            capture::cancel_capture,
            capture::finish_capture,
            files::attach_dropped_file,
            settings::get_quick_actions,
            settings::set_quick_actions,
            points::hide_points,
            points::finish_points,
            ai::advance_guide,
            ai::stop_guide,
            ai::setup::detect_local_ai,
            ai::setup::sign_in_openrouter,
            mcp::get_mcp_servers,
            mcp::save_mcp_server,
            mcp::remove_mcp_server,
            mcp::test_mcp_server,
            mcp::respond_mcp_approval,
            memory::get_memory,
            memory::set_memory_enabled,
            memory::update_memory_entry,
            memory::delete_memory_entry,
            memory::clear_memory,
            memory::open_memory_file,
            memory::export_memory_markdown,
            settings::get_vision_settings,
            settings::set_vision_settings,
            credentials::get_vision_key_status,
            credentials::save_vision_key,
            credentials::remove_vision_key,
            popup::set_hit_rects,
            popup::dismiss,
            settings::get_trigger,
            settings::start_recording,
            settings::cancel_recording,
            settings::get_provider,
            settings::set_provider,
            settings::get_ai_config,
            settings::set_ai_config,
            settings::get_theme,
            settings::set_theme,
            credentials::get_provider_key_status,
            credentials::save_provider_key,
            credentials::remove_provider_key,
            credentials::get_deepseek_key_status,
            credentials::save_deepseek_key,
            credentials::remove_deepseek_key,
            credentials::get_gemini_key_status,
            credentials::save_gemini_key,
            credentials::remove_gemini_key,
            credentials::get_tavily_key_status,
            credentials::save_tavily_key,
            credentials::remove_tavily_key
        ])
        .setup(|app| {
            diag::init(app.handle());
            let settings = settings::SettingsState::load(app.handle());
            #[cfg(windows)]
            let current_trigger = settings.trigger.clone();
            app.manage(settings);
            app.manage(memory::MemoryState::load(app.handle()));
            app.manage(mcp::McpState::load(app.handle()));

            // Aside's home: always shown, docked to the right edge, never taking focus until summoned.
            let popup = WebviewWindowBuilder::new(app, POPUP_LABEL, WebviewUrl::default())
                .title("Aside")
                .inner_size(popup::STRIP_WIDTH, 600.0)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .focused(false)
                .visible(false)
                .build()?;
            popup::prepare(&popup);
            if let Some(monitor) = popup.primary_monitor()? {
                popup::place_strip(&popup, &monitor)?;
            }
            popup.set_ignore_cursor_events(true)?;
            popup.show()?;
            let hit_test_init = app.state::<Arc<popup::HitTest>>();
            hit_test_init.start(&popup);
            let capture_win = capture::create_window(app.handle())?;
            hit_test_init.ignore_window(&capture_win);
            let pointer_win = points::create_window(app.handle())?;
            hit_test_init.ignore_window(&pointer_win);
            updates::start(app.handle());
            if !app.state::<settings::SettingsState>().onboarded() {
                open_welcome(app.handle())?;
            }

            let popup_handle = popup.clone();
            let hit_test = Arc::clone(&app.state::<Arc<popup::HitTest>>());
            popup.on_window_event(move |event| match event {
                WindowEvent::Focused(false) => {
                    // Keep the panel open while Show me halos or follow-along guidance are active,
                    // since the user has to click inside their target app.
                    if hit_test.open.load(Ordering::SeqCst) && !points::is_active() {
                        let _ = popup_handle.emit("popup-hide-request", ());
                    }
                }
                WindowEvent::DragDrop(tauri::DragDropEvent::Enter { .. }) => {
                    hit_test.file_drag.store(true, Ordering::SeqCst);
                    let _ = popup_handle.emit("file-drag", files::DragHoverPayload { over: true });
                }
                WindowEvent::DragDrop(tauri::DragDropEvent::Leave) => {
                    hit_test.file_drag.store(false, Ordering::SeqCst);
                    let _ = popup_handle.emit("file-drag", files::DragHoverPayload { over: false });
                }
                WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                    hit_test.file_drag.store(false, Ordering::SeqCst);
                    let _ = popup_handle.emit("file-drag", files::DragHoverPayload { over: false });
                    files::handle_dropped_paths(popup_handle.app_handle(), paths.clone());
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let Ok(Some(monitor)) = popup_handle.current_monitor() {
                        let _ = popup::place_strip(&popup_handle, &monitor);
                    }
                }
                _ => {}
            });

            let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let settings_item = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let welcome_item = MenuItem::with_id(app, "welcome", "Getting started", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &settings_item, &welcome_item, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        let _ = summon(app, None);
                    }
                    "settings" => {
                        let _ = open_settings(app);
                    }
                    "welcome" => {
                        let _ = open_welcome(app);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            #[cfg(windows)]
            {
                let handle = app.handle().clone();
                let listener = trigger::start(current_trigger, move |event| {
                    let main_handle = handle.clone();
                    let _ = handle.run_on_main_thread(move || match event {
                        trigger::Event::Pressed => {
                            let opening = !main_handle.state::<Arc<popup::HitTest>>().open.load(Ordering::SeqCst);
                            let _ = toggle(&main_handle);
                            // Push to talk: when enabled in Settings -> Voice, holding the shortcut listens.
                            if opening && main_handle.state::<settings::SettingsState>().voice_config().hold_to_talk {
                                let voice = main_handle.state::<voice::VoiceState>();
                                voice.held.store(true, Ordering::SeqCst);
                                let press = voice.press.fetch_add(1, Ordering::SeqCst) + 1;
                                let app = main_handle.clone();
                                std::thread::spawn(move || {
                                    std::thread::sleep(voice::HOLD_TO_TALK);
                                    let voice = app.state::<voice::VoiceState>();
                                    if voice.held.load(Ordering::SeqCst) && voice.press.load(Ordering::SeqCst) == press {
                                        voice::start(&app);
                                    }
                                });
                            }
                        }
                        trigger::Event::Released => {
                            main_handle.state::<voice::VoiceState>().held.store(false, Ordering::SeqCst);
                            voice::finish(&main_handle);
                        }
                        trigger::Event::StopGuiding => {
                            ai::stop_guide_now(&main_handle);
                        }
                        other => settings::handle_recording_event(&main_handle, other),
                    });
                })?;
                app.manage(Mutex::new(listener));
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                piper::shutdown();
                mcp::shutdown(_app);
                #[cfg(windows)]
                if let Some(listener) = _app.try_state::<Mutex<trigger::Listener>>() {
                    listener.lock().unwrap().stop();
                }
            }
        });
}
