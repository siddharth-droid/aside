//! Aside's home: a transparent, always-on-top strip down the right edge of the screen.
//!
//! The strip is always shown. The docked orb lives at its right edge; the answer panel
//! opens out of the orb when Aside is summoned. Everything outside the orb and the open
//! panel is click-through: a background thread polls the cursor and only accepts mouse
//! input while it is over one of the rectangles the frontend reports.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use tauri::{Monitor, PhysicalPosition, PhysicalSize, State, WebviewWindow};

pub const POPUP_LABEL: &str = "popup";
/// Logical width of the strip: the panel, the gap to the orb, the floating orb and its gap to the edge.
pub const STRIP_WIDTH: f64 = 560.0;

const HIT_TEST_INTERVAL: Duration = Duration::from_millis(16);

pub fn prepare(window: &WebviewWindow) {
    disable_corner_rounding(window);
    hide_from_alt_tab(window);
}

#[cfg(windows)]
fn disable_corner_rounding(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };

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

/// The strip is part of the desktop, not an app window: keep it out of Alt-Tab.
#[cfg(windows)]
fn hide_from_alt_tab(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let style = (style | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
    }
}

#[cfg(not(windows))]
fn hide_from_alt_tab(_window: &WebviewWindow) {}

/// Fits the strip to the right edge of a monitor's work area, full height.
/// Uses atomic Win32 positioning so crossing monitors with different DPI scales never leaves
/// the strip shrunken or floating inside the screen after `WM_DPICHANGED`.
pub fn place_strip(window: &WebviewWindow, monitor: &Monitor) -> tauri::Result<()> {
    let work_area = monitor.work_area();
    let scale = monitor.scale_factor();
    let width = (STRIP_WIDTH * scale).round() as u32;
    let size = PhysicalSize::new(width, work_area.size.height);
    let position = PhysicalPosition::new(
        work_area.position.x + work_area.size.width as i32 - width as i32,
        work_area.position.y,
    );

    #[cfg(windows)]
    {
        if window.outer_position()? != position || window.outer_size()? != size {
            set_window_rect(window, position.x, position.y, size.width as i32, size.height as i32);
            // Moving across monitors with different DPI triggers WM_DPICHANGED, which can rescale
            // the window immediately after the first move. Re-apply once to lock the exact rect.
            if window.outer_position()? != position || window.outer_size()? != size {
                set_window_rect(window, position.x, position.y, size.width as i32, size.height as i32);
            }
        }
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        if window.outer_position()? != position {
            window.set_position(position)?;
        }
        if window.outer_size()? != size {
            window.set_size(size)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn set_window_rect(window: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    unsafe {
        let _ = SetWindowPos(
            HWND(hwnd.0),
            None,
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct HitRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl HitRect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    fn contains_padded(&self, x: f64, y: f64, pad: f64) -> bool {
        x >= self.x - pad
            && x < self.x + self.width + pad
            && y >= self.y - pad
            && y < self.y + self.height + pad
    }
}

pub struct HitTest {
    rects: Mutex<Vec<HitRect>>,
    /// The last foreground window that wasn't an Aside overlay: where focus goes back on dismiss
    /// and where text selections are copied from.
    previous: AtomicIsize,
    /// The strip's own window handle.
    strip: AtomicIsize,
    /// Other overlay window handles (capture, pointer) that should never become `previous`.
    ignored: Mutex<Vec<isize>>,
    /// Whether the panel is open (summoned and not yet dismissed).
    pub open: AtomicBool,
    /// While the user drags the orb, the strip keeps taking the mouse wherever it is.
    hold: AtomicBool,
    /// While an OS file drag hovers over the orb or panel, keep click-through disabled.
    pub file_drag: AtomicBool,
}

impl HitTest {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            rects: Mutex::new(Vec::new()),
            previous: AtomicIsize::new(0),
            strip: AtomicIsize::new(0),
            ignored: Mutex::new(Vec::new()),
            open: AtomicBool::new(false),
            hold: AtomicBool::new(false),
            file_drag: AtomicBool::new(false),
        })
    }

    /// Registers an overlay window (capture, pointer) so focusing it never overwrites `previous`.
    pub fn ignore_window(&self, window: &WebviewWindow) {
        let hwnd = window_handle(window);
        if hwnd == 0 {
            return;
        }
        let mut list = self.ignored.lock().unwrap();
        if !list.contains(&hwnd) {
            list.push(hwnd);
        }
    }

    fn is_overlay(&self, hwnd: isize) -> bool {
        hwnd == self.strip.load(Ordering::SeqCst) || self.ignored.lock().unwrap().contains(&hwnd)
    }

    /// Runs for the life of the app: the strip is always shown.
    pub fn start(self: &Arc<Self>, window: &WebviewWindow) {
        self.strip.store(window_handle(window), Ordering::SeqCst);
        let this = Arc::clone(self);
        let window = window.clone();

        thread::spawn(move || {
            let mut inside = None;
            let mut button_down = false;
            let mut tick: u32 = 0;
            let mut away_ticks = 0;
            loop {
                tick = tick.wrapping_add(1);
                // Every half second, while docked, follow the cursor to another monitor once it has
                // stayed there for a moment.
                if tick % 30 == 0 && !this.open.load(Ordering::SeqCst) && !this.hold.load(Ordering::SeqCst) {
                    if follow_cursor_monitor(&window, &mut away_ticks) {
                        inside = None;
                    }
                }
                // Clicks are reported on mouse button release while "show me" points are on screen,
                // so the target app has received the click before Aside advances or re-captures.
                let down = left_button_down();
                if !down && button_down {
                    if let Some((x, y)) = cursor_position() {
                        crate::points::report_click(&window, x, y);
                    }
                }
                button_down = down;
                if let Some(fg) = foreground_window() {
                    if fg != 0 && !this.is_overlay(fg) {
                        this.previous.store(fg, Ordering::SeqCst);
                    }
                }
                if let (Some((x, y)), Ok(origin), Ok(scale)) =
                    (cursor_position(), window.inner_position(), window.scale_factor())
                {
                    let (lx, ly) = ((x - origin.x) as f64 / scale, (y - origin.y) as f64 / scale);
                    let drag_pad = if down && !this.open.load(Ordering::SeqCst) { 36.0 } else { 0.0 };
                    let now = this.hold.load(Ordering::SeqCst)
                        || this.file_drag.load(Ordering::SeqCst)
                        || this.rects.lock().unwrap().iter().any(|r| {
                            if drag_pad > 0.0 {
                                r.contains_padded(lx, ly, drag_pad)
                            } else {
                                r.contains(lx, ly)
                            }
                        });
                    if inside != Some(now) {
                        inside = Some(now);
                        let _ = window.set_ignore_cursor_events(!now);
                    }
                }
                thread::sleep(HIT_TEST_INTERVAL);
            }
        });
    }

    /// The app the user was in before summoning Aside (0 if unknown).
    pub fn previous(&self) -> isize {
        self.previous.load(Ordering::SeqCst)
    }

    /// Gives focus back to the app the user was in before summoning Aside, but only if the strip
    /// still has it. If the user moved on (to Settings, the capture overlay, or another app), focus
    /// stays where they put it.
    pub fn restore_focus(&self) {
        let previous = self.previous.load(Ordering::SeqCst);
        let strip = self.strip.load(Ordering::SeqCst);
        if previous != 0 && foreground_window() == Some(strip) {
            set_foreground_window(previous);
        }
    }
}

#[cfg(windows)]
fn window_handle(window: &WebviewWindow) -> isize {
    window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
}

#[cfg(not(windows))]
fn window_handle(_window: &WebviewWindow) -> isize {
    0
}

#[cfg(windows)]
fn foreground_window() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let hwnd = unsafe { GetForegroundWindow() };
    Some(hwnd.0 as isize)
}

#[cfg(not(windows))]
fn foreground_window() -> Option<isize> {
    None
}

#[cfg(windows)]
fn set_foreground_window(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut _));
    }
}

