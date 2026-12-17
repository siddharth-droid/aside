//! Dropping files onto the orb or open panel (PRODUCT.md v5):
//! images (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.gif`, `.tiff`), PDFs (`.pdf`),
//! and text/code/config files become context for the next question.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use flate2::read::ZlibDecoder;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::capture::{CaptureState, MAX_SIDE, THUMB_SIDE, encode_png, shrink};
use crate::popup::POPUP_LABEL;

const MAX_RAW_TEXT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PDF_BYTES: u64 = 24 * 1024 * 1024;
const MAX_CONTEXT_CHARS: usize = 32_000;

#[derive(Clone, Serialize)]
struct FileReadyPayload {
    name: String,
    content: String,
    truncated: bool,
}

#[derive(Clone, Serialize)]
struct ImageReadyPayload {
    thumb: String,
}

#[derive(Clone, Serialize)]
struct FileErrorPayload {
    message: String,
}

#[derive(Clone, Copy, Serialize)]
pub struct DragHoverPayload {
    pub over: bool,
}

pub enum LoadedFile {
    Image { png_b64: String, thumb_url: String },
    Text { name: String, content: String, truncated: bool },
}

/// Processes a dropped file on a background thread and opens Aside with it attached.
pub fn handle_dropped_paths(app: &AppHandle, paths: Vec<PathBuf>) {
    let Some(path) = paths.into_iter().next() else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        match load_file(&path) {
            Ok(LoadedFile::Image { png_b64, thumb_url }) => {
                app.state::<Arc<CaptureState>>().clear_last();
                app.state::<crate::ai::AiState>().set_pending_image(Some(png_b64));
                let _ = app.emit_to(POPUP_LABEL, "capture-ready", ImageReadyPayload { thumb: thumb_url });
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = crate::summon(&handle, None);
                });
            }
            Ok(LoadedFile::Text { name, content, truncated }) => {
                crate::diag::info(format!("dropped file attached ({} chars)", content.chars().count()));
                let _ = app.emit_to(
                    POPUP_LABEL,
                    "file-ready",
                    FileReadyPayload { name, content, truncated },
                );
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = crate::summon(&handle, None);
                });
            }
            Err(message) => {
                crate::diag::warn(format!("file drop rejected: {message}"));
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = crate::summon(&handle, None);
                    let _ = handle.emit_to(POPUP_LABEL, "file-error", FileErrorPayload { message });
                });
            }
        }
    });
}

#[tauri::command]
pub fn attach_dropped_file(app: AppHandle, path: String) {
    handle_dropped_paths(&app, vec![PathBuf::from(path)]);
}

pub fn load_file(path: &Path) -> Result<LoadedFile, String> {
    let meta = std::fs::metadata(path).map_err(|_| "Couldn't read that file.".to_string())?;
    if meta.is_dir() {
        return Err("Drop a single file rather than a folder.".into());
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff") {
        let (rgb, w, h) = decode_image(path)?;
        let (image, iw, ih) = shrink(&rgb, w, h, MAX_SIDE);
        let (thumb, tw, th) = shrink(&rgb, w, h, THUMB_SIDE);
        let png = encode_png(&image, iw, ih).ok_or("Couldn't encode the dropped image.")?;
        let thumb_png = encode_png(&thumb, tw, th).ok_or("Couldn't encode image preview.")?;
        let b64 = base64::engine::general_purpose::STANDARD;
        return Ok(LoadedFile::Image {
            png_b64: b64.encode(png),
            thumb_url: format!("data:image/png;base64,{}", b64.encode(thumb_png)),
        });
    }

    if ext == "pdf" {
        if meta.len() > MAX_PDF_BYTES {
            return Err("That PDF is over 24 MB. Try a smaller document or drag the orb over the open page.".into());
        }
        let bytes = std::fs::read(path).map_err(|_| "Couldn't read that PDF.".to_string())?;
        let extracted = extract_pdf_text(&bytes);
        if extracted.trim().is_empty() {
            return Err(
                "That PDF has no selectable text (it may be a scan). Open it and drag the orb over the page instead."
                    .into(),
            );
        }
        let (content, truncated) = cap_text(&extracted);
        return Ok(LoadedFile::Text { name, content, truncated });
    }

    if meta.len() > MAX_RAW_TEXT_BYTES {
        return Err("That file is over 4 MB. Drop an image, PDF, or text/code file under 4 MB.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "Couldn't read that file.".to_string())?;
    let decoded = decode_text_bytes(&bytes)
        .ok_or_else(|| "Unsupported binary file. Drop an image, PDF, or text/code file.".to_string())?;
    if decoded.trim().is_empty() {
        return Err("That file is empty.".into());
    }
    let (content, truncated) = cap_text(&decoded);
    Ok(LoadedFile::Text { name, content, truncated })
}

fn cap_text(text: &str) -> (String, bool) {
    let trimmed = text.trim();
    let total = trimmed.chars().count();
    if total <= MAX_CONTEXT_CHARS {
        return (trimmed.to_string(), false);
    }
    let mut clipped: String = trimmed.chars().take(MAX_CONTEXT_CHARS).collect();
    clipped.push_str("\n\n[Truncated to first 32 KB]");
    (clipped, true)
}

fn decode_text_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&units).ok();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&units).ok();
    }
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if body.iter().take(8192).any(|&b| b == 0) {
        return None;
    }
    std::str::from_utf8(body).ok().map(str::to_owned)
}

