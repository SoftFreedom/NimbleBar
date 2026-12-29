//! The bar and its panels from the keyboard, without a window; and what a
//! screen reader is told, asked by Windows' own UI Automation client of
//! windows on a desktop of their own.

use super::app::{App, Kind};
use super::bar_tests::{app, dress, square, window, working};
use super::flyout::Panel;
use super::keys::{Out, To};
use crate::edge::Edge;
use crate::parts::{Part, Value};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn ready(edge: Edge) -> App {
    let mut a = app(5, 1920, edge);
    dress(&mut a, square);
    working(&mut a);
    a.flyout.hwnd = window();
    a
}

fn press(a: &mut App, keys: &[VIRTUAL_KEY]) -> Out {
    keys.iter().map(|k| a.key(*k, false)).last().unwrap()
}

/// The keys that go on along a bar at `edge`, back, and into the screen.
fn along(edge: Edge) -> (VIRTUAL_KEY, VIRTUAL_KEY, VIRTUAL_KEY) {
    match edge {
        Edge::Bottom => (VK_RIGHT, VK_LEFT, VK_UP),
        Edge::Top => (VK_RIGHT, VK_LEFT, VK_DOWN),
        Edge::Left => (VK_DOWN, VK_UP, VK_RIGHT),
        Edge::Right => (VK_DOWN, VK_UP, VK_LEFT),
    }
}

/// Every part has a name and an id of its own, and lies in its window.
fn sound(parts: &[Part], w: i32, h: i32) {
    let mut ids: Vec<u32> = parts.iter().map(|p| p.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), parts.len(), "{parts:?}");
    for p in parts {
        assert!(!p.name.trim().is_empty(), "{p:?}");
        let r = p.rect;
        assert!(
            r.left >= 0 && r.top >= 0 && r.right <= w && r.bottom <= h && r.width() > 0 && r.height() > 0,
            "{p:?} in {w}x{h}"
        );
    }
}

#[test]
fn the_keys_go_along_the_bar_at_every_edge() {
    for edge in Edge::ALL {
        let mut a = ready(edge);
        let (on, back, _) = along(edge);
        let b = a.bar_rect();
        let parts: Vec<Part> = a.bar_parts().into_iter().map(|(_, p)| p).collect();
        sound(&parts, b.right - b.left, b.bottom - b.top);
        assert!(a.keys_start(To::Start, 0));
        let mut seen = vec![a.keys_name()];
        loop {
            assert_eq!(a.key(on, false), Out::Done);
            if a.keys_name() == seen[0] {
                break;
            }
            seen.push(a.keys_name());
        }
        // All that can be used, once each, in their order on the screen.
        assert_eq!(seen, parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "{edge:?}");
        press(&mut a, &[back]);
        assert_eq!(a.keys_name(), *seen.last().unwrap());
        press(&mut a, &[VK_HOME]);
        assert_eq!(a.keys_name(), seen[0]);
        press(&mut a, &[VK_END]);
        assert_eq!(a.keys_name(), "Show desktop");
        assert_eq!(press(&mut a, &[VK_ESCAPE]), Out::Leave);
        assert!(a.policy.pinned, "the bar stays until the keyboard is given back");
        a.keys_end();
        assert_eq!(a.key(on, false), Out::No);
    }
}

#[test]
fn win_t_goes_from_app_to_app() {
    let mut a = ready(Edge::Bottom);
    let next = |a: &mut App, back| {
        assert!(a.keys_start(To::Apps { back }, 5));
        a.keys_name()
    };
    let words: Vec<String> = (0..5).map(|i| a.app_words(i)).collect();
    assert!(words[1].ends_with(", 1 window, 37% done") || words[1].contains("% done"), "{words:?}");
    assert!(words[0].ends_with("has a badge") && words[4].ends_with("busy"), "{words:?}");
    assert_eq!([next(&mut a, false), next(&mut a, false)], words[..2]);
    assert_eq!([next(&mut a, true), next(&mut a, true)], [words[0].clone(), words[4].clone()]);
    assert_eq!(next(&mut a, false), words[0]);
    assert!(a.keys_start(To::Tray, 5));
    assert!(matches!(a.keys_part().unwrap().1, super::keys::Place::Bar(Kind::Tray(_) | Kind::TrayChevron)));
    assert_eq!(a.keys_end(), 5);
}

/// The keys of the row, in their order on the bar.
fn row(a: &App) -> Vec<String> {
    let mut v: Vec<_> = a
        .items
        .iter()
        .filter_map(|it| match it.kind {
            Kind::Task(i) => Some((a.edge().span(it.rect.into()).0, a.tasks.slot_key(i).unwrap())),
            Kind::Sep(j) => Some((a.edge().span(it.rect.into()).0, a.seps[j].0.clone())),
            _ => None,
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, k)| k).collect()
}

fn go_to(a: &mut App, k: Kind) {
    let id = a.bar_parts().into_iter().find(|(x, _)| *x == k).unwrap_or_else(|| panic!("no {k:?}")).1.id;
    assert!(a.keys_start(To::Part(id), 0));
}

