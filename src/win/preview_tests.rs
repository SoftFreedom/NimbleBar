//! Window previews with an app's own buttons under them, and the menu of a
//! row in a jump list, on windows that are never shown.

use super::app::App;
use super::bar_tests::app;
use super::flyout::Panel;
use super::taskband::{Msg as Told, What};
use super::util::*;
use crate::edge::Edge;
use crate::thumb_buttons::Said;
use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    /// Where to right-click once the menu is up.
    static CLICK: Cell<Option<isize>> = const { Cell::new(None) };
    static PRESSED: RefCell<Vec<(usize, isize)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_COMMAND {
        PRESSED.with(|p| p.borrow_mut().push((w.0, l.0)));
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn window() -> isize {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap().into();
        let class = w!("NimbleBar.PreviewTest");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: hinst,
            lpszClassName: class,
            ..Default::default()
        });
        hval(
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                class,
                w!("A window"),
                WS_POPUP,
                0,
                0,
                800,
                500,
                None,
                None,
                Some(hinst),
                None,
            )
            .unwrap(),
        )
    }
}

/// What reached the windows since the last look.
fn pressed() -> Vec<(usize, isize)> {
    let mut m = MSG::default();
    while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe { DispatchMessageW(&m) };
    }
    PRESSED.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

fn tell(a: &mut App, window: isize, buttons: &[(u32, &str, u32)], new_set: bool) {
    let said = buttons
        .iter()
        .map(|(id, tip, flags)| Said::all(*id, super::bar_tests::square(*id as usize), tip, *flags))
        .collect();
    a.tasks.on_button(Told { window, what: What::Buttons(said, new_set) });
    a.tools_changed(window);
}

