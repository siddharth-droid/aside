mod ai;
mod credentials;
mod popup;
mod settings;
#[cfg(windows)]
mod trigger;

use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, PhysicalPosition, RunEvent, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};

use popup::POPUP_LABEL;

const POPUP_MARGIN: f64 = 16.0;

fn show_popup(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(POPUP_LABEL) else {
        return Ok(());
    };

    // The panel's top-right corner sits POPUP_MARGIN from the top-right of the primary
    // monitor's work area; the window extends past it by the gutter. Physical pixels.
    if let Some(monitor) = window.primary_monitor()? {
        let work_area = monitor.work_area();
        let scale = monitor.scale_factor();
        let inset = ((POPUP_MARGIN - popup::GUTTER) * scale).round() as i32;
        let size = window.outer_size()?;
        let x = work_area.position.x + work_area.size.width as i32 - size.width as i32 - inset;
        let y = work_area.position.y + inset;
        window.set_position(PhysicalPosition::new(x, y))?;
    }

    window.show()?;
    window.set_focus()?;
    app.state::<Arc<popup::PanelHitTest>>().start(&window)?;
    window.emit("popup-shown", ())?;
    Ok(())
}

fn toggle_popup(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(POPUP_LABEL) else {
        return Ok(());
    };
    if window.is_visible()? {
        window.emit("popup-hide-request", ())
    } else {
        show_popup(app)
    }
}

/// Opens Settings from the popup's Settings button.
#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), String> {
    open_settings(&app).map_err(|err| err.to_string())
}

/// Opens the Settings window, or focuses it if it is already open.
/// It is created on demand and destroyed when closed.
fn open_settings(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(settings::SETTINGS_LABEL) {
        window.unminimize()?;
        return window.set_focus();
    }
    let window = WebviewWindowBuilder::new(app, settings::SETTINGS_LABEL, WebviewUrl::default())
        .title("Aside settings")
        .inner_size(360.0, 380.0)
        .resizable(false)
        .center()
        .build()?;

    // Never leave the normal trigger disabled because the window closed mid-recording.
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
    // Optional .env (e.g. TAVILY_API_KEY), searched from the working directory upward.
    let _ = dotenvy::dotenv();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(ai::AiState::new())
        .manage(popup::PanelHitTest::new())
        .invoke_handler(tauri::generate_handler![
            ai::ask,
            ai::new_chat,
            open_settings_window,
            popup::get_appearance,
            popup::set_panel_rect,
            popup::hide_popup,
            settings::get_trigger,
            settings::start_recording,
            settings::cancel_recording,
            credentials::get_deepseek_key_status,
            credentials::save_deepseek_key,
            credentials::remove_deepseek_key,
            credentials::get_tavily_key_status,
            credentials::save_tavily_key,
            credentials::remove_tavily_key
        ])
        .setup(|app| {
            let settings = settings::SettingsState::load(app.handle());
            #[cfg(windows)]
            let current_trigger = settings.trigger.clone();
            app.manage(settings);

            let popup = WebviewWindowBuilder::new(app, POPUP_LABEL, WebviewUrl::default())
                .title("Aside")
                .inner_size(popup::WINDOW_WIDTH, popup::WINDOW_HEIGHT)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .build()?;
            app.manage(popup::apply(&popup));

            // The popup plays its close animation, then hides itself.
            let popup_handle = popup.clone();
            popup.on_window_event(move |event| {
                if let WindowEvent::Focused(false) = event {
                    if popup_handle.is_visible().unwrap_or(false) {
                        let _ = popup_handle.emit("popup-hide-request", ());
                    }
                }
            });

            let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let settings_item = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &settings_item, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        let _ = show_popup(app);
                    }
                    "settings" => {
                        let _ = open_settings(app);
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
                            let _ = toggle_popup(&main_handle);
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
                #[cfg(windows)]
                if let Some(listener) = _app.try_state::<Mutex<trigger::Listener>>() {
                    listener.lock().unwrap().stop();
                }
            }
        });
}