/// Alt+Shift and an arrow take an app past its neighbours and a divider, to
/// the ends and no further, and the keys and what's said go with it.
#[test]
fn an_app_moves_along_the_bar_with_the_keys() {
    for edge in Edge::ALL {
        let mut a = ready(edge);
        let (on, back, into) = along(edge);
        go_to(&mut a, Kind::Task(0));
        let (was, name) = (row(&a), a.keys_name());
        assert_eq!(was.len(), 6);
        for n in 1..6 {
            assert_eq!(a.key_move(on), Out::Done);
            let mut want = was.clone();
            let key = want.remove(0);
            want.insert(n, key);
            assert_eq!((row(&a), a.keys_name()), (want, name.clone()), "{edge:?} {n}");
            assert_eq!(a.keys_said(), Some(format!("Place {} of 6", n + 1)));
        }
        let end = row(&a);
        a.key_move(on);
        a.key_move(into);
        assert_eq!((row(&a), a.keys_said().as_deref()), (end, Some("Place 6 of 6")), "{edge:?}");
        (0..7).for_each(|_| assert_eq!(a.key_move(back), Out::Done));
        assert_eq!((row(&a), a.keys_name()), (was.clone(), name), "{edge:?}");
        // Then the arrows go on from it.
        press(&mut a, &[on]);
        assert_eq!(a.keys_name(), a.app_words(1));

        go_to(&mut a, Kind::Sep(0));
        assert_eq!(a.keys_name(), "Divider");
        assert_eq!(press(&mut a, &[VK_APPS]), Out::Menu(Kind::Sep(0)));
        a.key_move(back);
        assert_eq!((row(&a)[2].as_str(), a.keys_name().as_str()), ("divider:1", "Divider"));

        // Locked, as for the mouse.
        a.cfg.drag_rearrange = false;
        let was = row(&a);
        a.keys_said();
        a.key_move(back);
        assert_eq!((row(&a), a.keys_said()), (was, None));
    }
}

/// The same place as dropping it there gives.
#[test]
fn moving_is_as_dragging() {
    let (mut a, mut b) = (ready(Edge::Bottom), ready(Edge::Bottom));
    go_to(&mut a, Kind::Task(1));
    a.key_move(VK_RIGHT);
    let key = b.tasks.slot_key(1).unwrap();
    b.tasks.move_in_row(&key, crate::overflow::drop_index(&b.split, 1, 2));
    b.relayout();
    assert_eq!(row(&a), row(&b));
}

/// With apps behind the "more" button, nothing moved goes out of sight.
#[test]
fn what_moves_stays_on_a_full_bar() {
    let mut a = app(60, 1280, Edge::Bottom);
    a.flyout.hwnd = window();
    for k in [Kind::Sep(0), Kind::Task(0)] {
        go_to(&mut a, k);
        let (name, id) = (a.keys_name(), a.keys_part().unwrap().2.id);
        for _ in 0..70 {
            a.key_move(VK_RIGHT);
            let p = a.keys_part().unwrap().2;
            assert_eq!((&p.name, p.id), (&name, id));
        }
        let last = row(&a).len() - 1;
        assert!(row(&a).iter().position(|k| k.starts_with("divider")).unwrap() < last);
    }
    assert!(!a.split.hidden.is_empty());
}

#[test]
fn a_tray_icon_moves_with_the_keys() {
    use super::tray::{self, Area};
    let keys = |area| (0..tray::count(area)).map(|i| tray::key(area, i).unwrap()[..5].to_string()).collect::<Vec<_>>();
    for edge in Edge::ALL {
        let mut a = ready(edge);
        let (on, back, _) = along(edge);
        tray::pretend_seen(0..0);
        a.relayout();
        go_to(&mut a, Kind::Tray(0));
        let name = a.keys_name();
        a.key_move(on);
        assert_eq!(
            (keys(Area::Bar), a.keys_name()),
            (vec!["test1".into(), "test0".into(), "test2".into(), "test3".into()], name.clone())
        );
        (0..4).for_each(|_| assert_eq!(a.key_move(on), Out::Done));
        assert_eq!((keys(Area::Bar)[3].as_str(), a.keys_name()), ("test0", name.clone()));
        (0..4).for_each(|_| assert_eq!(a.key_move(back), Out::Done));
        assert_eq!((keys(Area::Bar)[0].as_str(), a.keys_name()), ("test0", name));

        // Past a group's icons at once, both ways.
        tray::pretend_seen(1..3);
        a.relayout();
        go_to(&mut a, Kind::Tray(0));
        a.key_move(on);
        assert_eq!(keys(Area::Bar), ["test1", "test2", "test0", "test3"]);
        a.key_move(back);
        assert_eq!(keys(Area::Bar), ["test0", "test1", "test2", "test3"]);
    }
    // And among those behind the arrow.
    let mut a = ready(Edge::Bottom);
    tray::pretend_seen(0..0);
    tray::pretend_behind();
    a.relayout();
    go_to(&mut a, Kind::TrayChevron);
    press(&mut a, &[VK_RETURN]);
    assert_eq!((a.flyout.panel(), a.keys.in_panel), (Some(Panel::Overflow), true));
    let name = a.keys_name();
    a.key_move(VK_RIGHT);
    assert_eq!(
        (keys(Area::Overflow)[1].as_str(), a.keys_name(), a.keys_said().as_deref()),
        ("test0", name, Some("Place 2 of 4"))
    );
    tray::pretend_seen(0..0);
}

/// Two more monitors, one on each side: a bar on each.
fn monitors(a: &mut App) {
    use windows::Win32::Foundation::RECT;
    a.sec_picture(7, RECT { left: -2560, top: 0, right: 0, bottom: 1440 }, 144);
    a.sec_picture(8, RECT { left: 4000, top: 0, right: 5280, bottom: 1024 }, 96);
}

