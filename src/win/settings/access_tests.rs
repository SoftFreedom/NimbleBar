//! The settings window from the keyboard and from a UI Automation client, on
//! a desktop of its own, where no one sees it and nothing typed or clicked
//! goes.

use super::access::*;
use super::*;
use crate::parts::{self, Id, Part as Access, Role};
use std::sync::mpsc;
use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop, HDESK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const PAGES: [&str; 10] =
    ["home", "appearance", "apps", "sound", "clock", "tray", "live", "ha", "behaviour", "advanced"];

/// Run `f` on a thread with the settings window open.
fn in_window(name: &str, f: impl FnOnce(HWND, isize) + Send + 'static) {
    in_window_as(name, "en", 96, f)
}

/// The same in the language `code`, at a scaling of `dpi`.
pub(super) fn in_window_as(name: &str, code: &'static str, dpi: u32, f: impl FnOnce(HWND, isize) + Send + 'static) {
    let name = wide(&format!("nimblebar-{name}-{}", std::process::id()));
    let desk = unsafe { CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x1000_0000, None) }
        .unwrap()
        .0 as isize;
    std::thread::spawn(move || {
        unsafe {
            SetThreadDesktop(HDESK(desk as *mut _)).unwrap();
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            );
        }
        crate::lang::speak(code, &[]);
        let hinst: HINSTANCE = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.unwrap().into();
        register(hinst);
        let th = crate::theme::by_id("dark");
        open(hinst, th, th.bar_fill(), dpi, true);
        let h = hwnd_if_open().expect("the window opens");
        unsafe {
            let _ = SetWindowPos(h, None, 0, 0, px(1000, dpi), px(700, dpi), SWP_NOZORDER);
        }
        with_win(|w| {
            w.form.first = First::No;
            w.form.e.smart_home = true;
            w.form.e.live_on = true;
            w.relayout();
        });
        f(h, desk);
        // Nothing of this is kept.
        with_win(|w| w.saved = true);
        close();
    })
    .join()
    .unwrap();
}

fn here() -> Access {
    with_win(|w| w.with_keys()).flatten().expect("a part has the keys")
}

#[test]
fn tab_reaches_every_page_whole() {
    in_window("tab", |_, _| {
        for page in PAGES {
            show_page(page, None, None);
            let all = all();
            let mut ids: Vec<Id> = all.iter().map(|(_, p)| p.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), all.len(), "{page}");
            for (_, p) in &all {
                assert!(!p.name.trim().is_empty(), "{page}: {p:?}");
            }
            // Once round, forwards.
            let h = with_win(|w| {
                w.focus = Focus::default();
                w.hwnd
            });
            unsafe {
                let _ = SetFocus(h);
            }
            let mut seen: Vec<Access> = Vec::new();
            loop {
                assert!(key(VK_TAB, false));
                let p = here();
                if seen.first().is_some_and(|f| f.id == p.id) {
                    break;
                }
                assert!(in_view(p.rect), "{page}: {p:?} is out of view");
                seen.push(p);
                assert!(seen.len() < 400, "{page}");
            }
            // Every part, or its group, has had the keys.
            for (acts, p) in all {
                let had = seen.iter().any(|s| s.id == p.id || p.group != 0 && s.group == p.group);
                assert_eq!(had, acts, "{page}: {p:?}");
            }
        }
    });
}

#[test]
fn keys_work_what_they_are_on() {
    in_window("keys", |_, _| {
        // Pages, with the arrows.
        let tab = |s: &str| all().into_iter().find(|(_, p)| p.role == Role::Tab && p.name == s).unwrap().1.id;
        go(tab(info(Page::Home).0));
        key(VK_DOWN, false);
        assert!(with_win(|w| w.page) == Some(Page::Appearance));
        assert_eq!(here().name, info(Page::Appearance).0);
        // A slider, and its ends.
        let slider = all().into_iter().find(|(_, p)| p.role == Role::Slider).unwrap().1;
        go(slider.id);
        let now = || {
            if let parts::Value::Range { now, min, max, .. } = here().value {
                (now, min, max)
            } else {
                panic!("{:?}", here())
            }
        };
        key(VK_HOME, false);
        let (at, min, max) = now();
        assert_eq!(at, min);
        key(VK_RIGHT, false);
        assert_eq!(now().0, min + 1.0);
        key(VK_END, false);
        assert_eq!(now().0, max);
        // A switch, with Space, and it keeps the keys.
        show_page("behaviour", None, None);
        let switch = all().into_iter().find(|(_, p)| matches!(p.value, parts::Value::On(_))).unwrap().1;
        go(switch.id);
        key(VK_SPACE, false);
        let after = here();
        assert_eq!((after.id, after.value == switch.value), (switch.id, false));
        // Choices side by side change as the arrows come to them.
        let edge = |k: usize| all().into_iter().find(|(_, p)| p.id == part_id(Hit::BarEdge(k)));
        assert!(PAGES.into_iter().any(|p| {
            show_page(p, None, None);
            edge(0).is_some()
        }));
        let was = with_win(|w| w.form.e.bar_edge).unwrap();
        let at = Edge::ALL.iter().position(|e| *e == was).unwrap();
        go(edge(at).unwrap().1.id);
        key(if at == 0 { VK_RIGHT } else { VK_LEFT }, false);
        assert_ne!(with_win(|w| w.form.e.bar_edge), Some(was));
        assert_eq!(here().chosen, Some(true));
        // The mouse hides the mark.
        assert_eq!(with_win(|w| w.focus.mark), Some(true));
        pressed_at(1, 1);
        assert_eq!(with_win(|w| w.focus.mark), Some(false));
    });
}

