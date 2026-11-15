//! System-wide trigger (modifiers + mouse button or key), implemented with low-level
//! mouse and keyboard hooks on one dedicated thread. Also records a new trigger on request.
//!
//! The hooks only decide whether to swallow an event and post a message to the hook
//! thread; the message loop then calls the `on_event` callback.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU,
    VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_QUIT, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1, XBUTTON2,
};

use crate::settings::{is_modifier_vk, Input, Modifiers, MouseButton, Rejection, Trigger};

/// What the listener reports to its callback.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// The current trigger was pressed.
    Pressed,
    /// Recording captured a valid combo. Recording has ended.
    Recorded(Trigger),
    /// Recording captured an invalid combo. Recording continues.
    Rejected(Rejection),
    /// Esc was pressed while recording. Recording has ended.
    Cancelled,
}

// Messages posted from the hooks to the hook thread.
const WM_PRESSED: u32 = WM_APP + 1;
const WM_RECORDED: u32 = WM_APP + 2;
const WM_REJECTED: u32 = WM_APP + 3;
const WM_CANCELLED: u32 = WM_APP + 4;
/// Send the mask key so a swallowed Alt/Win combo doesn't open the menu bar or Start menu.
const WM_MASK: u32 = WM_APP + 5;

/// Unassigned virtual key, injected between a Win/Alt press and release (as AutoHotkey does).
const MASK_VK: u16 = 0xE8;
const LLMHF_INJECTED: u32 = 0x1;

static RECORDING: AtomicBool = AtomicBool::new(false);
/// Key whose auto-repeats and release are swallowed (0 = none).
static HELD_KEY: AtomicU32 = AtomicU32::new(0);
/// Mouse buttons whose release is swallowed (bit per `MouseButton`).
static HELD_BUTTONS: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// The current trigger, shared with app state. Set on the hook thread only.
    static CURRENT: RefCell<Option<Arc<Mutex<Trigger>>>> = const { RefCell::new(None) };
}

/// A running listener. Call `stop` to remove the hooks and end its thread.
pub struct Listener {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// The next press is captured as a new trigger instead of firing the current one.
    pub fn start_recording(&self) {
        RECORDING.store(true, Ordering::SeqCst);
    }

    pub fn cancel_recording(&self) {
        RECORDING.store(false, Ordering::SeqCst);
    }

    pub fn stop(&mut self) {
        if let Some(thread) = self.thread.take() {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = thread.join();
        }
    }
}

/// Starts both hooks on a dedicated thread. `trigger` is read at the moment of each press,
/// so changes apply immediately. `on_event` runs on that thread, never inside a hook.
pub fn start(
    trigger: Arc<Mutex<Trigger>>,
    on_event: impl Fn(Event) + Send + 'static,
) -> windows::core::Result<Listener> {
    let (tx, rx) = mpsc::channel();

    let thread = thread::spawn(move || unsafe {
        CURRENT.with(|current| *current.borrow_mut() = Some(trigger));

        // Make sure this thread has a message queue before anyone posts to it.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

        let hooks = GetModuleHandleW(None).and_then(|module| {
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(module.into()), 0)?;
            match SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(module.into()), 0) {
                Ok(keyboard) => Ok((mouse, keyboard)),
                Err(err) => {
                    let _ = UnhookWindowsHookEx(mouse);
                    Err(err)
                }
            }
        });
        let (mouse_hook, keyboard_hook) = match hooks {
            Ok(hooks) => hooks,
            Err(err) => {
                let _ = tx.send(Err(err));
                return;
            }
        };
        let _ = tx.send(Ok(GetCurrentThreadId()));

        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                WM_PRESSED => on_event(Event::Pressed),
                WM_RECORDED => on_event(Event::Recorded(unpack(msg.lParam.0 as u32))),
                WM_REJECTED => on_event(Event::Rejected(if msg.wParam.0 == 1 {
                    Rejection::ClickNotAllowed
                } else {
                    Rejection::NeedsModifier
                })),
                WM_CANCELLED => on_event(Event::Cancelled),
                WM_MASK => send_mask_key(),
                _ => {}
            }
        }

        let _ = UnhookWindowsHookEx(keyboard_hook);
        let _ = UnhookWindowsHookEx(mouse_hook);
    });

    let thread_id = rx.recv().expect("trigger thread exited before reporting")?;
    Ok(Listener {
        thread_id,
        thread: Some(thread),
    })
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            if info.flags & LLMHF_INJECTED == 0 && handle_mouse(wparam.0 as u32, info) {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if (info.flags & LLKHF_INJECTED).0 == 0 && handle_key(wparam.0 as u32, info.vkCode as u16) {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

/// Returns true to swallow the mouse event.
fn handle_mouse(message: u32, info: &MSLLHOOKSTRUCT) -> bool {
    let side_button = || match (info.mouseData >> 16) as u16 {
        XBUTTON1 => Some(MouseButton::X1),
        XBUTTON2 => Some(MouseButton::X2),
        _ => None,
    };
    match message {
        WM_MBUTTONDOWN => button_down(MouseButton::Middle),
        WM_XBUTTONDOWN => side_button().is_some_and(button_down),
        WM_MBUTTONUP => button_up(MouseButton::Middle),
        WM_XBUTTONUP => side_button().is_some_and(button_up),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            // Plain clicks pass through so the Settings window stays usable while recording.
            if RECORDING.load(Ordering::SeqCst) && current_modifiers().any() {
                post(WM_REJECTED, 1, 0);
            }
            false
        }
        _ => false,
    }
}

fn button_down(button: MouseButton) -> bool {
    let trigger = Trigger {
        modifiers: current_modifiers(),
        input: Input::Mouse { button },
    };
    if RECORDING.load(Ordering::SeqCst) {
        record(trigger);
    } else if is_current(&trigger) {
        fire(&trigger);
    } else {
        return false;
    }
    HELD_BUTTONS.fetch_or(button_bit(button), Ordering::SeqCst);
    true
}

fn button_up(button: MouseButton) -> bool {
    let bit = button_bit(button);
    HELD_BUTTONS.fetch_and(!bit, Ordering::SeqCst) & bit != 0
}

/// Returns true to swallow the key event.
fn handle_key(message: u32, vk: u16) -> bool {
    if is_modifier_vk(vk) {
        return false;
    }
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            // Auto-repeat of a key we already swallowed.
            if HELD_KEY.load(Ordering::SeqCst) == vk as u32 {
                return true;
            }
            let trigger = Trigger {
                modifiers: current_modifiers(),
                input: Input::Key { vk },
            };
            if RECORDING.load(Ordering::SeqCst) {
                if vk == VK_ESCAPE.0 && !trigger.modifiers.any() {
                    RECORDING.store(false, Ordering::SeqCst);
                    post(WM_CANCELLED, 0, 0);
                } else {
                    record(trigger);
                }
            } else if is_current(&trigger) {
                fire(&trigger);
            } else {
                return false;
            }
            HELD_KEY.store(vk as u32, Ordering::SeqCst);
            true
        }
        WM_KEYUP | WM_SYSKEYUP => HELD_KEY
            .compare_exchange(vk as u32, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok(),
        _ => false,
    }
}

