//! Popup window appearance (Windows accent colour), geometry, and click-through.
//!
//! The window is a fixed, fully transparent canvas: the panel's largest size plus a gutter on
//! every side. The panel itself is drawn and animated by the frontend. While the popup is
//! visible, a tracker lets clicks fall through the window everywhere except over the panel.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};

pub const POPUP_LABEL: &str = "popup";
pub const PANEL_WIDTH: f64 = 420.0;
pub const PANEL_MIN_HEIGHT: f64 = 56.0;
pub const PANEL_MAX_HEIGHT: f64 = 480.0;
/// Transparent space around the panel, on every side.
pub const GUTTER: f64 = 16.0;
pub const WINDOW_WIDTH: f64 = PANEL_WIDTH + 2.0 * GUTTER;
pub const WINDOW_HEIGHT: f64 = PANEL_MAX_HEIGHT + 2.0 * GUTTER;

/// How often the cursor is checked against the panel while the popup is visible.
const HIT_TEST_INTERVAL: Duration = Duration::from_millis(16);

/// Accent fallbacks from the design spec: for dark mode and for light mode.
const FALLBACK_ACCENT_DARK: &str = "#4CC2FF";
const FALLBACK_ACCENT_LIGHT: &str = "#005FB8";

/// Given to the popup at startup by `get_appearance`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    /// Accent used in dark mode: the light variant of the Windows accent colour.
    accent_dark: String,
    /// Accent used in light mode: the dark variant of the Windows accent colour.
    accent_light: String,
}

/// Turns off the window's corner rounding and reads the accent colour.
pub fn apply(window: &WebviewWindow) -> Appearance {
    disable_corner_rounding(window);
    let (accent_dark, accent_light) = accent_colors().unwrap_or_else(|| {
        (FALLBACK_ACCENT_DARK.to_string(), FALLBACK_ACCENT_LIGHT.to_string())
    });
    Appearance {
        accent_dark,
        accent_light,
    }
}

#[cfg(windows)]
fn accent_colors() -> Option<(String, String)> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    let settings = UISettings::new().ok()?;
    let hex = |kind: UIColorType| {
        let c = settings.GetColorValue(kind).ok()?;
        Some(format!("#{:02X}{:02X}{:02X}", c.R, c.G, c.B))
    };
    // The variants Windows 11 itself uses for accent text and links in each theme.
    Some((hex(UIColorType::AccentLight2)?, hex(UIColorType::AccentDark1)?))
}

#[cfg(not(windows))]
fn accent_colors() -> Option<(String, String)> {
    None
}

/// The panel draws its own corners; the window must stay a plain rectangle.
#[cfg(windows)]
fn disable_corner_rounding(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let corners = DWMWCP_DONOTROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(hwnd.0),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corners as *const _ as _,
            size_of_val(&corners) as u32,
        );
    }
}

#[cfg(not(windows))]
fn disable_corner_rounding(_window: &WebviewWindow) {}

#[tauri::command]
pub fn get_appearance(appearance: State<'_, Appearance>) -> Appearance {
    appearance.inner().clone()
}

/// The panel's rect in CSS pixels, relative to the window's top-left corner.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct PanelRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl PanelRect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Click-through outside the panel. While running, a thread polls the cursor and lets the
/// window take mouse input only while the cursor is over the panel. The window is touched
/// only when the cursor crosses the panel's edge.
pub struct PanelHitTest {
    rect: Mutex<PanelRect>,
    /// Bumped by every `start` and `stop`; a tracker thread exits once it no longer matches.
    generation: AtomicU64,
}

impl PanelHitTest {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            rect: Mutex::new(PanelRect {
                x: GUTTER,
                y: GUTTER,
                width: PANEL_WIDTH,
                height: PANEL_MIN_HEIGHT,
            }),
            generation: AtomicU64::new(0),
        })
    }

    /// Starts tracking for a freshly shown (and positioned) window, ending any earlier run.
    pub fn start(self: &Arc<Self>, window: &WebviewWindow) -> tauri::Result<()> {
        let origin = window.inner_position()?;
        let scale = window.scale_factor()?;
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let this = Arc::clone(self);
        let window = window.clone();

        thread::spawn(move || {
            let mut inside = None;
            while this.generation.load(Ordering::SeqCst) == generation {
                if let Some((x, y)) = cursor_position() {
                    let rect = *this.rect.lock().unwrap();
                    let now = rect.contains((x - origin.x) as f64 / scale, (y - origin.y) as f64 / scale);
                    if inside != Some(now) {
                        inside = Some(now);
                        let _ = window.set_ignore_cursor_events(!now);
                    }
                }
                thread::sleep(HIT_TEST_INTERVAL);
            }
        });
        Ok(())
    }

    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// Cursor position in physical screen pixels.
#[cfg(windows)]
fn cursor_position() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

#[cfg(not(windows))]
fn cursor_position() -> Option<(i32, i32)> {
    None
}

/// The frontend reports the panel's rect whenever it changes.
#[tauri::command]
pub fn set_panel_rect(rect: PanelRect, hit_test: State<'_, Arc<PanelHitTest>>) {
    *hit_test.rect.lock().unwrap() = rect;
}

/// Hides the popup (after its close animation) and stops tracking the cursor.
#[tauri::command]
pub fn hide_popup(window: WebviewWindow, hit_test: State<'_, Arc<PanelHitTest>>) -> Result<(), String> {
    hit_test.stop();
    window.hide().map_err(|err| err.to_string())
}