/// Pictures of the focus mark in the window, as `bar_pictures`.
#[test]
#[ignore]
fn settings_keys_pictures() {
    let dir = std::env::var_os("NIMBLEBAR_PICTURES").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    crate::win::surface::load_mdi_font();
    in_window("pictures", move |_, _| {
        for (page, tabs) in [("home", 1), ("home", 6), ("appearance", 5), ("behaviour", 5), ("advanced", 400)] {
            show_page(page, None, None);
            let h = with_win(|w| {
                w.focus = Focus::default();
                w.hwnd
            });
            unsafe {
                let _ = SetFocus(h);
            }
            for _ in 0..tabs.min(60) {
                key(VK_TAB, false);
            }
            let (w, h, px) = with_win(|w| {
                w.render();
                w.surface.as_ref().map(|s| (s.w, s.h, s.pixels()))
            })
            .flatten()
            .unwrap();
            std::fs::write(
                dir.join(format!("settings-{page}-{tabs}.png")),
                crate::png::encode_bgra(w as u32, h as u32, &px),
            )
            .unwrap();
        }
    });
}

/// Every page from top to bottom, drawn: `each` gets its name, a number and
/// the window.
fn draw_pages(mut each: impl FnMut(&str, usize, &mut Win)) {
    for page in PAGES {
        show_page(page, None, None);
        for n in 0.. {
            let more = with_win(|w| {
                w.render();
                each(page, n, w);
                let was = w.scroll;
                w.scroll += w.client().bottom * 2 / 3;
                w.relayout();
                w.scroll > was
            });
            if more != Some(true) {
                break;
            }
        }
    }
}

/// No label, button or choice is cut off in any language, at 100 % and
/// 150 %, in a window smaller than it opens.
#[test]
fn every_language_fits() {
    use crate::win::surface::CUT;
    let (tx, rx) = mpsc::channel();
    for code in crate::lang::choices().map(|c| c.0) {
        for dpi in [96, 144] {
            let tx = tx.clone();
            in_window_as(&format!("fits-{code}-{dpi}"), code, dpi, move |_, _| {
                draw_pages(|page, _, _| {
                    for t in CUT.with(|c| std::mem::take(&mut *c.borrow_mut())) {
                        let _ = tx.send(format!("{code} {dpi} {page}: {t}"));
                    }
                });
            });
        }
    }
    drop(tx);
    let mut cut: Vec<String> = rx.iter().collect();
    cut.sort();
    cut.dedup();
    assert!(cut.is_empty(), "{} cut off:\n{}", cut.len(), cut.join("\n"));
}

/// Pictures of every page in every language, as `bar_pictures`.
#[test]
#[ignore]
fn language_pictures() {
    let dir = std::env::var_os("NIMBLEBAR_PICTURES").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    crate::win::surface::load_mdi_font();
    for code in crate::lang::choices().map(|c| c.0) {
        for dpi in [96, 144] {
            let dir = dir.clone();
            in_window_as(&format!("pictures-{code}-{dpi}"), code, dpi, move |_, _| {
                draw_pages(|page, n, w| {
                    let s = w.surface.as_ref().unwrap();
                    std::fs::write(
                        dir.join(format!("{code}-{dpi}-{page}-{n}.png")),
                        crate::png::encode_bgra(s.w as u32, s.h as u32, &s.pixels()),
                    )
                    .unwrap();
                });
            });
        }
    }
}

#[test]
fn a_screen_reader_can_use_the_window() {
    in_window("settings", |h, desk| {
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Accessibility::*;
        show_page("ha", None, None);
        name_edits();
        let shown = |w: &mut Win| w.edits.iter().filter(|(_, e)| unsafe { IsWindowVisible(*e) }.as_bool()).count();
        let (win, texts) = (hval(h), with_win(shown).unwrap());
        assert!(texts > 1);
        let want: Vec<String> = parts().unwrap().into_iter().map(|p| p.name).collect();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(desk as *mut _)).unwrap();
            CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let v = ui
                .ElementFromHandle(hwnd(win))
                .unwrap()
                .FindAll(TreeScope_Children, &ui.CreateTrueCondition().unwrap())
                .unwrap();
            let say = |e: IUIAutomationElement| {
                (
                    e.CurrentName().unwrap().to_string(),
                    e.CurrentControlType().unwrap(),
                    e.CurrentNativeWindowHandle().unwrap().is_invalid(),
                )
            };
            let _ = tx.send((0..v.Length().unwrap()).map(|i| say(v.GetElement(i).unwrap())).collect::<Vec<_>>());
        });
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let got = loop {
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            if let Ok(v) = rx.try_recv() {
                break v;
            }
            assert!(std::time::Instant::now() < until, "the client got no answer");
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        let own: Vec<String> = got.iter().filter(|e| e.2).map(|e| e.0.clone()).collect();
        for name in &want {
            assert!(own.contains(name), "{name} isn't among {own:?}");
        }
        let boxes: Vec<_> = got.iter().filter(|e| !e.2 && e.1 == UIA_EditControlTypeId).collect();
        assert_eq!(boxes.len(), texts, "{got:?}");
        assert!(boxes.iter().all(|b| !b.0.is_empty()), "{boxes:?}");
        assert!(boxes.iter().any(|b| b.0 == "Find a setting"), "{boxes:?}");
    });
}

