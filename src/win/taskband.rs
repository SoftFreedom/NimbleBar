//! Badges and progress on app buttons, and an app's own buttons under its
//! preview, as apps set them with `ITaskbarList3`.
//!
//! Windows' side of that interface runs inside the app. When the app makes
//! the object, it looks for the first `Shell_TrayWnd`, reads the window in
//! its `TaskbandHWND` property and from then on sends that window plain
//! messages. NimbleBar's `Shell_TrayWnd` (`tray.rs`) is the first, so it
//! needs only the property and a window that understands the messages.
//! Without the property the object can't even be made.
//!
//! An app that made its object earlier goes on talking to Explorer. Windows
//! has a message for a new taskbar, `TaskbarButtonCreated`, on which apps
//! say it all again: `native::broadcast_taskbar_created` posts it.
//!
//! Everything that can be is passed on to Explorer, so its own taskbar is
//! right when it comes back. What can't: the badge's description, a
//! thumbnail's tooltip and its buttons. They come as shared memory that only
//! the process of this window can open. The sender frees it as soon as the
//! message has been handled.

use super::util::*;
use crate::progress::Said;
use crate::thumb_buttons::{self, Picture};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{SHLockShared, SHUnlockShared};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The messages, as Windows 10 and 11 send them; none is documented. The
/// window they are about is in wParam.
const SET_VALUE: u32 = WM_USER + 0x40;
const SET_STATE: u32 = WM_USER + 0x41;
/// An icon, readable only while the message is being handled.
const SET_BADGE: u32 = WM_USER + 0x4F;
/// The buttons under a window's preview, changes to them, and the pictures
/// they use. In shared memory.
const ADD_BUTTONS: u32 = WM_USER + 0x4C;
const UPDATE_BUTTONS: u32 = WM_USER + 0x4D;
const SET_PICTURES: u32 = WM_USER + 0x4E;
/// Far more than buttons and their pictures take.
const MOST_SHARED: usize = 4 << 20;
const ACTIVATE_TAB: u32 = WM_USER + 0x32;
const FULL_SCREEN: u32 = WM_USER + 0x3C;

const PROPERTY: PCWSTR = w!("TaskbandHWND");

static SHELLHOOK: AtomicU32 = AtomicU32::new(0);

/// What an app said about its window's button.
#[derive(Debug)]
pub enum What {
    Progress(Said),
    /// An icon that is now NimbleBar's own, or 0 to take the badge away.
    Badge(isize),
    /// Its buttons under the preview: all of them (true), or changes. The
    /// icons are now NimbleBar's own.
    Buttons(Vec<thumb_buttons::Said>, bool),
    /// The pictures those take theirs from, as they came.
    Pictures(Vec<u8>),
}

/// Posted to the bar as `WM_APP_BUTTON`.
#[derive(Debug)]
pub struct Msg {
    pub window: isize,
    pub what: What,
}

/// Give the window `tray` (a `Shell_TrayWnd`) what apps look for. It goes
/// when `tray` does.
pub fn attach(tray: HWND, hinst: HINSTANCE) -> windows::core::Result<HWND> {
    let class = w!("MSTaskSwWClass");
    let wc = WNDCLASSW { lpfnWndProc: Some(band_proc), hInstance: hinst, lpszClassName: class, ..Default::default() };
    unsafe {
        RegisterClassW(&wc);
        SHELLHOOK.store(RegisterWindowMessageW(w!("SHELLHOOK")), Ordering::Relaxed);
        let band = CreateWindowExW(
            Default::default(),
            class,
            PCWSTR::null(),
            WS_CHILD,
            0,
            0,
            0,
            0,
            Some(tray),
            None,
            Some(hinst),
            None,
        )?;
        SetPropW(tray, PROPERTY, Some(HANDLE(band.0)))?;
        Ok(band)
    }
}

/// A window about to go takes its properties back first.
pub fn detach(tray: HWND) {
    let _ = unsafe { RemovePropW(tray, PROPERTY) };
}

/// The same message to Explorer's own, without waiting for it.
fn pass_on(msg: u32, wp: WPARAM, lp: LPARAM) {
    let Some(tray) = super::tray::explorer_tray() else { return };
    unsafe {
        let band = GetPropW(tray, PROPERTY);
        if !band.is_invalid() {
            let _ = SendNotifyMessageW(HWND(band.0), msg, wp, lp);
        }
    }
}

/// A copy of what the sender put in memory it shares with this process.
fn shared(lp: LPARAM) -> Option<Vec<u8>> {
    // The memory goes by a global atom. `SHLockShared` gives nothing for one
    // that means something else, and takes any other number for an address.
    if !(0xC000..=0xFFFF).contains(&lp.0) {
        return None;
    }
    let mut m = MEMORY_BASIC_INFORMATION::default();
    unsafe {
        let p = SHLockShared(HANDLE(lp.0 as *mut _), GetCurrentProcessId());
        if p.is_null() {
            return None;
        }
        // As long as the pages it is in: the message doesn't say.
        let known = VirtualQuery(Some(p), &mut m, std::mem::size_of_val(&m)) != 0 && m.State == MEM_COMMIT;
        let bytes = known.then(|| {
            // SAFETY: `VirtualQuery` says the pages from `BaseAddress` for `RegionSize`
            // are there, and `p` is inside them. It stays mapped until `SHUnlockShared`;
            // the bytes are copied first.
            let len = m.RegionSize - (p as usize - m.BaseAddress as usize);
            std::slice::from_raw_parts(p as *const u8, len.min(MOST_SHARED)).to_vec()
        });
        let _ = SHUnlockShared(p);
        bytes
    }
}