#[test]
fn an_apps_buttons_under_its_preview() {
    let mut a = app(3, 1400, Edge::Bottom);
    a.flyout.hwnd = window();
    let (one, two) = (window(), window());
    a.tasks.picture_windows("app1", vec![one, two], false);
    let plain = a.panel_picture(Panel::Preview(1)).unwrap();
    // None, so nothing of it: no room is kept either.
    a.pretend_open(Some(Panel::Preview(1)));
    assert!(a.panel_parts().iter().all(|(_, p)| p.name != "Next"));

    tell(&mut a, one, &[(40, "Previous", 1), (41, "Pause", 0), (42, "Next", 0), (43, "Hidden", 8)], true);
    let taller = a.panel_picture(Panel::Preview(1)).unwrap();
    assert_eq!((taller.1 .0, taller.1 .1), (plain.1 .0, plain.1 .1 + 36));
    // The windows' own pictures are where they were.
    let size = |v: &[windows::Win32::Foundation::RECT]| {
        v.iter().map(|r| (r.right - r.left, r.bottom - r.top)).collect::<Vec<_>>()
    };
    assert_eq!(size(&plain.2), size(&taller.2));

    a.pretend_open(Some(Panel::Preview(1)));
    let part = |a: &App, name: &str| a.panel_parts().into_iter().find(|(_, p)| p.name == name).map(|(_, p)| p);
    assert!(part(&a, "Previous").unwrap().off && part(&a, "Hidden").is_none());
    let press = |a: &mut App, name: &str| {
        let r = part(a, name).unwrap().rect;
        a.flyout_press((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    };
    press(&mut a, "Pause");
    press(&mut a, "Previous");
    press(&mut a, "Next");
    assert_eq!(pressed(), [(0x1800 << 16 | 41, 0), (0x1800 << 16 | 42, 0)]);
    assert_eq!(a.flyout.panel(), Some(Panel::Preview(1)), "it stays open");

    // A change while it's open.
    tell(&mut a, one, &[(41, "Play", 0)], false);
    assert!(part(&a, "Play").is_some() && part(&a, "Pause").is_none());
    let (text, at, _) = a.tool_tip(0, 1).unwrap();
    assert!(text == "Play" && at.width() > 0);
    // All of them hidden: the room goes too.
    tell(&mut a, one, &[(9, "x", 8)], true);
    assert_eq!(a.panel_picture(Panel::Preview(1)).unwrap().1 .1, plain.1 .1);
    // One that puts the preview away.
    a.pretend_open(Some(Panel::Preview(1)));
    tell(&mut a, two, &[(5, "Open", 2)], true);
    press(&mut a, "Open");
    assert_eq!((pressed(), a.flyout.panel()), (vec![(0x1800 << 16 | 5, 0)], None));
}

/// A menu on a desktop of its own, worked with posted keys and clicks.
#[test]
fn a_row_with_a_menu_of_its_own() {
    use super::menu::{asked_more, popup, right_click, Entry};
    use crate::theme::Rgb;
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop};
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_APPS, VK_DOWN, VK_ESCAPE, VK_RETURN};
    std::thread::spawn(|| unsafe {
        let name = wide(&format!("nimblebar-menu-{}", std::process::id()));
        let desk = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x1000_0000, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        unsafe extern "system" fn owner(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            match m {
                WM_MEASUREITEM if super::menu::measure(l) => return LRESULT(1),
                WM_DRAWITEM if super::menu::draw(l) => return LRESULT(1),
                WM_MENURBUTTONUP => {
                    right_click(w);
                    return LRESULT(0);
                }
                WM_ENTERIDLE => {
                    if let Some(at) = CLICK.take() {
                        for m in [WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP] {
                            let _ = PostMessageW(Some(h), m, WPARAM(0), LPARAM(at));
                        }
                    }
                }
                // Nothing chosen: the test goes on.
                WM_TIMER => {
                    let _ = EndMenu();
                }
                _ => {}
            }
            DefWindowProcW(h, m, w, l)
        }
        let class = w!("NimbleBar.MenuTest");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(owner), lpszClassName: class, ..Default::default() });
        let h = CreateWindowExW(Default::default(), class, None, WS_POPUP, 0, 0, 9, 9, None, None, None, None).unwrap();
        SetTimer(Some(h), 1, 3000, None);
        let e = || {
            [
                Entry::Heading("Recent".into()),
                Entry::More(100, "a.txt".into()),
                Entry::More(101, "b.txt".into()),
                Entry::Item(4, "Close".into()),
            ]
        };
        let go = |keys: &[u16]| {
            for k in keys {
                PostMessageW(Some(h), WM_KEYDOWN, WPARAM(*k as usize), LPARAM(0)).unwrap();
            }
            let picked = popup(h, &e(), Rgb(255, 255, 255), Rgb(0, 0, 0), 96, Edge::Top, None);
            (picked, asked_more())
        };
        let down = VK_DOWN.0;
        assert_eq!(go(&[down, down, VK_APPS.0]), (0, Some(100)));
        assert_eq!(go(&[down, down, down, VK_APPS.0]), (0, Some(101)));
        assert_eq!(go(&[VK_ESCAPE.0]), (0, None));
        assert_eq!(go(&[down, down, VK_RETURN.0]), (100, None));
        // On a plain row it does what the row does, as a right-click always did.
        assert_eq!(go(&[down, down, down, down, VK_APPS.0]), (4, None));
        // The right button itself. A row is 34 high, and the heading the first.
        let click = |row: i32| {
            CLICK.set(Some((((55 + 34 * row + 17) << 16) | 90) as isize));
            let picked = popup(h, &e(), Rgb(255, 255, 255), Rgb(0, 0, 0), 96, Edge::Top, Some((50, 50)));
            (picked, asked_more())
        };
        assert_eq!(click(2), (0, Some(101)));
        assert_eq!(click(3), (4, None));
        assert_eq!(click(0), (0, None), "a heading does nothing");
        let _ = DestroyWindow(h);
    })
    .join()
    .unwrap();
}
