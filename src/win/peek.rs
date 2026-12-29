//! Peek at the desktop while the pointer rests on the Show Desktop strip
//! (a setting, off by default). Windows does this with
//! DWM's live preview, the same call its own taskbar makes; it's exported
//! only by ordinal (dwmapi #113, `DwmpActivateLivePreview`), so it's looked
//! up at run time, and if it's missing nothing happens. Every window but
//! the bar fades to an outline until the peek ends.

use super::util::wide;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;

type LivePreview = unsafe extern "system" fn(i32, HWND, HWND, u32, usize) -> i32;

fn func() -> Option<LivePreview> {
    static F: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    let f = *F.get_or_init(|| unsafe {
        let name = wide("dwmapi.dll");
        let m = LoadLibraryW(PCWSTR(name.as_ptr())).ok()?;
        GetProcAddress(m, PCSTR(113usize as *const u8)).map(|f| f as usize)
    });
    // SAFETY: `f` is the address of dwmapi's export 113, which takes these
    // arguments, and the library is never unloaded.
    f.map(|f| unsafe { std::mem::transmute::<usize, LivePreview>(f) })
}

/// Start (`on`) or end the peek. `bar` stays drawn above it.
pub fn set(on: bool, bar: HWND) {
    let Some(f) = func() else { return };
    unsafe {
        // Peek type 3 is the desktop, as Windows' own Show Desktop strip.
        f(on as i32, GetShellWindow(), bar, 3, 0);
    }
}