fn record(trigger: Trigger) {
    match trigger.validate() {
        Ok(()) => {
            RECORDING.store(false, Ordering::SeqCst);
            mask_if_needed(&trigger);
            post(WM_RECORDED, 0, pack(&trigger) as isize);
        }
        Err(rejection) => post(WM_REJECTED, (rejection == Rejection::ClickNotAllowed) as usize, 0),
    }
}

fn fire(trigger: &Trigger) {
    mask_if_needed(trigger);
    post(WM_PRESSED, 0, 0);
}

fn mask_if_needed(trigger: &Trigger) {
    if trigger.modifiers.alt || trigger.modifiers.win {
        post(WM_MASK, 0, 0);
    }
}

fn is_current(trigger: &Trigger) -> bool {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .is_some_and(|shared| *shared.lock().unwrap() == *trigger)
    })
}

fn current_modifiers() -> Modifiers {
    let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 };
    Modifiers {
        ctrl: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
        win: down(VK_LWIN) || down(VK_RWIN),
    }
}

fn post(message: u32, wparam: usize, lparam: isize) {
    unsafe {
        let _ = PostThreadMessageW(GetCurrentThreadId(), message, WPARAM(wparam), LPARAM(lparam));
    }
}

fn send_mask_key() {
    let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(MASK_VK),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn button_bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Middle => 1,
        MouseButton::X1 => 2,
        MouseButton::X2 => 4,
    }
}

/// Packs a trigger into 32 bits for a thread message: bits 0-15 vk or button,
/// bit 16 set for a key, bits 17-20 Ctrl/Alt/Shift/Win.
fn pack(trigger: &Trigger) -> u32 {
    let (value, is_key) = match trigger.input {
        Input::Mouse { button } => (button_bit(button) as u32, 0),
        Input::Key { vk } => (vk as u32, 1),
    };
    let m = trigger.modifiers;
    value
        | is_key << 16
        | (m.ctrl as u32) << 17
        | (m.alt as u32) << 18
        | (m.shift as u32) << 19
        | (m.win as u32) << 20
}

fn unpack(bits: u32) -> Trigger {
    let value = (bits & 0xFFFF) as u16;
    let input = if bits & (1 << 16) != 0 {
        Input::Key { vk: value }
    } else {
        let button = match value {
            1 => MouseButton::Middle,
            2 => MouseButton::X1,
            _ => MouseButton::X2,
        };
        Input::Mouse { button }
    };
    Trigger {
        modifiers: Modifiers {
            ctrl: bits & (1 << 17) != 0,
            alt: bits & (1 << 18) != 0,
            shift: bits & (1 << 19) != 0,
            win: bits & (1 << 20) != 0,
        },
        input,
    }
}

/// Readable name of a virtual key, e.g. "K", "F5", "Page Down".
pub fn key_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => {
            // Keys that share scan codes with the numpad need the extended bit.
            let extended = matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5D | 0x6F | 0x90);
            let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
            let lparam = ((scan as i32) << 16) | if extended { 1 << 24 } else { 0 };
            let mut buf = [0u16; 64];
            let len = unsafe { GetKeyNameTextW(lparam, &mut buf) };
            if len > 0 {
                String::from_utf16_lossy(&buf[..len as usize])
            } else {
                format!("Key 0x{vk:02X}")
            }
        }
    }
}