/// Presses the default button of the file dialog that this thread's window
/// owns, once it is up, after typing `name` if there is one.
fn answer_dialog(desk: isize, name: Option<String>) -> std::thread::JoinHandle<()> {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETMODIFY, EM_SETSEL};
    let ui = unsafe { GetCurrentThreadId() };
    std::thread::spawn(move || unsafe {
        unsafe extern "system" fn find(h: HWND, found: LPARAM) -> windows::core::BOOL {
            let mut class = [0u16; 32];
            let n = GetClassNameW(h, &mut class) as usize;
            if String::from_utf16_lossy(&class[..n]) == "#32770" && IsWindowVisible(h).as_bool() {
                *(found.0 as *mut isize) = h.0 as isize;
            }
            true.into()
        }
        SetThreadDesktop(HDESK(desk as *mut _)).unwrap();
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let mut dialog = 0isize;
            let _ = EnumThreadWindows(ui, Some(find), LPARAM(&mut dialog as *mut _ as isize));
            if dialog == 0 {
                continue;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
            let dialog = HWND(dialog as *mut _);
            if let Some(name) = &name {
                // The file name's box, by its id when saving and when opening:
                // the address and the search are boxes too.
                let mut edit = HWND::default();
                let class = wide("Edit");
                let mut boxes = vec![dialog];
                let mut all = Vec::new();
                while let Some(b) = boxes.pop() {
                    let mut c = GetWindow(b, GW_CHILD).unwrap_or_default();
                    while !c.is_invalid() {
                        let mut k = [0u16; 8];
                        let n = GetClassNameW(c, &mut k) as usize;
                        let its = matches!(GetDlgCtrlID(c), 1001 | 1148);
                        all.push((GetDlgCtrlID(c), crate::win::util::from_wide(&k)));
                        if its && k[..n] == class[..4] && IsWindowVisible(c).as_bool() {
                            edit = c;
                        }
                        boxes.push(c);
                        c = GetWindow(c, GW_HWNDNEXT).unwrap_or_default();
                    }
                }
                assert!(!edit.is_invalid(), "{all:?}");
                let text = wide(name);
                // On a slow PC the dialog puts its own name in after this
                // one: typed again until it has stayed for a second.
                let mut kept = 0;
                for _ in 0..100 {
                    let mut now = [0u16; 1024];
                    let (n, to) = (WPARAM(now.len()), LPARAM(now.as_mut_ptr() as isize));
                    SendMessageW(edit, WM_GETTEXT, Some(n), Some(to));
                    if crate::win::util::from_wide(&now) == *name {
                        kept += 1;
                    } else {
                        kept = 0;
                        // As typing does, over all that is there: some
                        // versions' dialogs don't notice a text that is set.
                        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                        SendMessageW(edit, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(text.as_ptr() as isize)));
                        SendMessageW(edit, EM_SETMODIFY, Some(WPARAM(1)), None);
                    }
                    if kept == 10 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            let _ = PostMessageW(Some(dialog), WM_COMMAND, WPARAM(1), LPARAM(0));
            return;
        }
        panic!("no dialog came up");
    })
}

#[test]
fn a_backup_is_saved_and_found_through_the_dialogs() {
    in_window("files", |h, desk| {
        let dir = std::env::temp_dir().join(format!("nimblebar-dialog-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The ending comes by itself.
        let answer = answer_dialog(desk, Some(dir.join("mine").to_string_lossy().into_owned()));
        let to = save_zip(h, "NimbleBar backup 2026-01-02.zip").expect("a file was chosen");
        answer.join().unwrap();
        std::fs::write(&to, "x").unwrap();
        assert!(dir.join("mine.zip").exists(), "saved as {to}");
        // The folder may come back under its long name.
        let whole = |p: PathBuf| std::fs::canonicalize(p).unwrap();
        assert_eq!(whole(PathBuf::from(&to)), whole(dir.join("mine.zip")));
        let answer = answer_dialog(desk, Some(to.clone()));
        assert_eq!(open_file(h, &[("NimbleBar backups", "*.zip")]), Some(to));
        answer.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    });
}