#[cfg(not(windows))]
fn set_foreground_window(_hwnd: isize) {}

#[cfg(windows)]
fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

#[cfg(not(windows))]
fn left_button_down() -> bool {
    false
}

#[cfg(windows)]
pub fn cursor_position() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

#[cfg(not(windows))]
pub fn cursor_position() -> Option<(i32, i32)> {
    None
}

/// Moves the docked strip to the monitor under the cursor after it has stayed there for two checks
/// (about a second), and also self-heals if Windows DPI changes pushed the strip off the right edge.
fn follow_cursor_monitor(window: &WebviewWindow, away_ticks: &mut u32) -> bool {
    let Some((x, y)) = cursor_position() else {
        return false;
    };
    let (Ok(Some(under)), Ok(Some(current))) = (window.monitor_from_point(x as f64, y as f64), window.current_monitor()) else {
        return false;
    };
    if under.position() == current.position() {
        *away_ticks = 0;
        let work = under.work_area();
        let expected_w = (STRIP_WIDTH * under.scale_factor()).round() as u32;
        let expected_x = work.position.x + work.size.width as i32 - expected_w as i32;
        let drifted = window
            .outer_position()
            .map(|p| (p.x - expected_x).abs() > 2 || (p.y - work.position.y).abs() > 2)
            .unwrap_or(false)
            || window
                .outer_size()
                .map(|s| s.width.abs_diff(expected_w) > 2 || s.height.abs_diff(work.size.height) > 2)
                .unwrap_or(false);
        if drifted {
            let _ = place_strip(window, &under);
        }
        return false;
    }
    *away_ticks += 1;
    if *away_ticks < 2 {
        return false;
    }
    *away_ticks = 0;
    place_strip(window, &under).is_ok()
}

/// Keeps the strip taking the mouse while the user drags the orb.
#[tauri::command]
pub fn set_hit_hold(hold: bool, hit_test: State<'_, Arc<HitTest>>) {
    hit_test.hold.store(hold, Ordering::SeqCst);
}

/// The frontend reports where the orb and (when open) the panel are, in logical px.
#[tauri::command]
pub fn set_hit_rects(rects: Vec<HitRect>, hit_test: State<'_, Arc<HitTest>>) {
    *hit_test.rects.lock().unwrap() = rects;
}

/// Called when the closing animation ends: the panel is gone and focus goes back to the user's app.
#[tauri::command]
pub fn dismiss(app: tauri::AppHandle, hit_test: State<'_, Arc<HitTest>>) {
    crate::points::hide(&app);
    crate::speech::stop();
    crate::mcp::cancel_pending_approvals(&app);
    if hit_test.open.swap(false, Ordering::SeqCst) {
        hit_test.restore_focus();
    }
}
