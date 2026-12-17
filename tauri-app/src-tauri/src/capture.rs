//! Drag-to-capture: the user drags the orb (or presses Capture) and draws a box over any part of the
//! screen. That region, and only that region, becomes the next question's context. This is the only
//! way an image ever leaves the machine (PRODUCT.md, "Context only by consent").

use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder};

pub const CAPTURE_LABEL: &str = "capture";
/// Longest side of the image sent to the model; larger captures are scaled down.
pub(crate) const MAX_SIDE: u32 = 1600;
/// Longest side of the thumbnail shown in the panel.
pub(crate) const THUMB_SIDE: u32 = 360;

#[derive(Default)]
pub struct CaptureState {
    /// The monitor being captured: its top-left and size in physical px, and its scale factor.
    monitor: Mutex<Option<(PhysicalPosition<i32>, tauri::PhysicalSize<u32>, f64)>>,
    /// The last region captured, so "show me" can light up things inside it.
    last: Mutex<Option<crate::points::Captured>>,
    /// Downscaled 64px RGB signature of the most recent capture, used to detect UI changes.
    last_sample: Mutex<Option<Vec<u8>>>,
}

/// Result of re-capturing the user-approved region after a follow-along click settles.
pub struct Recaptured {
    pub png_b64: String,
    pub thumb_url: String,
    /// True when almost nothing changed inside the captured region since the previous step.
    pub unchanged: bool,
}

const SAMPLE_SIDE: u32 = 64;
const SETTLE_INITIAL_MS: u64 = 320;
const SETTLE_STEP_MS: u64 = 180;
const SETTLE_MAX_STEPS: usize = 4;
const SETTLE_DIFF_THRESHOLD: f32 = 0.012;
const UNCHANGED_DIFF_THRESHOLD: f32 = 0.003;

impl CaptureState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn last(&self) -> Option<crate::points::Captured> {
        *self.last.lock().unwrap()
    }

    pub fn clear_last(&self) {
        *self.last.lock().unwrap() = None;
        *self.last_sample.lock().unwrap() = None;
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Region {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Serialize)]
struct CaptureReady {
    /// A small PNG data URL for the panel.
    thumb: String,
}

/// Creates the (hidden) overlay window. Called once at startup: creating a window inside a
/// synchronous command deadlocks the main thread on Windows, and a ready window opens instantly.
pub fn create_window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    if let Some(window) = app.get_webview_window(CAPTURE_LABEL) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, CAPTURE_LABEL, WebviewUrl::default())
        .title("Aside capture")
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
    Ok(window)
}

/// Opens the full-screen overlay where the user draws the region. Async, so it never runs on
/// (and can never block) the main thread.
#[tauri::command]
pub async fn start_capture(app: AppHandle, state: State<'_, Arc<CaptureState>>) -> Result<(), String> {
    open_overlay(&app, &state).map_err(|err| err.to_string())
}

fn open_overlay(app: &AppHandle, state: &CaptureState) -> tauri::Result<()> {
    let window = create_window(app)?;

    let monitor = match crate::popup::cursor_position() {
        Some((x, y)) => app.monitor_from_point(x as f64, y as f64)?,
        None => None,
    }
    .or(window.primary_monitor()?);
    let Some(monitor) = monitor else {
        return Ok(());
    };
    *state.monitor.lock().unwrap() = Some((*monitor.position(), *monitor.size(), monitor.scale_factor()));
    window.set_position(*monitor.position())?;
    window.set_size(*monitor.size())?;
    window.show()?;
    window.set_focus()?;
    window.emit("capture-start", ())?;
    Ok(())
}

#[tauri::command]
pub fn cancel_capture(app: AppHandle) {
    if let Some(window) = app.get_webview_window(CAPTURE_LABEL) {
        let _ = window.hide();
    }
}

/// The user drew a region (logical px, relative to the overlay). Grab it once the overlay is gone.
#[tauri::command]
pub fn finish_capture(app: AppHandle, state: State<'_, Arc<CaptureState>>, region: Region) {
    if let Some(window) = app.get_webview_window(CAPTURE_LABEL) {
        let _ = window.hide();
    }
    let Some((origin, size, scale)) = *state.monitor.lock().unwrap() else {
        return;
    };
    let x = origin.x + (region.x * scale).round() as i32;
    let y = origin.y + (region.y * scale).round() as i32;
    let width = (region.width * scale).round().max(1.0) as u32;
    let height = (region.height * scale).round().max(1.0) as u32;
    *state.last.lock().unwrap() = Some(crate::points::Captured {
        x,
        y,
        width,
        height,
        monitor_x: origin.x,
        monitor_y: origin.y,
        monitor_width: size.width,
        monitor_height: size.height,
        scale,
    });

    let capture_state = Arc::clone(&state);
    std::thread::spawn(move || {
        // Let the overlay disappear from the screen before grabbing it.
        std::thread::sleep(Duration::from_millis(150));
        let Some(rgb) = grab(x, y, width, height) else {
            crate::diag::error(format!("capture failed ({width}x{height})"));
            return;
        };
        crate::diag::info(format!("captured {width}x{height}"));
        *capture_state.last_sample.lock().unwrap() = Some(shrink(&rgb, width, height, SAMPLE_SIDE).0);
        let (image, w, h) = shrink(&rgb, width, height, MAX_SIDE);
        let (thumb, tw, th) = shrink(&rgb, width, height, THUMB_SIDE);
        let (Some(png), Some(thumb_png)) = (encode_png(&image, w, h), encode_png(&thumb, tw, th)) else {
            return;
        };
        let b64 = base64::engine::general_purpose::STANDARD;
        app.state::<crate::ai::AiState>().set_pending_image(Some(b64.encode(png)));
        let thumb = format!("data:image/png;base64,{}", b64.encode(thumb_png));
        let _ = app.emit_to(crate::popup::POPUP_LABEL, "capture-ready", CaptureReady { thumb });
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = crate::summon(&handle, None);
        });
    });
}