fn decode_image(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        if let Ok(decoded) = decode_png_file(path) {
            return Ok(decoded);
        }
    }
    decode_image_wic(path)
}

fn decode_png_file(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = &buf[..info.buffer_size()];
    let rgb = match info.color_type {
        png::ColorType::Rgb => bytes.to_vec(),
        png::ColorType::Rgba => bytes
            .chunks_exact(4)
            .flat_map(|p| {
                let a = p[3] as u32;
                let blend = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                [blend(p[0]), blend(p[1]), blend(p[2])]
            })
            .collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g, g, g]).collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .chunks_exact(2)
            .flat_map(|p| {
                let a = p[1] as u32;
                let v = ((p[0] as u32 * a + 255 * (255 - a)) / 255) as u8;
                [v, v, v]
            })
            .collect(),
        png::ColorType::Indexed => return Err("Indexed PNG requires WIC fallback.".into()),
    };
    Ok((rgb, info.width, info.height))
}

#[cfg(windows)]
fn decode_image_wic(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::core::HSTRING;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| "Couldn't initialize Windows image decoder.".to_string())?;
        let wide = HSTRING::from(path.as_os_str());
        let decoder = factory
            .CreateDecoderFromFilename(
                &wide,
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|_| "Couldn't decode that image file.".to_string())?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|_| "Couldn't read image frame.".to_string())?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame
            .GetSize(&mut w, &mut h)
            .map_err(|_| "Couldn't read image dimensions.".to_string())?;
        if w == 0 || h == 0 {
            return Err("Image has zero dimensions.".into());
        }
        let converter = factory
            .CreateFormatConverter()
            .map_err(|_| "Couldn't create pixel converter.".to_string())?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat24bppRGB,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|_| "Couldn't convert image pixels.".to_string())?;
        let stride = w * 3;
        let mut rgb = vec![0u8; (stride * h) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut rgb)
            .map_err(|_| "Couldn't copy image pixels.".to_string())?;
        Ok((rgb, w, h))
    }
}

#[cfg(not(windows))]
fn decode_image_wic(_path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    Err("Only PNG images are supported on this platform.".into())
}

