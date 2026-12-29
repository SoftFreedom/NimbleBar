//! The Windows key, for two settings (the one global hook):
//!
//! - `start_menu = nimblebar`: a press and release of a Windows key with
//!   no other key between opens NimbleBar's Start menu.
//! - `win_numbers = 1` (default): Win+1 to Win+9 open, switch to or
//!   minimise the bar's own app buttons 1 to 9, in NimbleBar's order, as a
//!   click would; Win+Shift+number starts a new window. Windows' own
//!   handler would use the hidden native taskbar's order instead. Win+T
//!   and Win+B give the bar's apps and tray the keyboard (`keys`), where
//!   Windows would give it to the hidden taskbar.
//!
//! A low-level keyboard hook on its own thread watches for these and lets
//! every other key through untouched. Whenever it has swallowed a key, or
//! the Windows key was pressed alone, an unassigned key (0xE8) is tapped
//! just before the Windows key's release goes on, so Windows sees a
//! combination and doesn't open its own Start.

use super::util::{post, WM_APP_START_TOGGLE, WM_APP_WIN_NUMBER};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static OTHER: AtomicBool = AtomicBool::new(false);
static SWALLOWED: AtomicBool = AtomicBool::new(false);
static OWN_START: AtomicBool = AtomicBool::new(false);
static NUMBERS: AtomicBool = AtomicBool::new(false);
const MASK_KEY: u16 = 0xE8;

static STARTED: AtomicBool = AtomicBool::new(false);

/// Turn either use on or off, live from the settings window. The hook is
/// installed the first time either is on; when both are off again it stays
/// but lets every key through untouched.
pub fn start(own_start: bool, numbers: bool) {
    OWN_START.store(own_start, Ordering::Relaxed);
    NUMBERS.store(numbers, Ordering::Relaxed);
    if (!own_start && !numbers) || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new().name("winkey".into()).stack_size(64 * 1024).spawn(|| unsafe {
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else { return };
        // The hook runs on this thread's message loop.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(hook);
    });
}

pub fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

unsafe fn tap_mask() {
    let tap = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(MASK_KEY),
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    };
    SendInput(&[tap(false), tap(true)], std::mem::size_of::<INPUT>() as i32);
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        let vk = VIRTUAL_KEY(k.vkCode as u16);
        let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let is_win = vk == VK_LWIN || vk == VK_RWIN;
        if !injected {
            if is_win && down {
                if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                    OTHER.store(false, Ordering::Relaxed);
                    SWALLOWED.store(false, Ordering::Relaxed);
                }
            } else if is_win {
                WIN_DOWN.store(false, Ordering::Relaxed);
                let alone = !OTHER.load(Ordering::Relaxed);
                if SWALLOWED.load(Ordering::Relaxed) || (alone && OWN_START.load(Ordering::Relaxed)) {
                    tap_mask();
                }
                if alone && OWN_START.load(Ordering::Relaxed) {
                    post(WM_APP_START_TOGGLE);
                }
            } else if WIN_DOWN.load(Ordering::Relaxed) && !held(VK_LWIN) && !held(VK_RWIN) {
                // Released where no hook sees it: on the lock screen, or in
                // front of a program run as administrator.
                WIN_DOWN.store(false, Ordering::Relaxed);
            } else if WIN_DOWN.load(Ordering::Relaxed) {
                if down {
                    OTHER.store(true, Ordering::Relaxed);
                }
                // Win+1..9 (top row or keypad), with Shift or nothing else.
                let n = match vk.0 {
                    0x31..=0x39 => Some(vk.0 - 0x30),
                    x if (VK_NUMPAD1.0..=VK_NUMPAD9.0).contains(&x) => Some(x - VK_NUMPAD1.0 + 1),
                    _ => None,
                };
                if let Some(n) = n.filter(|_| NUMBERS.load(Ordering::Relaxed) && !held(VK_CONTROL) && !held(VK_MENU)) {
                    if down {
                        let shift = held(VK_SHIFT) as usize;
                        SWALLOWED.store(true, Ordering::Relaxed);
                        super::util::post_wp(WM_APP_WIN_NUMBER, (n as usize - 1) | (shift << 8));
                    }
                    return LRESULT(1);
                }
                // Win+T and Win+B, for NimbleBar's own bar.
                let to = match vk.0 {
                    0x54 => Some(super::keys::To::Apps { back: held(VK_SHIFT) }),
                    0x42 if !held(VK_SHIFT) => Some(super::keys::To::Tray),
                    _ => None,
                };
                if let Some(to) = to.filter(|_| NUMBERS.load(Ordering::Relaxed) && !held(VK_CONTROL) && !held(VK_MENU))
                {
                    if down {
                        SWALLOWED.store(true, Ordering::Relaxed);
                        super::util::post_wp(super::util::WM_APP_KEYS, to.number());
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