/// F6 goes from bar to bar and stays on the same part; only the bar with
/// the keys is held up; and there the keys work as on the main bar.
#[test]
fn the_keys_go_to_the_other_monitors() {
    use super::secondary::SKind;
    for edge in Edge::ALL {
        let mut a = ready(edge);
        monitors(&mut a);
        let (on, back, _) = along(edge);
        let up = |a: &App| (a.policy.pinned, a.sec_up(7), a.sec_up(8));
        assert!(a.keys_start(To::Apps { back: false }, 5));
        press(&mut a, &[on]);
        let name = a.keys_name();
        let mut seen = Vec::new();
        for _ in 0..3 {
            press(&mut a, &[VK_F6]);
            a.keys_release();
            assert_eq!(a.keys_name(), name, "{edge:?}");
            seen.push((a.keys.other, up(&a)));
        }
        assert_eq!(
            seen,
            [(Some(7), (false, true, false)), (Some(8), (false, false, true)), (None, (true, false, false))],
            "{edge:?}"
        );
        assert_eq!(a.key(VK_F6, true), Out::Done);
        assert_eq!(a.keys.other, Some(8));

        // All its parts in their order, and round.
        let parts: Vec<Part> = a.sec_parts(8).into_iter().map(|(_, p)| p).collect();
        let (r, w, h) = a.sec_now(1);
        sound(&parts, w, h);
        press(&mut a, &[VK_HOME]);
        let mut names = vec![a.keys_name()];
        while {
            press(&mut a, &[on]);
            a.keys_name() != names[0]
        } {
            names.push(a.keys_name());
        }
        assert_eq!(names, parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "{edge:?}");
        press(&mut a, &[back]);
        assert_eq!(a.keys_name(), "Show desktop");
        assert_eq!(press(&mut a, &[VK_RETURN]), Out::LeaveThen(Kind::ShowDesktop));
        assert_eq!(press(&mut a, &[VK_APPS]), Out::Done);

        // An app's menu, beside it on that monitor.
        let app = a.sec_parts(8).into_iter().find(|(k, _)| *k == SKind::Task(2)).unwrap().1;
        assert!(a.keys_start(To::Other(8, app.id), 5));
        assert_eq!(a.keys_tip(), Some(super::tip::On::OtherApp(8, 2)));
        assert_eq!(press(&mut a, &[VK_APPS]), Out::Menu(Kind::Task(2)));
        let (x, y) = a.keys_menu_point().unwrap();
        assert!(x >= r.left && x <= r.right && y >= r.top && y <= r.bottom, "{edge:?}: {x},{y} and {r:?}");
        // Things are moved on the main bar.
        let was = row(&a);
        a.key_move(on);
        assert_eq!(row(&a), was);

        // Win+T is for the main bar, and starts at its first app.
        assert!(a.keys_start(To::Apps { back: false }, 5));
        assert_eq!((a.keys.other, a.keys_name()), (None, a.app_words(0)));
        press(&mut a, &[VK_F6]);
        assert_eq!(press(&mut a, &[VK_ESCAPE]), Out::Leave);
        assert_eq!(a.keys_end(), 5);
        a.set_pinned(false);
        a.keys_release();
        assert_eq!(up(&a), (false, false, false));
    }
}

/// The apps that don't fit on another monitor's bar, from its own button.
#[test]
fn the_more_panel_of_another_monitor() {
    let mut a = app(60, 3840, Edge::Bottom);
    a.flyout.hwnd = window();
    monitors(&mut a);
    let more = a.sec_parts(8).into_iter().find(|(k, _)| *k == super::secondary::SKind::More).unwrap().1;
    assert_eq!(more.expanded, Some(false));
    for open in [VK_RETURN, VK_UP] {
        assert!(a.keys_start(To::Other(8, more.id), 5));
        press(&mut a, &[open]);
        assert_eq!((a.flyout.panel(), a.flyout.host(), a.keys.in_panel), (Some(Panel::Apps), Some(8), true));
        let first = a.keys_name();
        press(&mut a, &[VK_DOWN]);
        assert_ne!(a.keys_name(), first);
        press(&mut a, &[VK_ESCAPE]);
        assert_eq!(
            (a.flyout.panel(), a.keys.in_panel, a.keys_name(), a.keys.other),
            (None, false, more.name.clone(), Some(8))
        );
        assert!(a.sec_up(8));
    }
    // F6 from the panel closes it.
    press(&mut a, &[VK_RETURN, VK_F6]);
    assert_eq!((a.flyout.panel(), a.keys.other), (None, None));
    // The keys end with a panel of that bar open: it closes too.
    assert!(a.keys_start(To::Other(8, more.id), 5));
    press(&mut a, &[VK_RETURN]);
    a.keys_end();
    assert_eq!(a.flyout.panel(), None);
}

/// With one bar, F6 does nothing; and Alt let go never opens a window menu.
#[test]
fn keys_that_do_nothing() {
    use windows::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_KEYMENU, WM_SYSCOMMAND};
    let mut a = ready(Edge::Bottom);
    assert!(a.keys_start(To::Start, 5));
    let name = a.keys_name();
    assert_eq!((press(&mut a, &[VK_F6]), a.keys_name()), (Out::Done, name));
    assert!(
        super::keys::no_menu(WM_SYSCOMMAND, SC_KEYMENU as usize)
            && !super::keys::no_menu(WM_SYSCOMMAND, SC_CLOSE as usize)
    );
}

/// The key that points into the screen opens a part's panel, the keys go on
/// in it, and Escape goes back to the button.
#[test]
fn panels_from_the_keyboard() {
    for edge in Edge::ALL {
        let mut a = ready(edge);
        let into = along(edge).2;
        for (kind, panel) in [
            (Kind::Clock, Panel::Calendar),
            (Kind::Wifi, Panel::Wifi),
            (Kind::Bluetooth, Panel::Bluetooth),
            (Kind::Volume, Panel::Volume),
        ] {
            let part = a.bar_parts().into_iter().find(|(k, _)| *k == kind).unwrap().1;
            assert!(a.keys_start(To::Part(part.id), 0));
            press(&mut a, &[into]);
            assert_eq!((a.flyout.panel(), a.keys.in_panel), (Some(panel), true), "{edge:?}");
            let r = a.panel_rect().unwrap();
            let parts: Vec<Part> = a.panel_parts().into_iter().map(|(_, p)| p).collect();
            sound(&parts, r.right - r.left, r.bottom - r.top);
            let shown = a.bar_parts().into_iter().find(|(k, _)| *k == kind).unwrap().1;
            assert_eq!(shown.expanded, Some(true));
            // Tab reaches every group and comes round.
            let first = a.keys_name();
            let mut n = 0;
            while {
                press(&mut a, &[VK_TAB]);
                a.keys_name() != first
            } {
                n += 1;
                assert!(n < 60);
            }
            press(&mut a, &[VK_ESCAPE]);
            assert_eq!((a.flyout.panel(), a.keys.in_panel, a.keys_name()), (None, false, part.name));
        }
    }
}

