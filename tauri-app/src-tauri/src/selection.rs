//! Reads the user's text selection from the app they were in, and pastes answers back into it.
//!
//! Windows has no reliable cross-app "selected text" API, so this does what clipboard tools do:
//! save the whole clipboard, send Ctrl+C (or Ctrl+V) to the user's app, then put the clipboard back
//! exactly as it was. Nothing is read unless the user summons Aside.

/// Longest selection sent as context, in characters.
const MAX_SELECTION: usize = 12_000;

#[cfg(windows)]
mod platform {
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
        VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    /// An unassigned virtual key: tapping it before releasing Alt or Win stops the release
    /// from opening the app's menu bar or the Start menu.
    const VK_NOOP: u16 = 0xE8;

    /// Clipboard formats whose data isn't a plain memory block; they can't be copied byte for byte.
    fn is_handle_format(format: u32) -> bool {
        matches!(format, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E) || (0x200..=0x3FF).contains(&format)
    }

    fn open() -> bool {
        for _ in 0..10 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return true;
            }
            sleep(Duration::from_millis(15));
        }
        false
    }

    /// Everything on the clipboard, so it can be put back after we borrow it.
    pub struct Saved(Vec<(u32, Vec<u8>)>);

    pub fn save() -> Saved {
        let mut items = Vec::new();
        if !open() {
            return Saved(items);
        }
        unsafe {
            let mut format = EnumClipboardFormats(0);
            while format != 0 {
                if !is_handle_format(format) {
                    if let Ok(handle) = GetClipboardData(format) {
                        let global = HGLOBAL(handle.0);
                        let size = GlobalSize(global);
                        let ptr = GlobalLock(global) as *const u8;
                        if !ptr.is_null() && size > 0 {
                            items.push((format, std::slice::from_raw_parts(ptr, size).to_vec()));
                        }
                        let _ = GlobalUnlock(global);
                    }
                }
                format = EnumClipboardFormats(format);
            }
            let _ = CloseClipboard();
        }
        Saved(items)
    }

    fn put(items: &[(u32, Vec<u8>)]) {
        if !open() {
            return;
        }
        unsafe {
            let _ = EmptyClipboard();
            for (format, bytes) in items {
                let Ok(global) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else {
                    continue;
                };
                let ptr = GlobalLock(global) as *mut u8;
                if ptr.is_null() {
                    continue;
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                let _ = GlobalUnlock(global);
                // On success the clipboard owns the memory.
                let _ = SetClipboardData(*format, Some(HANDLE(global.0)));
            }
            let _ = CloseClipboard();
        }
    }

    pub fn restore(saved: &Saved) {
        put(&saved.0);
    }

    fn read_text() -> Option<String> {
        if !open() {
            return None;
        }
        let text = unsafe {
            GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|handle| {
                let global = HGLOBAL(handle.0);
                let ptr = GlobalLock(global) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let _ = GlobalUnlock(global);
                Some(text)
            })
        };
        unsafe {
            let _ = CloseClipboard();
        }
        text
    }

    fn write_text(text: &str) {
        let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        put(&[(CF_UNICODETEXT.0 as u32, bytes)]);
    }

    fn key(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send(inputs: &[INPUT]) {
        unsafe {
            SendInput(inputs, size_of::<INPUT>() as i32);
        }
    }

    /// Lets go of any modifier still held from the trigger, so our Ctrl+C isn't Ctrl+Alt+C.
    fn release_modifiers() {
        let held = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
        let mods = [VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN, VK_LCONTROL, VK_RCONTROL];
        let down: Vec<VIRTUAL_KEY> = mods.into_iter().filter(|&vk| held(vk)).collect();
        if down.is_empty() {
            return;
        }
        let mut inputs = vec![key(VK_NOOP, false), key(VK_NOOP, true)];
        inputs.extend(down.iter().map(|vk| key(vk.0, true)));
        send(&inputs);
    }

    fn chord(letter: u16) {
        release_modifiers();
        send(&[
            key(VK_CONTROL.0, false),
            key(letter, false),
            key(letter, true),
            key(VK_CONTROL.0, true),
        ]);
    }

    /// Makes sure the user's app has focus before we send it keys.
    fn focus(target: isize) {
        if target == 0 {
            return;
        }
        let hwnd = HWND(target as *mut _);
        if unsafe { GetForegroundWindow() } != hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            sleep(Duration::from_millis(60));
        }
    }

    pub fn copy_selection(target: isize) -> Option<String> {
        focus(target);
        let saved = save();
        let before = unsafe { GetClipboardSequenceNumber() };
        chord(b'C' as u16);

        let start = Instant::now();
        let mut changed = false;
        while start.elapsed() < Duration::from_millis(300) {
            sleep(Duration::from_millis(15));
            if unsafe { GetClipboardSequenceNumber() } != before {
                changed = true;
                // Give the app a moment to finish writing every format.
                sleep(Duration::from_millis(20));
                break;
            }
        }
        if !changed {
            return None;
        }
        let text = read_text();
        restore(&saved);
        text
    }

    pub fn paste(target: isize, text: &str) {
        let saved = save();
        write_text(text);
        focus(target);
        sleep(Duration::from_millis(80));
        chord(b'V' as u16);
        // Apps read the clipboard when they handle the keystroke; wait before putting it back.
        sleep(Duration::from_millis(400));
        restore(&saved);
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn copy_selection(_target: isize) -> Option<String> {
        None
    }
    pub fn paste(_target: isize, _text: &str) {}
}

/// The text selected in `target` (the user's app), if any. Blocks for up to about a third of a second.
pub fn copy_selection(target: isize) -> Option<String> {
    let text = platform::copy_selection(target)?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(MAX_SELECTION).collect())
}

/// Replaces the selection in `target` with `text`, leaving the user's clipboard as it was.
pub fn paste(target: isize, text: &str) {
    platform::paste(target, text);
}
