//! The touch keyboard button (an option, off by default).
//! It toggles Windows' touch keyboard through `ITipInvocation::Toggle`, the
//! call the native taskbar's own keyboard button makes. The interface lives
//! in TabTip's host; when it isn't running, TabTip.exe is started and the
//! call tried again, and the classic On-Screen Keyboard (osk.exe) is the
//! last resort. All on a worker: COM and process starts never block the bar.

use super::util::wide;
use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{GetDesktopWindow, SW_SHOWNORMAL};

/// `UIHostNoLaunch`, and its `ITipInvocation` interface.
const CLSID_UIHOST_NO_LAUNCH: GUID = GUID::from_u128(0x4ce576fa_83dc_4f88_951c_9d0782b4e376);
const IID_TIP_INVOCATION: GUID = GUID::from_u128(0x37c994e7_432b_4834_a2f7_dce1f13b834b);

unsafe fn toggle_tip() -> bool {
    let Ok(unk) = CoCreateInstance::<_, windows::core::IUnknown>(&CLSID_UIHOST_NO_LAUNCH, None, CLSCTX_LOCAL_SERVER)
    else {
        return false;
    };
    let mut tip: *mut core::ffi::c_void = std::ptr::null_mut();
    if unk.query(&IID_TIP_INVOCATION, &mut tip).is_err() || tip.is_null() {
        return false;
    }
    // IUnknown's three methods, then Toggle(HWND).
    type Toggle = unsafe extern "system" fn(*mut core::ffi::c_void, HWND) -> HRESULT;
    let vtbl = *(tip as *const *const usize);
    // SAFETY: `tip` answered to this interface's id, so its table is `IUnknown`'s
    // three methods and then `Toggle`. `Release` is slot 2 of every COM object
    // and gives back the one reference `query` took.
    let toggle: Toggle = std::mem::transmute(*vtbl.add(3));
    let ok = toggle(tip, GetDesktopWindow()).is_ok();
    let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
    release(tip);
    ok
}

fn open(file: &str) -> bool {
    let w = wide(file);
    let op = wide("open");
    let r = unsafe {
        ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(w.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    r.0 as isize > 32
}

pub fn toggle() {
    let _ = std::thread::Builder::new().name("keyboard".into()).stack_size(128 * 1024).spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if toggle_tip() {
            return;
        }
        let files = std::env::var("CommonProgramFiles").unwrap_or_else(|_| r"C:\Program Files\Common Files".into());
        if open(&format!(r"{files}\microsoft shared\ink\TabTip.exe")) {
            // TabTip takes a moment to register its interface; the first
            // start usually shows the keyboard by itself.
            std::thread::sleep(std::time::Duration::from_millis(400));
            if toggle_tip() {
                return;
            }
            return;
        }
        let _ = open("osk.exe");
    });
}