/// Pure-Rust PDF text extractor supporting uncompressed and FlateDecode content streams,
/// parenthesized strings with escapes, hex / UTF-16BE strings, and TJ arrays.
fn extract_pdf_text(pdf: &[u8]) -> String {
    let mut out = String::new();
    let mut cursor = 0;

    while let Some(stream_pos) = find_subslice(&pdf[cursor..], b"stream") {
        let abs_stream = cursor + stream_pos;
        // Confirm `stream` is not part of `endstream`.
        if abs_stream >= 3 && &pdf[abs_stream - 3..abs_stream] == b"end" {
            cursor = abs_stream + 6;
            continue;
        }
        let mut data_start = abs_stream + 6;
        if pdf.get(data_start) == Some(&b'\r') && pdf.get(data_start + 1) == Some(&b'\n') {
            data_start += 2;
        } else if pdf.get(data_start) == Some(&b'\n') {
            data_start += 1;
        } else {
            cursor = abs_stream + 6;
            continue;
        }

        let Some(end_rel) = find_subslice(&pdf[data_start..], b"endstream") else {
            break;
        };
        let mut data_end = data_start + end_rel;
        while data_end > data_start && matches!(pdf[data_end - 1], b'\r' | b'\n' | b' ') {
            data_end -= 1;
        }

        let header_start = abs_stream.saturating_sub(512);
        let dict_slice = &pdf[header_start..abs_stream];
        let is_flate = find_subslice(dict_slice, b"/FlateDecode").is_some();
        let is_image = find_subslice(dict_slice, b"/Subtype /Image").is_some()
            || find_subslice(dict_slice, b"/Subtype/Image").is_some();

        if !is_image && data_end > data_start {
            let raw = &pdf[data_start..data_end];
            let decoded_stream = if is_flate {
                let mut z = ZlibDecoder::new(raw);
                let mut buf = Vec::new();
                if z.read_to_end(&mut buf).is_ok() {
                    Some(buf)
                } else {
                    None
                }
            } else {
                Some(raw.to_vec())
            };

            if let Some(content) = decoded_stream {
                if find_subslice(&content, b"BT").is_some() {
                    extract_text_blocks(&content, &mut out);
                }
            }
        }

        cursor = data_start + end_rel + 9;
        if out.len() > MAX_CONTEXT_CHARS * 2 {
            break;
        }
    }

    collapse_blank_lines(&out)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_text_blocks(stream: &[u8], out: &mut String) {
    let mut i = 0;
    while let Some(bt) = find_subslice(&stream[i..], b"BT") {
        let start = i + bt + 2;
        let end = find_subslice(&stream[start..], b"ET")
            .map(|e| start + e)
            .unwrap_or(stream.len());
        parse_bt_block(&stream[start..end], out);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        i = (end + 2).min(stream.len());
    }
}

fn parse_bt_block(block: &[u8], out: &mut String) {
    let mut i = 0;
    while i < block.len() {
        match block[i] {
            b'(' => {
                let (s, next) = read_pdf_literal_string(block, i);
                out.push_str(&s);
                i = next;
            }
            b'<' if block.get(i + 1) != Some(&b'<') => {
                let (s, next) = read_pdf_hex_string(block, i);
                out.push_str(&s);
                i = next;
            }
            b'[' => {
                i += 1;
                while i < block.len() && block[i] != b']' {
                    if block[i] == b'(' {
                        let (s, next) = read_pdf_literal_string(block, i);
                        out.push_str(&s);
                        i = next;
                    } else if block[i] == b'<' && block.get(i + 1) != Some(&b'<') {
                        let (s, next) = read_pdf_hex_string(block, i);
                        out.push_str(&s);
                        i = next;
                    } else if block[i] == b'-' {
                        // Large negative kerning in TJ arrays represents a word space.
                        let start = i + 1;
                        let mut end = start;
                        while end < block.len() && (block[end].is_ascii_digit() || block[end] == b'.') {
                            end += 1;
                        }
                        if let Ok(num_str) = std::str::from_utf8(&block[start..end]) {
                            if num_str.parse::<f32>().unwrap_or(0.0) >= 120.0 && !out.ends_with(' ') {
                                out.push(' ');
                            }
                        }
                        i = end.max(i + 1);
                    } else {
                        i += 1;
                    }
                }
                i = (i + 1).min(block.len());
            }
            b'T' => {
                let op2 = block.get(i + 1).copied().unwrap_or(0);
                let boundary_before = i == 0 || block[i - 1].is_ascii_whitespace() || matches!(block[i - 1], b']' | b')' | b'>');
                let boundary_after = i + 2 >= block.len() || block[i + 2].is_ascii_whitespace() || matches!(block[i + 2], b'(' | b'[' | b'<' | b'/');
                if boundary_before && boundary_after && matches!(op2, b'd' | b'D' | b'*') {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push('\n');
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            b'\'' | b'"' => {
                if !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
}

fn read_pdf_literal_string(bytes: &[u8], start: usize) -> (String, usize) {
    let mut depth = 0usize;
    let mut i = start;
    let mut raw = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'n' => raw.push(b'\n'),
                b'r' => raw.push(b'\r'),
                b't' => raw.push(b'\t'),
                b'b' => raw.push(0x08),
                b'f' => raw.push(0x0C),
                b'(' => raw.push(b'('),
                b')' => raw.push(b')'),
                b'\\' => raw.push(b'\\'),
                b'\r' => {
                    if bytes.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                }
                b'\n' => {}
                c if (b'0'..=b'7').contains(&c) => {
                    let mut oct = (c - b'0') as u8;
                    for _ in 0..2 {
                        if let Some(&nc) = bytes.get(i + 1) {
                            if (b'0'..=b'7').contains(&nc) {
                                oct = oct.wrapping_mul(8).wrapping_add(nc - b'0');
                                i += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    raw.push(oct);
                }
                other => raw.push(other),
            }
            i += 1;
            continue;
        }
        if b == b'(' {
            if depth > 0 {
                raw.push(b'(');
            }
            depth += 1;
        } else if b == b')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                i += 1;
                break;
            }
            raw.push(b')');
        } else if depth > 0 {
            raw.push(b);
        }
        i += 1;
    }
    (decode_pdf_bytes(&raw), i)
}

fn read_pdf_hex_string(bytes: &[u8], start: usize) -> (String, usize) {
    let mut i = start + 1;
    let mut hex = Vec::new();
    while i < bytes.len() && bytes[i] != b'>' {
        if !bytes[i].is_ascii_whitespace() {
            hex.push(bytes[i]);
        }
        i += 1;
    }
    if hex.len() % 2 == 1 {
        hex.push(b'0');
    }
    let mut raw = Vec::with_capacity(hex.len() / 2);
    for pair in hex.chunks_exact(2) {
        if let Ok(s) = std::str::from_utf8(pair) {
            if let Ok(v) = u8::from_str_radix(s, 16) {
                raw.push(v);
            }
        }
    }
    (decode_pdf_bytes(&raw), (i + 1).min(bytes.len()))
}

fn decode_pdf_bytes(raw: &[u8]) -> String {
    if raw.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&units) {
            return s;
        }
    }
    raw.iter()
        .map(|&b| if b >= 0x20 || b == b'\n' || b == b'\t' { b as char } else { ' ' })
        .collect()
}

fn collapse_blank_lines(text: &str) -> String {
    let mut out = String::new();
    let mut blanks = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blanks += 1;
            if blanks <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blanks = 0;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed);
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    #[test]
    fn decodes_utf8_and_rejects_nul_binaries() {
        assert_eq!(decode_text_bytes(b"hello rust").as_deref(), Some("hello rust"));
        assert_eq!(decode_text_bytes(&[0xFF, 0xFE, b'H', 0, b'i', 0]).as_deref(), Some("Hi"));
        assert_eq!(decode_text_bytes(&[0x89, b'P', b'N', b'G', 0x00, 0x01]), None);
    }

    #[test]
    fn extracts_flate_compressed_pdf_text_streams() {
        let content = b"BT /F1 12 Tf 72 712 Td [(Aside) -200 (reads) -180 (PDFs!)] TJ T* (Second line) Tj ET";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(content).unwrap();
        let compressed = enc.finish().unwrap();

        let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Length 99 /Filter /FlateDecode >>\nstream\r\n".to_vec();
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\r\nendstream\nendobj\n%%EOF");

        let extracted = extract_pdf_text(&pdf);
        assert_eq!(extracted, "Aside reads PDFs!\nSecond line");
    }
}
