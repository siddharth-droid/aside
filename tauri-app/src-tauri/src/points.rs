//! "Show me" (PRODUCT.md v2): after a capture, the vision model can mark things in it with
//! `[point: …]` tags. They light up on the real screen, in a full-screen overlay that never takes
//! focus and is always click-through, so the user clicks the lit thing itself. A click inside the
//! current step moves on to the next one.
//!
//! Points only ever land inside the region the user captured: nothing else on screen is looked at.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::ai::Point;
use crate::popup::POPUP_LABEL;

pub const POINTER_LABEL: &str = "pointer";

/// Whether the overlay is showing points (the click watcher only reports clicks while it is).
pub static VISIBLE: AtomicBool = AtomicBool::new(false);

/// Where the user captured, in physical screen px, and the monitor it was on.
#[derive(Clone, Copy, Debug)]
pub struct Captured {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale: f64,
}

#[derive(Clone, Serialize)]
struct Box2 {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    label: String,
}

#[derive(Clone, Serialize)]
struct Orb {
    x: f64,
    y: f64,
    r: f64,
}

#[derive(Clone, Serialize)]
struct Origin {
    x: i32,
    y: i32,
}

#[derive(Clone, Serialize)]
struct ShowPayload {
    points: Vec<Box2>,
    orb: Orb,
    origin: Origin,
    scale: f64,
}

#[derive(Clone, Serialize)]
struct CountPayload {
    count: usize,
}

/// Creates the hidden overlay at startup (creating windows inside commands deadlocks on Windows).
pub fn create_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(POINTER_LABEL) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, POINTER_LABEL, WebviewUrl::default())
        .title("Aside pointer")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .visible(false)
        .build()?;
    crate::popup::prepare(&window);
    window.set_ignore_cursor_events(true)?;
    Ok(window)
}

/// Lights up the points from the latest answer. Safe to call repeatedly as more points stream in.
pub fn show(app: &AppHandle, points: &[Point]) {
    if points.is_empty() {
        return;
    }
    let Some(captured) = app.state::<std::sync::Arc<crate::capture::CaptureState>>().last() else {
        return;
    };
    let Some(window) = app.get_webview_window(POINTER_LABEL) else {
        return;
    };
    let scale = captured.scale;
    // Capture-relative 0–1000 boxes → logical px relative to the overlay (which covers the monitor).
    let to_x = |v: f64| ((captured.x - captured.monitor_x) as f64 + v / 1000.0 * captured.width as f64) / scale;
    let to_y = |v: f64| ((captured.y - captured.monitor_y) as f64 + v / 1000.0 * captured.height as f64) / scale;
    let boxes: Vec<Box2> = points
        .iter()
        .take(5)
        .map(|p| Box2 {
            x: to_x(p.x1),
            y: to_y(p.y1),
            width: to_x(p.x2) - to_x(p.x1),
            height: to_y(p.y2) - to_y(p.y1),
            label: p.label.clone(),
        })
        .collect();

    let orb = orb_centre(app, &captured);
    let payload = ShowPayload {
        points: boxes,
        orb,
        origin: Origin { x: captured.monitor_x, y: captured.monitor_y },
        scale,
    };

    if !VISIBLE.swap(true, Ordering::SeqCst) {
        let _ = window.set_position(tauri::PhysicalPosition::new(captured.monitor_x, captured.monitor_y));
        let _ = window.set_size(tauri::PhysicalSize::new(captured.monitor_width, captured.monitor_height));
        show_without_focus(&window);
        let _ = window.set_ignore_cursor_events(true);
    }
    let count = payload.points.len();
    crate::diag::info(format!("show me: {count} point(s)"));
    let _ = app.emit_to(POINTER_LABEL, "points-show", payload);
    let _ = app.emit_to(POPUP_LABEL, "ai-points", CountPayload { count });
}

/// Clears the points (new question, new chat, or the panel closing).
pub fn hide(app: &AppHandle) {
    if !VISIBLE.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit_to(POINTER_LABEL, "points-hide", ());
    let _ = app.emit_to(POPUP_LABEL, "ai-points", CountPayload { count: 0 });
    let app = app.clone();
    std::thread::spawn(move || {
        // Let the halos fade before the window goes.
        std::thread::sleep(Duration::from_millis(320));
        if !VISIBLE.load(Ordering::SeqCst) {
            if let Some(window) = app.get_webview_window(POINTER_LABEL) {
                let _ = window.hide();
            }
        }
    });
}

#[tauri::command]
pub fn hide_points(app: AppHandle) {
    hide(&app);
}

/// Where the floating orb is, in logical px relative to the overlay: the spark leaves from it.
/// Mirrors the strip's CSS (--home-orb-y: 30vh, 24px from the edge, 64px across).
fn orb_centre(app: &AppHandle, captured: &Captured) -> Orb {
    let fallback = Orb {
        x: captured.monitor_width as f64 / captured.scale - 56.0,
        y: captured.monitor_height as f64 / captured.scale * 0.3,
        r: 32.0,
    };
    let Some(strip) = app.get_webview_window(POPUP_LABEL) else {
        return fallback;
    };
    let (Ok(position), Ok(size), Ok(strip_scale)) = (strip.outer_position(), strip.outer_size(), strip.scale_factor()) else {
        return fallback;
    };
    let cx = position.x as f64 + size.width as f64 - (24.0 + 32.0) * strip_scale;
    let orb_y = app.state::<crate::settings::SettingsState>().orb_y();
    let cy = position.y as f64 + size.height as f64 * orb_y;
    Orb {
        x: (cx - captured.monitor_x as f64) / captured.scale,
        y: (cy - captured.monitor_y as f64) / captured.scale,
        r: 32.0,
    }
}

#[cfg(windows)]
fn show_without_focus(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd.0), SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(not(windows))]
fn show_without_focus(window: &WebviewWindow) {
    let _ = window.show();
}

#[derive(Clone, Serialize)]
struct ClickPayload {
    x: i32,
    y: i32,
}

/// Called by the strip's cursor loop: reports left clicks (physical px) while points are showing,
/// so the overlay can move on when the user clicks the lit thing.
pub fn report_click(window: &WebviewWindow, x: i32, y: i32) {
    if VISIBLE.load(Ordering::SeqCst) {
        let _ = window.emit_to(POINTER_LABEL, "pointer-click", ClickPayload { x, y });
    }
}