/// Buttons whose icons are copies: the app's own may be gone by the time
/// they're drawn.
fn buttons(lp: LPARAM) -> Option<Vec<thumb_buttons::Said>> {
    let mut v = thumb_buttons::parse(&shared(lp)?)?;
    for b in &mut v {
        if let Some(Picture::Own(i)) = b.picture {
            b.picture = Some(Picture::Own(unsafe { CopyIcon(HICON(i as *mut _)) }.map_or(0, |i| i.0 as isize)));
        }
    }
    Some(v)
}

unsafe extern "system" fn band_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tell = |what: What| post_box(WM_APP_BUTTON, Msg { window: wp.0 as isize, what });
    match msg {
        SET_VALUE => tell(What::Progress(Said::Value(lp.0 as u32))),
        SET_STATE => tell(What::Progress(Said::State(lp.0 as u32))),
        SET_BADGE => {
            let copy =
                if lp.0 == 0 { 0 } else { unsafe { CopyIcon(HICON(lp.0 as *mut _)) }.map_or(0, |i| i.0 as isize) };
            // Explorer gets the copy: the app's own may be gone by the time
            // it looks.
            pass_on(msg, wp, LPARAM(copy));
            tell(What::Badge(copy));
            return LRESULT(0);
        }
        ADD_BUTTONS | UPDATE_BUTTONS => {
            if let Some(b) = buttons(lp) {
                tell(What::Buttons(b, msg == ADD_BUTTONS));
            }
            return LRESULT(0);
        }
        SET_PICTURES => {
            if let Some(b) = shared(lp) {
                tell(What::Pictures(b));
            }
            return LRESULT(0);
        }
        ACTIVATE_TAB | FULL_SCREEN => {}
        m if m == SHELLHOOK.load(Ordering::Relaxed) && m != 0 => {}
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    pass_on(msg, wp, lp);
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use windows::core::PWSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop, HDESK};
    use windows::Win32::UI::Controls::{ImageList_Create, ImageList_Destroy, ImageList_ReplaceIcon, ILC_COLOR32};
    use windows::Win32::UI::Shell::*;

    /// Whatever isn't shared memory gives nothing. Most of these would end the
    /// program in `SHLockShared`.
    #[test]
    fn not_shared_memory() {
        for h in [0isize, 4, 0xBFFF, 0xC001, 0xFFFF, 0x12_3454, 0x0F87_2007, -1] {
            assert_eq!(shared(LPARAM(h)), None);
        }
    }

    /// Windows' real `ITaskbarList3` against this window, on a desktop of
    /// its own: neither the taskbar in use nor any other program is there.
    #[test]
    fn badges_progress_and_buttons_arrive() {
        let _one = crate::win::util::ONE_BAR.lock().unwrap_or_else(|e| e.into_inner());
        let hinst: isize = unsafe { GetModuleHandleW(None) }.unwrap().0 as isize;
        let name = wide(&format!("nimblebar-test-{}", std::process::id()));
        let desk = unsafe { CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x1000_0000, None) }
            .unwrap()
            .0 as isize;
        let here = move || unsafe { SetThreadDesktop(HDESK(desk as *mut _)) }.unwrap();
        let hinst = move || HINSTANCE(hinst as *mut _);
        let (ready, is_ready) = mpsc::channel();
        // The bar's side: a tray window with the band, and a "bar" that
        // collects what is posted to it.
        let bar = std::thread::spawn(move || unsafe {
            here();
            let make = |class: PCWSTR, f: WNDPROC| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: f,
                    hInstance: hinst(),
                    lpszClassName: class,
                    ..Default::default()
                });
                CreateWindowExW(
                    Default::default(),
                    class,
                    PCWSTR::null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinst()),
                    None,
                )
                .unwrap()
            };
            unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                unsafe { DefWindowProcW(h, m, w, l) }
            }
            let bar = make(w!("NimbleBar.TestBar"), Some(plain));
            BAR_HWND.store(hval(bar), Ordering::Release);
            let tray = make(w!("Shell_TrayWnd"), Some(plain));
            attach(tray, hinst()).unwrap();
            ready.send(GetCurrentThreadId()).unwrap();
            let (mut got, mut m) = (Vec::new(), MSG::default());
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_APP_BUTTON {
                    got.push(*take_box::<Msg>(m.lParam));
                }
                DispatchMessageW(&m);
            }
            BAR_HWND.store(0, Ordering::Release);
            detach(tray);
            let _ = DestroyWindow(tray);
            let _ = DestroyWindow(bar);
            got
        });
        let bar_thread = is_ready.recv().unwrap();
        // An app: this program again, since what it shares is meant for
        // another process.
        let me = std::env::current_exe().unwrap();
        let mut line = wide(&format!("\"{}\" --ignored --exact win::taskband::tests::the_app", me.display()));
        let mut on = name.clone();
        let start = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(on.as_mut_ptr()),
            ..Default::default()
        };
        let mut app = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(
                None,
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_NO_WINDOW,
                None,
                None,
                &start,
                &mut app,
            )
        }
        .unwrap();
        assert_eq!(unsafe { WaitForSingleObject(app.hProcess, 20_000) }, WAIT_OBJECT_0);
        let mut code = 1;
        unsafe { GetExitCodeProcess(app.hProcess, &mut code) }.unwrap();
        // Behind everything posted so far.
        unsafe { PostThreadMessageW(bar_thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
        let got = bar.join().unwrap();
        assert_eq!(code, 0, "the app's own side");
        assert!(got.iter().all(|m| m.window != 0 && m.window == got[0].window));
        // Badges are sent and progress is posted, so the two aren't in one order.
        let progress: Vec<Said> =
            got.iter().filter_map(|m| if let What::Progress(s) = m.what { Some(s) } else { None }).collect();
        assert_eq!(progress, [Said::Value(0x4000), Said::State(8), Said::State(0)]);
        let badges: Vec<isize> =
            got.iter().filter_map(|m| if let What::Badge(b) = m.what { Some(b) } else { None }).collect();
        assert_eq!((badges.len(), badges[0] != 0, badges[1]), (2, true, 0));
        // The copy is a real icon, though the app has gone.
        let mut info = ICONINFO::default();
        assert!(unsafe { GetIconInfo(HICON(badges[0] as *mut _), &mut info) }.is_ok());
        // The buttons, before and after the change to them.
        let mut tools = crate::win::thumb_bar::ThumbBar::default();
        let mut seen = Vec::new();
        for m in got {
            match m.what {
                What::Pictures(b) => tools.set_images(&b),
                What::Buttons(b, new_set) => {
                    tools.say(b, new_set);
                    seen.push(
                        tools
                            .shown()
                            .map(|(b, i)| {
                                (b.id, b.tip.clone(), b.works(), unsafe { GetIconInfo(i, &mut info) }.is_ok())
                            })
                            .collect::<Vec<_>>(),
                    );
                }
                _ => {}
            }
        }
        assert_eq!(
            seen,
            [
                vec![(7, "Play".into(), true, true), (8, String::new(), false, true)],
                vec![(7, "Play".to_string(), true, true)]
            ]
        );
    }

    /// The app of the test above, in a process of its own. Alone it does
    /// nothing: there is no taskbar on its desktop unless that test runs.
    #[test]
    #[ignore]
    fn the_app() {
        // On the desktop in use the front taskbar may be a real one.
        let test = unsafe { FindWindowW(w!("NimbleBar.TestBar"), None) };
        if test.is_err() {
            return;
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let h = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                PCWSTR::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                99,
                99,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let t: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).unwrap();
            t.HrInit().unwrap();
            t.SetProgressValue(h, 25, 100).unwrap();
            t.SetProgressState(h, TBPF_PAUSED).unwrap();
            t.SetOverlayIcon(h, LoadIconW(None, IDI_WARNING).unwrap(), w!("3 unread")).unwrap();
            t.SetOverlayIcon(h, HICON::default(), None).unwrap();
            t.SetProgressState(h, TBPF_NOPROGRESS).unwrap();
            let own = CopyIcon(LoadIconW(None, IDI_ERROR).unwrap()).unwrap();
            let pictures = ImageList_Create(20, 20, ILC_COLOR32, 1, 0);
            ImageList_ReplaceIcon(pictures, -1, own);
            t.ThumbBarSetImageList(h, pictures).unwrap();
            let all = THB_TOOLTIP | THB_FLAGS;
            let mut b = [
                THUMBBUTTON { dwMask: all | THB_BITMAP, iId: 7, ..Default::default() },
                THUMBBUTTON {
                    dwMask: all | THB_ICON,
                    iId: 8,
                    hIcon: own,
                    dwFlags: THBF_DISABLED,
                    ..Default::default()
                },
            ];
            b[0].szTip[..4].copy_from_slice(&wide("Play")[..4]);
            t.ThumbBarAddButtons(h, &b).unwrap();
            t.ThumbBarUpdateButtons(
                h,
                &[THUMBBUTTON { dwMask: THB_FLAGS, iId: 8, dwFlags: THBF_HIDDEN, ..Default::default() }],
            )
            .unwrap();
            // The bar has pictures of its own by now.
            let _ = ImageList_Destroy(Some(pictures));
            let _ = DestroyIcon(own);
            let _ = DestroyWindow(h);
        }
    }

    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{
        CreateProcessW, GetCurrentThreadId, GetExitCodeProcess, WaitForSingleObject, CREATE_NO_WINDOW,
        PROCESS_INFORMATION, STARTUPINFOW,
    };
}