#[test]
fn a_volume_slider_moves_with_the_arrows() {
    let mut a = ready(Edge::Bottom);
    a.open_panel(Panel::Volume);
    assert!(a.keys_start_panel(0));
    let now = |a: &App| {
        if let Value::Range { now, .. } = a.keys_part().unwrap().2.value {
            now
        } else {
            panic!("{}", a.keys_name())
        }
    };
    assert_eq!(now(&a), 60.0);
    for (k, v) in
        [(VK_RIGHT, 62.0), (VK_LEFT, 60.0), (VK_PRIOR, 70.0), (VK_NEXT, 60.0), (VK_HOME, 0.0), (VK_END, 100.0)]
    {
        press(&mut a, &[k]);
        assert_eq!(now(&a), v, "{k:?}");
    }
}

/// Two apps with a sound stream, and a part of Windows with one.
fn sounding(a: &mut App) {
    let row = |key: &str, name: &str| super::audio::Row {
        key: key.into(),
        name: name.into(),
        volume: 0.5,
        ..Default::default()
    };
    a.mixer.rows.extend([
        row(r"c:\windows\systemapps\microsoftwindows.client.cbs_x\textinputhost.exe", "Textinputhost"),
        row(r"c:\programs\one.exe", "One"),
        row(r"c:\programs\two.exe", "Two"),
    ]);
}

/// The volume panel without a part of Windows, a hidden app, and with its
/// apps folded away.
#[test]
fn the_volume_panel_hides_and_folds_its_apps() {
    let mut a = ready(Edge::Bottom);
    sounding(&mut a);
    let names = |a: &App| a.vol_rows().into_iter().skip(1).map(|r| r.name).collect::<Vec<_>>();
    a.open_panel(Panel::Volume);
    assert_eq!(names(&a), ["One", "Two"]);
    let high = |a: &App| a.panel_rect().map(|r| r.bottom - r.top).unwrap();
    let all = high(&a);
    // Each row is found where it's drawn, and its menu is for its app.
    let of = |a: &App, name: &str| a.panel_parts().into_iter().find(|(_, p)| p.name == name).unwrap().1.rect;
    let menu = |a: &App, r: crate::edge::Rect| a.vol_menu_at(r.left + 5, (r.top + r.bottom) / 2);
    let two = ("two.exe".to_string(), "Two".to_string());
    assert_eq!(menu(&a, of(&a, "Mute Two")), Some((Some(two.clone()), Vec::new())));
    assert_eq!(menu(&a, of(&a, "Apps")), None);
    a.cfg.volume_hidden = vec!["two.exe".into()];
    a.paint_flyout();
    assert_eq!(names(&a), ["One"]);
    assert!(high(&a) < all);
    assert_eq!(menu(&a, of(&a, "Apps")), Some((None, vec![two])));
    a.cfg.volume_folded = true;
    a.paint_flyout();
    assert_eq!(names(&a), [""; 0]);
    // The row that brings them back is still there.
    let apps = a.panel_parts().into_iter().find(|(_, p)| p.name == "Apps").unwrap().1;
    assert_eq!(apps.expanded, Some(false));
}

#[test]
fn the_calendar_turns_with_page_down() {
    let mut a = ready(Edge::Bottom);
    a.open_panel(Panel::Calendar);
    assert!(a.keys_start_panel(0));
    assert!(a.keys_name().ends_with("today"), "{}", a.keys_name());
    let month = |a: &App| a.panel_parts()[0].1.name.clone();
    let was = month(&a);
    press(&mut a, &[VK_NEXT]);
    assert_ne!(month(&a), was);
    press(&mut a, &[VK_PRIOR]);
    assert_eq!(month(&a), was);
}

/// Up and Down in the list of apps that don't fit, and their menu.
#[test]
fn the_more_panel_from_the_keyboard() {
    let mut a = app(60, 1280, Edge::Bottom);
    a.flyout.hwnd = window();
    let more = a.bar_parts().into_iter().find(|(k, _)| *k == Kind::More).unwrap().1;
    assert!(a.keys_start(To::Part(more.id), 0));
    press(&mut a, &[VK_RETURN]);
    assert_eq!(a.flyout.panel(), Some(Panel::Apps));
    let first = a.keys_name();
    press(&mut a, &[VK_DOWN]);
    assert_ne!(a.keys_name(), first);
    press(&mut a, &[VK_UP]);
    assert_eq!(a.keys_name(), first);
    assert!(matches!(press(&mut a, &[VK_APPS]), Out::PanelMenu(..)));
}

/// The way to a new network's password box and past it, and that nothing of
/// what's typed is in the parts.
#[test]
fn a_password_is_never_told() {
    let mut a = ready(Edge::Bottom);
    ask(&mut a);
    assert!(a.keys_start_panel(0));
    while !a.keys_name().starts_with("B new") {
        press(&mut a, &[VK_DOWN]);
    }
    press(&mut a, &[VK_RETURN]);
    assert_eq!(
        (a.keys_name().as_str(), a.keys_type()),
        ("Password for B new", false),
        "Enter's own character isn't typed"
    );
    // Characters come by themselves.
    assert_eq!(press(&mut a, &[VK_S]), Out::No);
    assert!(a.keys_type());
    "secret99".encode_utf16().for_each(|c| a.wifi_key(c));
    let said = format!("{:?}", a.panel_parts());
    assert!(!said.contains("secret") && !said.contains("99"), "{said}");
    press(&mut a, &[VK_TAB]);
    assert_eq!((a.keys_name().as_str(), a.keys_type()), ("Join B new", false));
}

