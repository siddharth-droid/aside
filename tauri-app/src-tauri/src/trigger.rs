use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS,
    KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
    VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
    WM_XBUTTONUP, XBUTTON1, XBUTTON2,
};

use crate::settings::{Input, Modifiers, MouseButton, Rejection, Trigger, is_modifier_vk};

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Pressed,
    /// The trigger was let go (push-to-talk ends).
    Released,
    /// Esc was pressed while Show me was active on screen.
    StopGuiding,
    Recorded(Trigger),
    Rejected(Rejection),
    Cancelled,
}

const WM_PRESSED: u32 = WM_APP + 1;
const WM_RECORDED: u32 = WM_APP + 2;
const WM_REJECTED: u32 = WM_APP + 3;
const WM_CANCELLED: u32 = WM_APP + 4;
const WM_MASK: u32 = WM_APP + 5;
const WM_RELEASED: u32 = WM_APP + 6;
const WM_STOP_GUIDING: u32 = WM_APP + 7;

const MASK_VK: u16 = 0xE8;
const LLMHF_INJECTED: u32 = 0x1;

static RECORDING: AtomicBool = AtomicBool::new(false);
static SWALLOW_ESC_UP: AtomicBool = AtomicBool::new(false);
static HELD_KEY: AtomicU32 = AtomicU32::new(0);
static HELD_BUTTONS: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static CURRENT: RefCell<Option<Arc<Mutex<Trigger>>>> = const { RefCell::new(None) };
}

pub struct Listener {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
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

pub fn start(
    trigger: Arc<Mutex<Trigger>>,
    on_event: impl Fn(Event) + Send + 'static,
) -> windows::core::Result<Listener> {
    let (tx, rx) = mpsc::channel();

    let thread = thread::spawn(move || unsafe {
        CURRENT.with(|current| *current.borrow_mut() = Some(trigger));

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
                WM_RELEASED => on_event(Event::Released),
                WM_STOP_GUIDING => on_event(Event::StopGuiding),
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
            if (info.flags & LLKHF_INJECTED).0 == 0
                && handle_key(wparam.0 as u32, info.vkCode as u16)
            {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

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
    let held = HELD_BUTTONS.fetch_and(!bit, Ordering::SeqCst) & bit != 0;
    if held {
        post(WM_RELEASED, 0, 0);
    }
    held
}

fn handle_key(message: u32, vk: u16) -> bool {
    if is_modifier_vk(vk) {
        return false;
    }
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if vk == VK_ESCAPE.0 && SWALLOW_ESC_UP.load(Ordering::SeqCst) {
                return true;
            }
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
                    SWALLOW_ESC_UP.store(true, Ordering::SeqCst);
                    post(WM_CANCELLED, 0, 0);
                    return true;
                } else {
                    record(trigger);
                }
            } else if vk == VK_ESCAPE.0 && !trigger.modifiers.any() && crate::points::is_active() {
                SWALLOW_ESC_UP.store(true, Ordering::SeqCst);
                post(WM_STOP_GUIDING, 0, 0);
                return true;
            } else if is_current(&trigger) {
                fire(&trigger);
            } else {
                return false;
            }
            HELD_KEY.store(vk as u32, Ordering::SeqCst);
            true
        }
        WM_KEYUP | WM_SYSKEYUP => {
            if vk == VK_ESCAPE.0 && SWALLOW_ESC_UP.swap(false, Ordering::SeqCst) {
                return true;
            }
            let held = HELD_KEY
                .compare_exchange(vk as u32, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok();
            if held {
                post(WM_RELEASED, 0, 0);
            }
            held
        }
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
        Err(rejection) => post(
            WM_REJECTED,
            (rejection == Rejection::ClickNotAllowed) as usize,
            0,
        ),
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
        let _ = PostThreadMessageW(
            GetCurrentThreadId(),
            message,
            WPARAM(wparam),
            LPARAM(lparam),
        );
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

pub fn key_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => {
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