/// Re-grabs the user-approved capture region after a follow-along click once menus or dialogs settle.
pub fn recapture_settled(state: &CaptureState) -> Option<Recaptured> {
    let captured = state.last()?;
    std::thread::sleep(Duration::from_millis(SETTLE_INITIAL_MS));

    let mut rgb = grab(captured.x, captured.y, captured.width, captured.height)?;
    let mut sample = shrink(&rgb, captured.width, captured.height, SAMPLE_SIDE).0;

    for _ in 0..SETTLE_MAX_STEPS {
        std::thread::sleep(Duration::from_millis(SETTLE_STEP_MS));
        let Some(next_rgb) = grab(captured.x, captured.y, captured.width, captured.height) else {
            break;
        };
        let next_sample = shrink(&next_rgb, captured.width, captured.height, SAMPLE_SIDE).0;
        let moving = changed_ratio(&sample, &next_sample);
        rgb = next_rgb;
        sample = next_sample;
        if moving < SETTLE_DIFF_THRESHOLD {
            break;
        }
    }

    let unchanged = {
        let mut prev = state.last_sample.lock().unwrap();
        let same = prev
            .as_ref()
            .is_some_and(|old| changed_ratio(old, &sample) < UNCHANGED_DIFF_THRESHOLD);
        *prev = Some(sample);
        same
    };

    let (image, w, h) = shrink(&rgb, captured.width, captured.height, MAX_SIDE);
    let (thumb, tw, th) = shrink(&rgb, captured.width, captured.height, THUMB_SIDE);
    let (png, thumb_png) = (encode_png(&image, w, h)?, encode_png(&thumb, tw, th)?);
    let b64 = base64::engine::general_purpose::STANDARD;
    Some(Recaptured {
        png_b64: b64.encode(png),
        thumb_url: format!("data:image/png;base64,{}", b64.encode(thumb_png)),
        unchanged,
    })
}

/// Fraction of RGB pixels whose total channel delta exceeds minor rendering/subpixel noise.
fn changed_ratio(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.len() < 3 {
        return 1.0;
    }
    let pixels = a.len() / 3;
    let changed = a
        .chunks_exact(3)
        .zip(b.chunks_exact(3))
        .filter(|(pa, pb)| {
            let dr = (pa[0] as i32 - pb[0] as i32).unsigned_abs();
            let dg = (pa[1] as i32 - pb[1] as i32).unsigned_abs();
            let db = (pa[2] as i32 - pb[2] as i32).unsigned_abs();
            dr + dg + db > 24
        })
        .count();
    changed as f32 / pixels as f32
}

/// Box-filter downscale of an RGB image so its longest side is at most `max`.
pub(crate) fn shrink(rgb: &[u8], w: u32, h: u32, max: u32) -> (Vec<u8>, u32, u32) {
    let long = w.max(h);
    if long <= max {
        return (rgb.to_vec(), w, h);
    }
    let ratio = max as f64 / long as f64;
    let (nw, nh) = (((w as f64) * ratio).round().max(1.0) as u32, ((h as f64) * ratio).round().max(1.0) as u32);
    let mut out = vec![0u8; (nw * nh * 3) as usize];
    for oy in 0..nh {
        let y0 = (oy as f64 / ratio) as u32;
        let y1 = (((oy + 1) as f64 / ratio) as u32).clamp(y0 + 1, h);
        for ox in 0..nw {
            let x0 = (ox as f64 / ratio) as u32;
            let x1 = (((ox + 1) as f64 / ratio) as u32).clamp(x0 + 1, w);
            let mut sum = [0u32; 3];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w + sx) * 3) as usize;
                    sum[0] += rgb[i] as u32;
                    sum[1] += rgb[i + 1] as u32;
                    sum[2] += rgb[i + 2] as u32;
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            let o = ((oy * nw + ox) * 3) as usize;
            out[o] = (sum[0] / n) as u8;
            out[o + 1] = (sum[1] / n) as u8;
            out[o + 2] = (sum[2] / n) as u8;
        }
    }
    (out, nw, nh)
}

pub(crate) fn encode_png(rgb: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut encoder = png::Encoder::new(&mut bytes, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgb).ok()?;
    }
    Some(bytes.into_inner())
}

/// Copies a region of the screen (physical px) as RGB.
#[cfg(windows)]
fn grab(x: i32, y: i32, w: u32, h: u32) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
        CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
        SRCCOPY, SelectObject,
    };

    let (wi, hi) = (w as i32, h as i32);
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, wi, hi);
        let old = SelectObject(memory, bitmap.into());
        let copied = BitBlt(memory, 0, 0, wi, hi, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wi,
                biHeight: -hi,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(memory, bitmap, 0, h, Some(bgra.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        if !copied || lines == 0 {
            return None;
        }
    }
    Some(bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect())
}

#[cfg(not(windows))]
fn grab(_x: i32, _y: i32, _w: u32, _h: u32) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::changed_ratio;

    #[test]
    fn changed_ratio_ignores_minor_noise_and_spots_real_changes() {
        let base = vec![100u8; 300];
        let mut slight = base.clone();
        slight[0] = 106;
        slight[1] = 105;
        assert_eq!(changed_ratio(&base, &slight), 0.0);

        let mut moved = base.clone();
        for p in moved.chunks_exact_mut(3).take(25) {
            p[0] = 200;
        }
        assert!((changed_ratio(&base, &moved) - 0.25).abs() < 0.001);
    }
}