/// Enter held a little long presses once, and the first letter typed with
/// AltGr isn't lost.
#[test]
fn a_held_key_presses_once() {
    let mut a = ready(Edge::Bottom);
    ask(&mut a);
    assert!(a.keys_start_panel(0));
    while !a.keys_name().starts_with("B new") {
        press(&mut a, &[VK_DOWN]);
    }
    assert!(a.keys_down(VK_RETURN, false));
    press(&mut a, &[VK_RETURN]);
    assert_eq!(a.keys_name(), "Password for B new");
    for k in [VK_RETURN, VK_SPACE] {
        assert!(!a.keys_down(k, true) && !a.keys_type(), "{k:?}");
    }
    // With Ctrl or AltGr held, only this is told of the key.
    assert!(a.keys_down(VK_Q, false) && a.keys_type());
    // A space held in the password is several spaces.
    assert_eq!(press(&mut a, &[VK_SPACE]), Out::No);
    assert!(a.keys_down(VK_SPACE, true) && a.keys_type());
    // An arrow goes on for as long as it's held.
    press(&mut a, &[VK_TAB]);
    assert!(a.keys_down(VK_TAB, true));
}

/// Wi-Fi switched off takes the password box with it; and Win+T from a box
/// the mouse opened gives the keyboard back to the window before it.
#[test]
fn a_password_box_ends_well() {
    let mut a = ready(Edge::Bottom);
    ask(&mut a);
    a.picture_ask(Some("B new"), 3, "");
    a.wifi_front(77);
    assert_eq!((a.keys_behind(a.flyout.hwnd), a.keys_behind(5)), (77, 5));
    a.radios = Default::default();
    a.wifi_off_check();
    assert!(a.wifi_asked_from().is_some(), "not known isn't off");
    a.radios.wifi = Some(false);
    a.wifi_front(0);
    a.wifi_off_check();
    assert!(a.wifi_asked_from().is_none());
}

/// A name shown for the keys is their app's, wherever it has gone.
#[test]
fn a_name_stays_with_the_keys() {
    let mut a = ready(Edge::Bottom);
    assert!(a.keys_start(To::Apps { back: false }, 0));
    assert_eq!(a.keys_tip(), Some(super::tip::On::App(0)));
    let key = a.tasks.slot_key(0).unwrap();
    a.tasks.move_in_row(&key, 5);
    a.relayout();
    let now = a.tasks.index_of(&key).unwrap();
    assert!(now != 0);
    assert_eq!(a.keys_tip(), Some(super::tip::On::App(now)));
}

/// Win+T from Start: Start closes, and the bar stays for the keys.
#[test]
fn start_closing_leaves_the_bar_to_the_keys() {
    let mut a = ready(Edge::Bottom);
    a.start_open = true;
    a.set_pinned(true);
    assert!(a.keys_start(To::Apps { back: false }, 5));
    a.start_closed();
    assert!(a.policy.pinned);
    a.keys_end();
    a.start_open = true;
    a.start_closed();
    assert!(!a.policy.pinned);
}

fn ask(a: &mut App) {
    use crate::wifi::{build, Lock, Seen};
    let seen = |name: &str, lock| Seen {
        ssid: name.into(),
        signal: 50,
        secured: true,
        lock,
        raw: name.into(),
        profile: None,
        connected: false,
    };
    a.wifi_state = build(vec![seen("A home", Lock::Wpa2), seen("B new", Lock::Wpa3)], Vec::new());
    a.pretend_open(Some(Panel::Wifi));
    a.paint_flyout();
}

/// Pictures of the focus mark, as `bar_pictures`:
/// `cargo test --release -- --ignored keys_pictures`.
#[test]
#[ignore]
fn keys_pictures() {
    let dir = std::env::var_os("NIMBLEBAR_PICTURES").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let save = |name: &str, p: Option<(i32, i32, Vec<u32>)>| {
        let (w, h, px) = p.unwrap();
        std::fs::write(dir.join(name), crate::png::encode_bgra(w as u32, h as u32, &px)).unwrap();
    };
    super::surface::load_mdi_font();
    let part = |a: &App, k: Kind| To::Part(a.bar_parts().into_iter().find(|(x, _)| *x == k).unwrap().1.id);
    for edge in [Edge::Bottom, Edge::Left] {
        let mut a = ready(edge);
        for (name, k) in [("app", Kind::Task(1)), ("volume", Kind::VolBar), ("clock", Kind::Clock)] {
            let to = part(&a, k);
            a.keys_start(to, 0);
            save(&format!("keys-{}-{name}.png", edge.key()), a.bar_pixels());
        }
    }
    for edge in [Edge::Bottom, Edge::Left] {
        let mut a = ready(edge);
        monitors(&mut a);
        go_to(&mut a, Kind::Sep(0));
        save(&format!("keys-{}-divider.png", edge.key()), a.bar_pixels());
        go_to(&mut a, Kind::Task(1));
        a.key(VK_F6, false);
        save(&format!("keys-{}-other.png", edge.key()), Some(a.sec_pixels(7)));
    }
    let mut a = ready(Edge::Bottom);
    for (name, p, keys) in [("volume", Panel::Volume, 0), ("calendar", Panel::Calendar, 3), ("quick", Panel::Quick, 1)]
    {
        a.open_panel(p);
        a.keys_start_panel(0);
        a.keys_follow();
        for _ in 0..keys {
            a.key(VK_DOWN, false);
        }
        save(&format!("keys-panel-{name}.png"), a.flyout_pixels());
        a.close_panel();
        a.keys_end();
    }
    ask(&mut a);
    a.wifi_activate(2, 0);
    a.keys_start_panel(0);
    save("keys-panel-wifi.png", a.flyout_pixels());
    a.keys_end();
    // Windows' "Aquatic", as a contrast theme.
    let c = crate::theme::Rgb::hex;
    a.theme = Box::leak(Box::new(crate::theme::Theme::contrast(c(0x202020), c(0xFFFFFF), c(0x8EE3F0), c(0x263B50))));
    a.base_fill = a.theme.fill(None, None);
    a.update_look();
    let to = part(&a, Kind::Task(1));
    a.keys_start(to, 0);
    save("contrast-bar.png", a.bar_pixels());
    a.open_panel(Panel::Volume);
    a.keys_follow();
    save("contrast-volume.png", a.flyout_pixels());
    a.keys_end();
    sounding(&mut a);
    a.open_panel(Panel::Volume);
    save("volume-apps.png", a.flyout_pixels());
    a.cfg.volume_folded = true;
    a.paint_flyout();
    save("volume-folded.png", a.flyout_pixels());
}

mod uia {
    use super::super::util::*;
    use super::super::{uia, APP};
    use super::*;
    use std::sync::{mpsc, Arc, Mutex};
    use windows::core::{implement, w, Interface, Ref, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::*;
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop, HDESK};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[implement(IUIAutomationFocusChangedEventHandler)]
    struct Heard(Arc<Mutex<Vec<String>>>);

    impl IUIAutomationFocusChangedEventHandler_Impl for Heard_Impl {
        fn HandleFocusChangedEvent(&self, e: Ref<IUIAutomationElement>) -> windows::core::Result<()> {
            let name = e.as_ref().and_then(|e| unsafe { e.CurrentName() }.ok()).unwrap_or_default();
            self.0.lock().unwrap().push(name.to_string());
            Ok(())
        }
    }

    /// What a screen reader is given to say.
    #[implement(IUIAutomationNotificationEventHandler)]
    struct Said(Arc<Mutex<Vec<String>>>);

    impl IUIAutomationNotificationEventHandler_Impl for Said_Impl {
        fn HandleNotificationEvent(
            &self,
            _: Ref<IUIAutomationElement>,
            _: NotificationKind,
            _: NotificationProcessing,
            text: &windows::core::BSTR,
            _: &windows::core::BSTR,
        ) -> windows::core::Result<()> {
            self.0.lock().unwrap().push(text.to_string());
            Ok(())
        }
    }

    /// A key pressed on the bar's thread with these held, as Windows sends
    /// it. Only that thread's own keyboard state is changed.
    fn key_on(h: isize, msg: u32, vk: VIRTUAL_KEY, held: &'static [VIRTUAL_KEY]) {
        there(move || unsafe {
            let mut keys = [0u8; 256];
            held.iter().for_each(|k| keys[k.0 as usize] = 0x80);
            SetKeyboardState(&keys).unwrap();
            SendMessageW(hwnd(h), msg, Some(WPARAM(vk.0 as usize)), Some(LPARAM(0)));
            SetKeyboardState(&[0u8; 256]).unwrap();
        });
    }

    /// Run `f` on the bar's thread and wait for it.
    fn there<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
        let (tx, rx) = mpsc::channel();
        post_box::<Box<dyn FnOnce() + Send>>(WM_APP_RUN, Box::new(move || tx.send(f()).unwrap()));
        rx.recv_timeout(std::time::Duration::from_secs(20)).expect("the bar's thread answers")
    }

    fn wait(what: &str, f: impl Fn() -> bool) {
        for _ in 0..200 {
            if f() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("{what}");
    }

    /// What the keyboard and a screen reader's first question add, in private
    /// memory: `cargo test --release -- --ignored --nocapture what_it_costs`.
    #[test]
    #[ignore]
    fn what_it_costs() {
        #[repr(C)]
        #[derive(Default)]
        struct Counters {
            size: u32,
            faults: u32,
            /// The eighth is the private bytes.
            sizes: [usize; 8],
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, size: u32) -> i32;
        }
        let private = || {
            let size = std::mem::size_of::<Counters>() as u32;
            let mut c = Counters { size, ..Default::default() };
            assert_ne!(unsafe { K32GetProcessMemoryInfo(-1, &mut c, size) }, 0);
            c.sizes[7] / 1024
        };
        let _one = ONE_BAR.lock().unwrap_or_else(|e| e.into_inner());
        let mut a = ready(Edge::Bottom);
        a.bar = hwnd(window());
        let _ = a.bar_pixels();
        let bar = a.bar;
        let drawn = private();
        a.keys_start(To::Apps { back: false }, 0);
        for _ in 0..200 {
            a.key(VK_RIGHT, false);
        }
        a.keys_end();
        let keys = private();
        let count = a.bar_parts().len();
        APP.with(|x| *x.borrow_mut() = Some(a));
        assert!(!uia::asked());
        assert!(uia::object(uia::Win::Bar, bar, WPARAM(0), LPARAM(UiaRootObjectId as isize)).is_some());
        println!(
            "drawn {drawn} KB; after 200 keys {keys} KB; after a screen reader asks {} KB; {count} parts",
            private()
        );
        APP.with(|x| x.borrow_mut().take());
    }

    #[test]
    fn a_screen_reader_can_use_the_bar() {
        let _one = ONE_BAR.lock().unwrap_or_else(|e| e.into_inner());
        let name = wide(&format!("nimblebar-uia-{}", std::process::id()));
        let desk = unsafe { CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x1000_0000, None) }
            .unwrap()
            .0 as isize;
        let here = move || unsafe { SetThreadDesktop(HDESK(desk as *mut _)) }.unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let bar = std::thread::spawn(move || unsafe {
            here();
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let hinst: HINSTANCE = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap().into();
            let mut a = ready(Edge::Bottom);
            a.set_pinned(true);
            let make = |class: PCWSTR, f: WNDPROC, r: windows::Win32::Foundation::RECT| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: f,
                    hInstance: hinst,
                    lpszClassName: class,
                    ..Default::default()
                });
                CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    class,
                    PCWSTR::null(),
                    WS_POPUP | WS_VISIBLE,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    None,
                    None,
                    Some(hinst),
                    None,
                )
                .unwrap()
            };
            a.bar = make(w!("NimbleBar.UiaBar"), Some(super::super::bar_proc), a.bar_rect());
            BAR_HWND.store(hval(a.bar), std::sync::atomic::Ordering::Release);
            let r = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 300, bottom: 300 };
            a.flyout.hwnd = hval(make(w!("NimbleBar.UiaPanel"), Some(super::super::flyout_proc), r));
            monitors(&mut a);
            a.sec_window(7, make(w!("NimbleBar.UiaOther"), Some(super::super::sec_bar_proc), a.sec_now(0).0.into()));
            let handles = (hval(a.bar), a.flyout.hwnd, GetCurrentThreadId());
            APP.with(|x| *x.borrow_mut() = Some(a));
            assert!(!uia::asked(), "nothing is made until it's asked for");
            ready_tx.send(handles).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            APP.with(|x| x.borrow_mut().take());
            BAR_HWND.store(0, std::sync::atomic::Ordering::Release);
        });
        let (bar_h, panel_h, thread) = ready_rx.recv().unwrap();
        let client = std::thread::spawn(move || {
            here();
            unsafe { ask_everything(hwnd(bar_h), hwnd(panel_h)) };
        });
        let ok = client.join();
        unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
        bar.join().unwrap();
        ok.unwrap();
    }

    unsafe fn ask_everything(bar: HWND, panel: HWND) {
        CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
        let all = ui.CreateTrueCondition().unwrap();
        let children = |e: &IUIAutomationElement| {
            let v = e.FindAll(TreeScope_Children, &all).unwrap();
            (0..v.Length().unwrap()).map(|i| v.GetElement(i).unwrap()).collect::<Vec<_>>()
        };
        let parts = || {
            there(|| super::super::with_app(|a| a.bar_parts().into_iter().map(|(_, p)| p).collect::<Vec<_>>()).unwrap())
        };

        // The bar: every part, in order, with its place on the screen.
        let root = ui.ElementFromHandle(bar).unwrap();
        assert_eq!(
            (root.CurrentName().unwrap().to_string().as_str(), root.CurrentControlType().unwrap()),
            ("NimbleBar", UIA_ToolBarControlTypeId)
        );
        let (list, want) = (children(&root), parts());
        assert_eq!(
            list.iter().map(|e| e.CurrentName().unwrap().to_string()).collect::<Vec<_>>(),
            want.iter().map(|p| p.name.clone()).collect::<Vec<_>>()
        );
        let corner = there(|| super::super::with_app(|a| a.bar_rect()).unwrap());
        for (e, p) in list.iter().zip(&want) {
            let r = e.CurrentBoundingRectangle().unwrap();
            assert_eq!(
                (r.left, r.top, r.right, r.bottom),
                (
                    p.rect.left + corner.left,
                    p.rect.top + corner.top,
                    p.rect.right + corner.left,
                    p.rect.bottom + corner.top
                ),
                "{}",
                p.name
            );
            assert!(e.CurrentIsKeyboardFocusable().unwrap().as_bool());
            assert!(!e.CurrentIsOffscreen().unwrap().as_bool());
        }
        let named = |s: &str| {
            list.iter()
                .find(|e| e.CurrentName().unwrap().to_string().starts_with(s))
                .unwrap_or_else(|| panic!("no {s}"))
                .clone()
        };
        let app = named(&want.iter().find(|p| p.name.contains("% done")).unwrap().name);
        assert_eq!(app.CurrentControlType().unwrap(), UIA_ButtonControlTypeId);
        assert!(app
            .GetCurrentPattern(UIA_InvokePatternId)
            .is_ok_and(|p| p.cast::<IUIAutomationInvokePattern>().is_ok()));

        // A value is read and set.
        let volume: IUIAutomationRangeValuePattern = list
            .iter()
            .find(|e| {
                e.CurrentControlType().unwrap() == UIA_SliderControlTypeId && e.CurrentName().unwrap() == "Volume"
            })
            .unwrap()
            .GetCurrentPatternAs(UIA_RangeValuePatternId)
            .unwrap();
        assert_eq!((volume.CurrentValue().unwrap(), volume.CurrentMaximum().unwrap()), (60.0, 100.0));
        volume.SetValue(35.0).unwrap();
        wait("the volume is set", || volume.CurrentValue().unwrap() == 35.0);
        assert!(volume.SetValue(300.0).is_err());

        // Nothing waits for a bar that is busy: it's answered from what the
        // element last was, and what can't be is refused.
        let (busy, is_busy) = mpsc::channel();
        post_box::<Box<dyn FnOnce() + Send>>(
            WM_APP_RUN,
            Box::new(move || {
                APP.with(|a| {
                    let _held = a.borrow_mut();
                    busy.send(()).unwrap();
                    let until = std::time::Instant::now() + std::time::Duration::from_millis(1500);
                    let mut m = MSG::default();
                    while std::time::Instant::now() < until {
                        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&m);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                });
            }),
        );
        is_busy.recv().unwrap();
        let t = std::time::Instant::now();
        assert!(app.CurrentName().unwrap().to_string().contains("% done"));
        let walker = ui.RawViewWalker().unwrap();
        assert!(walker.GetNextSiblingElement(&app).is_err());
        assert!(t.elapsed().as_millis() < 1000, "answered while it was busy");
        wait("the bar is free again", || there(|| super::super::with_app(|_| ()).is_some()));

        // The focus, as the keys move it.
        let heard = Arc::new(Mutex::new(Vec::new()));
        let handler: IUIAutomationFocusChangedEventHandler = Heard(heard.clone()).into();
        ui.AddFocusChangedEventHandler(None, &handler).unwrap();
        let first = there(|| {
            let name = super::super::with_app(|a| {
                assert!(a.keys_start(To::Start, 0));
                a.keys_name()
            });
            uia::tell();
            name.unwrap()
        });
        wait("the first part is told", || heard.lock().unwrap().contains(&first));
        assert!(named(&first).CurrentHasKeyboardFocus().unwrap().as_bool());
        let second = there(|| {
            super::super::with_app(|a| a.key(VK_RIGHT, false));
            uia::tell();
            super::super::with_app(|a| a.keys_name()).unwrap()
        });
        wait("the next part is told", || heard.lock().unwrap().contains(&second));

        // Moved with the keys Windows sends: what's said is where it is now.
        let said = Arc::new(Mutex::new(Vec::new()));
        let hears: IUIAutomationNotificationEventHandler = Said(said.clone()).into();
        let ui5: IUIAutomation5 = ui.cast().unwrap();
        ui5.AddNotificationEventHandler(&root, TreeScope_Subtree, None, &hears).unwrap();
        let app0 = there(|| {
            super::super::with_app(|a| {
                go_to(a, Kind::Task(0));
                a.keys_name()
            })
            .unwrap()
        });
        key_on(hval(bar), WM_SYSKEYDOWN, VK_RIGHT, &[VK_MENU, VK_SHIFT]);
        assert_eq!(
            there(|| super::super::with_app(|a| (a.keys_name(), a.tasks.slot_key(1).unwrap())).unwrap()).0,
            app0
        );
        wait("the new place is said", || said.lock().unwrap().iter().any(|s| s == "Place 2 of 6"));
        ui5.RemoveNotificationEventHandler(&root, &hears).unwrap();

        // On to the other monitor's bar, and what is there.
        key_on(hval(bar), WM_KEYDOWN, VK_F6, &[]);
        let (other, want) = there(|| {
            super::super::with_app(|a| {
                (hval(a.sec_bar(7).unwrap()), a.sec_parts(7).into_iter().map(|(_, p)| p.name).collect::<Vec<_>>())
            })
            .unwrap()
        });
        let there_root = ui.ElementFromHandle(hwnd(other)).unwrap();
        let list = children(&there_root);
        assert_eq!(list.iter().map(|e| e.CurrentName().unwrap().to_string()).collect::<Vec<_>>(), want);
        let focused = || {
            list.iter()
                .filter(|e| e.CurrentHasKeyboardFocus().unwrap().as_bool())
                .map(|e| e.CurrentName().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(focused(), std::slice::from_ref(&app0));
        assert!(list.iter().all(|e| e.CurrentIsKeyboardFocusable().unwrap().as_bool()));
        key_on(other, WM_KEYDOWN, VK_END, &[]);
        wait("the last part there is told", || heard.lock().unwrap().last().is_some_and(|n| n == "Show desktop"));
        assert_eq!(focused(), ["Show desktop"]);
        ui.RemoveFocusChangedEventHandler(&handler).unwrap();

        // A panel with a password being typed.
        there(|| {
            super::super::with_app(|a| {
                a.keys_end();
                ask(a);
                a.wifi_activate(2, 0);
                "secret99".encode_utf16().for_each(|c| a.wifi_key(c));
            });
        });
        let root = ui.ElementFromHandle(panel).unwrap();
        assert_eq!(root.CurrentName().unwrap(), "Network");
        let list = children(&root);
        let field = list.iter().find(|e| e.CurrentIsPassword().unwrap().as_bool()).expect("a password box");
        assert_eq!(
            (field.CurrentName().unwrap().to_string().as_str(), field.CurrentControlType().unwrap()),
            ("Password for B new", UIA_EditControlTypeId)
        );
        assert!(field.GetCurrentPattern(UIA_ValuePatternId).is_err());
        for e in &list {
            for id in [
                UIA_NamePropertyId,
                UIA_HelpTextPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ItemStatusPropertyId,
                UIA_LegacyIAccessibleValuePropertyId,
                UIA_LegacyIAccessibleNamePropertyId,
            ] {
                let v = e.GetCurrentPropertyValue(id).unwrap().to_string();
                assert!(!v.contains("secret") && !v.contains("99"), "{v}");
            }
        }
        let network = list.iter().find(|e| e.CurrentName().unwrap().to_string().starts_with("B new")).unwrap();
        let open: IUIAutomationExpandCollapsePattern =
            network.GetCurrentPatternAs(UIA_ExpandCollapsePatternId).unwrap();
        assert_eq!(open.CurrentExpandCollapseState().unwrap(), ExpandCollapseState_Expanded);
        // Closed, its parts are gone.
        there(|| super::super::with_app(|a| a.close_panel()));
        assert!(field.CurrentName().is_err());

        // A switch.
        there(|| super::super::with_app(|a| a.pretend_open(Some(Panel::Quick))));
        let list = children(&root);
        let wifi = list.iter().find(|e| e.CurrentName().unwrap() == "Wi-Fi").unwrap();
        let toggle: IUIAutomationTogglePattern = wifi.GetCurrentPatternAs(UIA_TogglePatternId).unwrap();
        assert_eq!(toggle.CurrentToggleState().unwrap(), ToggleState_On);

        // A menu's rows, which are only ever drawn. It opens within the
        // closure, which returns when it's closed.
        let (owner, long) = (hval(bar), "A letter to the council about the footpath behind the school.docx");
        post_box::<Box<dyn FnOnce() + Send>>(
            WM_APP_RUN,
            Box::new(move || {
                use super::super::menu::{popup, Entry};
                let rows = [
                    Entry::Heading("Recent".into()),
                    Entry::Item(1, long.into()),
                    Entry::Separator,
                    Entry::Item(2, "Close window".into()),
                ];
                let c = crate::theme::Rgb(9, 9, 9);
                popup(hwnd(owner), &rows, c, c, 96, Edge::Bottom, Some((300, 300)));
            }),
        );
        let menu = || FindWindowW(w!("#32768"), None).ok().filter(|h| IsWindowVisible(*h).as_bool());
        wait("the menu opens", || menu().is_some());
        let names = || {
            let v = ui.ElementFromHandle(menu().unwrap()).unwrap().FindAll(TreeScope_Descendants, &all).unwrap();
            (0..v.Length().unwrap())
                .map(|i| v.GetElement(i).unwrap().CurrentName().unwrap().to_string())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
        };
        let got = names();
        // Opened for the keyboard, it starts at the first row that does
        // something, past the heading.
        const MN_GETHMENU: u32 = 0x01E1;
        let rows = HMENU(SendMessageW(menu().unwrap(), MN_GETHMENU, None, None).0 as *mut _);
        // Looked at now and judged below: the menu has to be closed first,
        // or its thread never ends.
        let chosen = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            GetMenuState(rows, 1, MF_BYPOSITION) & MF_HILITE.0 != 0
        });
        PostMessageW(Some(bar), WM_CANCELMODE, WPARAM(0), LPARAM(0)).unwrap();
        assert_eq!(got, ["Recent", long, "Close window"]);
        wait("the menu closes", || menu().is_none());
        assert!(chosen, "the first row that does something is chosen");
    }
}
