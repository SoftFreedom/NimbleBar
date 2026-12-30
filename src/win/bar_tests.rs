//! The bar laid out and drawn without a window: an `App` that is never
//! started, so it touches neither the screen nor Windows' taskbar.

use super::app::{App, Item, Kind};
use super::shot::BarShape;
use super::tasks::{IconMsg, Tasks};
use crate::config::Config;
use crate::edge::{Edge, Rect};
use crate::log::Logger;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::CreateIcon;

const EXES: [&str; 8] =
    ["notepad.exe", "explorer.exe", "regedit.exe", "write.exe", "hh.exe", "winhlp32.exe", "HelpPane.exe", "bfsvc.exe"];

/// A plain square icon. Not one from the shell: that needs COM on the
/// thread, and the tests' threads don't have it.
pub fn square(n: usize) -> isize {
    let colour = [40 + (n * 37 % 200) as u8, 120, 200, 255];
    let (mask, bits) = ([0u8; 32 * 4], colour.repeat(32 * 32));
    unsafe { CreateIcon(None, 32, 32, 1, 32, mask.as_ptr(), bits.as_ptr()) }.unwrap().0 as isize
}

pub fn app(n: usize, len: i32, edge: Edge) -> App {
    app_with(n, len, edge, square)
}

/// A bar with `n` pinned apps, a divider after the third, on a monitor
/// `len` pixels long at 96 DPI.
fn app_with(n: usize, len: i32, edge: Edge, icon: fn(usize) -> isize) -> App {
    let mut a = App::new(
        Config { bar_edge: edge, ..Config::default() },
        Logger::disabled(),
        Default::default(),
        Default::default(),
        Default::default(),
    );
    // Whatever happens, nothing is drawn on the screen.
    a.offscreen = true;
    let pins: Vec<String> = (0..n).map(|i| format!("C:\\Apps\\app{i}.exe")).collect();
    let mut order: Vec<String> = pins.iter().map(|p| format!("pin:{}", p.to_lowercase())).collect();
    if n > 3 {
        order.insert(3, "divider:1".into());
    }
    a.tasks = Tasks::new(
        crate::pin_sets::Set { pins: pins.clone(), order },
        std::env::temp_dir().join("nimblebar-no-such-set.txt"),
        Default::default(),
        Logger::disabled(),
    );
    a.tasks.lock_set();
    for (index, spec) in pins.into_iter().enumerate() {
        let hicon = icon(index);
        a.tasks.on_icon(IconMsg::Pin { index, target: Some(spec.clone()), spec, aumid: None, hicon });
    }
    a.dpi = 96;
    a.mon = if edge.vertical() {
        RECT { left: 100, top: 50, right: 2020, bottom: 50 + len }
    } else {
        RECT { left: 100, top: 50, right: 100 + len, bottom: 1130 }
    };
    a.apply_metrics();
    a.relayout();
    a
}

fn shown(a: &App) -> Vec<usize> {
    a.items.iter().filter_map(|i| if let Kind::Task(t) = i.kind { Some(t) } else { None }).collect()
}

fn rect_of(a: &App, k: Kind) -> Rect {
    a.item_rect(k).unwrap_or_else(|| panic!("no {k:?}")).into()
}

/// The layout from when the bar could only be at the bottom, of the parts
/// whose size doesn't hang on the clock's text.
#[test]
fn the_bottom_bar_is_as_it_always_was() {
    let a = app(5, 1920, Edge::Bottom);
    let br = a.bar_rect();
    assert_eq!((br.left, br.top, br.right, br.bottom), (100, 1130 - a.bar_h(), 2020, 1130));
    let h = a.bar_h();
    let item = a.bpx(super::app::ITEM_W);
    let w = a.bpx(a.cfg.sliders.get(crate::config::APP_WIDTH) as i32);
    let div = a.bpx(super::paint::DIVIDER_W);
    // Task View and the apps are centred together, with Start before them.
    let x = 1920 / 2 - (item + 5 * w + div) / 2;
    assert_eq!(rect_of(&a, Kind::Start), Rect::new(x - item, 0, x, h));
    assert_eq!(rect_of(&a, Kind::TaskView), Rect::new(x, 0, x + item, h));
    let apps = x + item;
    assert_eq!(rect_of(&a, Kind::Task(0)), Rect::new(apps, 0, apps + w, h));
    assert_eq!(rect_of(&a, Kind::Sep(0)), Rect::new(apps + 3 * w, 0, apps + 3 * w + div, h));
    assert_eq!(rect_of(&a, Kind::Task(4)), Rect::new(apps + 4 * w + div, 0, apps + 5 * w + div, h));
    assert_eq!(rect_of(&a, Kind::ShowDesktop), Rect::new(1920 - a.bpx(10), 0, 1920, h));
    assert_eq!(a.item_rect(Kind::More), None);
}

#[test]
fn the_top_bar_is_the_bottom_one_elsewhere() {
    for (n, len) in [(5, 1920), (60, 1280)] {
        let (b, t) = (app(n, len, Edge::Bottom), app(n, len, Edge::Top));
        let list = |a: &App| a.items.iter().map(|i: &Item| (i.kind, Rect::from(i.rect))).collect::<Vec<_>>();
        assert_eq!(list(&b), list(&t));
        assert_eq!((t.bar_rect().top, t.bar_rect().bottom), (50, 50 + t.bar_h()));
    }
}

/// Everything else a bar can have on it: tray icons, sliders, batteries.
pub fn dress(a: &mut App, icon: fn(usize) -> isize) {
    use crate::battery::{Kind as Device, Reading};
    use windows::Win32::UI::WindowsAndMessaging::HICON;
    super::tray::pretend(&(1..5).map(|n| HICON(icon(n) as *mut _)).collect::<Vec<_>>());
    a.radios = super::radios::Radios { wifi: Some(true), bluetooth: Some(true) };
    a.lang = Some(("ENG".into(), "US".into()));
    a.cfg.bar_volume = true;
    a.mixer.rows = vec![super::audio::Row { key: super::audio::MASTER.into(), volume: 0.6, ..Default::default() }];
    a.ha = Some(Default::default());
    a.main_light = Some("light.x".into());
    a.light_pending = [Some(0.7), Some(0.3)];
    a.cfg.battery_threshold = 50;
    a.batteries = vec![Reading {
        name: "Mouse".into(),
        level: 42,
        kind: Device::Mouse,
        charging: false,
        stale: false,
        always: false,
        below: None,
    }];
    a.relayout();
}

#[test]
fn a_side_bar_has_start_first_the_apps_centred_and_the_clock_last() {
    for edge in [Edge::Left, Edge::Right] {
        for scale in [60, 100, 150] {
            let mut a = app(5, 1400, edge);
            a.cfg.sliders.set(crate::config::MAIN_ICON_SIZE, scale);
            a.apply_metrics();
            dress(&mut a, square);
            assert!(rect_of(&a, Kind::Start).top < a.bpx(10));
            let mut spans: Vec<(i32, i32, Kind)> = a
                .items
                .iter()
                .filter(|i| i.kind != Kind::Slider(super::app::LightSlider::Temperature))
                .map(|i| (i.rect.top, i.rect.bottom, i.kind))
                .collect();
            spans.sort_by_key(|s| s.0);
            assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "{edge:?} at {scale}%: {spans:?}");
            let order: Vec<Kind> = spans.iter().map(|s| s.2).collect();
            assert_eq!(order[order.len() - 2..], [Kind::Clock, Kind::ShowDesktop]);
            // The clock is as high as its lines.
            let clock = rect_of(&a, Kind::Clock);
            assert!(a.clock_stack.as_ref().unwrap().height() <= clock.height());
        }
        // Room to spare: Task View and the apps are in the middle.
        let a = app(5, 1400, edge);
        let (from, to) = (rect_of(&a, Kind::TaskView).top, rect_of(&a, Kind::Task(4)).bottom);
        assert!(((from + to) / 2 - 700).abs() <= 1);
    }
}

/// Seventy apps on a full HD screen: smaller buttons and icons, and none of
/// them behind the "more" button.
#[test]
fn a_full_bar_makes_its_app_icons_smaller() {
    let set = app(5, 1920, Edge::Bottom);
    assert_eq!(set.row_icon, set.app_icon_px());
    for edge in [Edge::Bottom, Edge::Left] {
        let a = app(70, 1920, edge);
        assert_eq!(shown(&a).len(), 70, "{edge:?}");
        assert!(a.row_icon < a.app_icon_px() && a.row_icon >= a.bpx(super::app::LEAST_ICON), "{edge:?}");
        let r = rect_of(&a, Kind::Task(0));
        assert!(if edge.vertical() { r.height() } else { r.width() } >= a.row_icon + a.bpx(4));
    }
}

/// The tray's arrow is there for an icon behind it, for one being dragged
/// and while its panel is open; never for nothing.
#[test]
fn the_tray_arrow_comes_and_goes() {
    use super::tray::Area;
    let mut a = app(3, 1920, Edge::Bottom);
    dress(&mut a, square);
    super::tray::pretend_seen(0..0);
    a.relayout();
    assert_eq!(a.item_rect(Kind::TrayChevron), None);
    a.pretend_open(Some(super::flyout::Panel::Overflow));
    a.relayout();
    assert!(a.item_rect(Kind::TrayChevron).is_some());
    a.close_panel();
    assert_eq!(a.item_rect(Kind::TrayChevron), None);
    a.tray_drag = Some(super::app::TrayDrag {
        from: Area::Bar,
        index: 0,
        key: super::tray::key(Area::Bar, 0).unwrap(),
        start: (0, 0),
        active: true,
        drop: None,
    });
    a.relayout();
    assert!(a.item_rect(Kind::TrayChevron).is_some());
    a.tray_drag = None;
    super::tray::pretend_behind();
    a.relayout();
    assert!(a.item_rect(Kind::TrayChevron).is_some());
}

/// The light's and the volume's sliders on a side bar go up from the end
/// with the clock.
#[test]
fn side_sliders_go_up() {
    let mut a = app(3, 1400, Edge::Left);
    dress(&mut a, square);
    for (k, t) in [
        (Kind::VolBar, a.vol_bar_track(a.item_rect(Kind::VolBar).unwrap())),
        (
            Kind::Slider(super::app::LightSlider::Brightness),
            a.slider_track(a.item_rect(Kind::Slider(super::app::LightSlider::Brightness)).unwrap()),
        ),
    ] {
        let r = rect_of(&a, k);
        assert_eq!((t.value_at(0, r.top), t.value_at(0, r.bottom)), (1.0, 0.0), "{k:?}");
        assert!(t.knob(0.9) < t.knob(0.1));
    }
}

/// The running line is on the side of the screen's edge, whichever it is.
#[test]
fn app_lines_keep_to_the_screens_edge() {
    let rc = RECT { left: 0, top: 100, right: 48, bottom: 144 };
    let at = |e| Rect::from(super::paint::app_line(e, rc, 16, 3, 2));
    assert_eq!(at(Edge::Bottom), Rect::new(16, 139, 32, 142));
    assert_eq!(at(Edge::Left), Rect::new(2, 114, 5, 130));
    assert_eq!(at(Edge::Right), Rect::new(43, 114, 46, 130));
}

/// Many apps on a small screen: the list keeps to the monitor, beside the
/// bar, at every edge.
#[test]
fn the_more_panel_stays_on_the_monitor() {
    for edge in Edge::ALL {
        let mut a = app(60, 800, edge);
        a.mon = RECT { left: 100, top: 50, right: 1380, bottom: 850 };
        a.apply_metrics();
        a.relayout();
        let n = a.apps_behind().len();
        assert!(n > 10, "{edge:?}: {n}");
        let r = a.more_rect();
        let (bar, mon) = (Rect::from(a.bar_rect()), Rect::from(a.mon));
        assert_eq!(edge.clear_of(r, bar), r, "{edge:?}");
        assert!(
            r.left >= mon.left && r.top >= mon.top && r.right <= mon.right && r.bottom <= mon.bottom,
            "{edge:?}: {r:?}"
        );
    }
}

/// A window no one sees, for an app's.
pub fn window() -> isize {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE};
    unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            1,
            1,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
    .unwrap()
    .0 as isize
}

/// A name on hover: against the bar at every edge, on the monitor, whole.
#[test]
fn names_open_beside_the_bar() {
    use super::tip::On;
    use super::tray::Area;
    for edge in Edge::ALL {
        let mut a = app(5, 1400, edge);
        dress(&mut a, square);
        let (bar, mon) = (Rect::from(a.bar_rect()), Rect::from(a.mon));
        for on in [On::App(0), On::App(4), On::Tray(Area::Bar, 0), On::Tray(Area::Bar, 1)] {
            let (r, s) = a.tip_picture(on).unwrap_or_else(|| panic!("no name for {on:?}"));
            assert_eq!((s.w, s.h), (r.width(), r.height()));
            assert!(
                r.left >= mon.left && r.top >= mon.top && r.right <= mon.right && r.bottom <= mon.bottom,
                "{edge:?} {on:?}: {r:?}"
            );
            assert_eq!(edge.clear_of(r, bar), r, "{edge:?} {on:?}");
        }
        // The long one has wrapped onto more lines than it was given.
        assert!(
            a.tip_picture(On::Tray(Area::Bar, 1)).unwrap().0.height()
                > a.tip_picture(On::Tray(Area::Bar, 0)).unwrap().0.height() * 2
        );
        // An icon whose app gave it no text.
        assert!(a.tip_picture(On::Tray(Area::Bar, 2)).is_none());
    }
}

/// In the panel of tray icons the name stays clear of the panel, and on
/// another monitor's bar it is on that monitor, at its scale. There an app
/// with windows has one too, since that bar has no previews.
#[test]
fn names_in_the_tray_panel_and_on_other_monitors() {
    use super::flyout::Panel;
    use super::tip::On;
    use super::tray::Area;
    let inside = |r: Rect, m: Rect| r.left >= m.left && r.top >= m.top && r.right <= m.right && r.bottom <= m.bottom;
    for edge in Edge::ALL {
        let mut a = app(5, 1400, edge);
        dress(&mut a, square);
        super::tray::pretend_behind();
        a.relayout();
        let panel = Rect::from(a.panel_picture(Panel::Overflow).unwrap().0);
        a.pretend_open(Some(Panel::Overflow));
        for i in [0, 1, 3] {
            let r = a.tip_picture(On::Tray(Area::Overflow, i)).unwrap().0;
            assert!(inside(r, a.mon.into()) && edge.clear_of(r, panel) == r, "{edge:?} {i}: {r:?} and {panel:?}");
        }
        a.pretend_open(None);

        a.tasks.picture_windows("app1", vec![window()], false);
        let mon = RECT { left: -2560, top: 0, right: 0, bottom: 1440 };
        let (bar, _) = a.sec_picture(7, mon, 144);
        let (r, _) = a.tip_picture(On::OtherApp(7, 1)).unwrap();
        assert!(inside(r, mon.into()) && edge.clear_of(r, bar) == r, "{edge:?}: {r:?}");
        a.cfg.previews = false;
        assert!(r.height() > a.tip_picture(On::App(1)).unwrap().0.height());
        assert!(a.tip_picture(On::OtherApp(8, 1)).is_none());
    }
}

/// A size changed in settings reaches the other monitors' bars, and a press
/// there is for the app it began on.
#[test]
fn other_monitors_follow() {
    use crate::config::BAR_HEIGHT;
    use windows::Win32::Foundation::HWND;
    for edge in Edge::ALL {
        let mut a = app(5, 1400, edge);
        let mon = RECT { left: -2560, top: 0, right: 0, bottom: 1440 };
        let depth = |r: Rect| if edge.vertical() { r.width() } else { r.height() };
        let (before, _) = a.sec_picture(7, mon, 144);
        let mut sl = a.cfg.sliders;
        sl.set(BAR_HEIGHT, sl.get(BAR_HEIGHT) + 20);
        a.preview_sliders(sl);
        let (after, w, h) = a.sec_now(0);
        assert!(depth(after) > depth(before), "{edge:?}");
        assert_eq!((w, h), (after.width(), after.height()), "{edge:?}");

        let at = |a: &App, i| {
            let r = a.sec_app_anchor(7, i).unwrap().button;
            ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
        };
        let (x, y) = at(&a, 1);
        let bar = HWND::default();
        a.sec_button(bar, x, y, true, 1);
        assert_eq!(a.sec_button(bar, x, y, false, 1), Some(1), "{edge:?}");
        // The apps change places while the button is down.
        a.sec_button(bar, x, y, true, 1);
        let key = a.tasks.slot_key(1).unwrap();
        a.tasks.move_in_row(&key, 5);
        assert_ne!(a.tasks.index_of(&key), Some(1));
        assert_eq!(a.sec_button(bar, x, y, false, 1), None, "{edge:?}");
    }
}

/// An app with windows shows their preview, and a name only without one.
#[test]
fn a_name_or_a_preview() {
    use super::tip::On;
    let mut a = app(3, 1400, Edge::Bottom);
    a.tasks.picture_windows("app1", vec![1], false);
    assert!(a.tip_picture(On::App(0)).is_some());
    assert!(a.tip_picture(On::App(1)).is_none());
    a.cfg.previews = false;
    assert!(a.tip_picture(On::App(1)).is_some());
}

/// Badges and progress as apps set them.
#[test]
fn buttons_show_what_their_windows_said() {
    use super::taskband::{Msg, What};
    use crate::progress::{Said, State};
    let mut a = app(3, 1400, Edge::Bottom);
    let w = window();
    let tell = |a: &mut App, window, what| a.tasks.on_button(Msg { window, what });
    // For a window that isn't on the bar yet it is kept, not shown.
    assert!(!tell(&mut a, w, What::Progress(Said::Value(0x8000))));
    a.tasks.picture_windows("app1", vec![w], false);
    assert_eq!((a.tasks.extras(1).progress.state, a.tasks.extras(1).progress.done), (State::Normal, 50));
    assert!(a.tasks.extras(0).badge.is_invalid() && a.tasks.extras(0).progress.state == State::None);
    tell(&mut a, w, What::Badge(square(1)));
    assert!(!a.tasks.extras(1).badge.is_invalid());
    let with = a.bar_pixels().unwrap().2;
    a.cfg.app_badges = false;
    assert!(a.bar_pixels().unwrap().2 != with);
    tell(&mut a, w, What::Badge(0));
    tell(&mut a, w, What::Progress(Said::State(0)));
    assert!(a.tasks.extras(1).badge.is_invalid());
}

#[test]
fn a_side_bar_has_the_same_parts_one_under_the_other() {
    for edge in [Edge::Left, Edge::Right] {
        let a = app(5, 1080, edge);
        let br = a.bar_rect();
        assert_eq!((br.right - br.left, br.bottom - br.top), (a.bar_h(), 1080));
        for i in &a.items {
            assert!(i.rect.left >= 0 && i.rect.right <= a.bar_h() && i.rect.top >= 0 && i.rect.bottom <= 1080, "{i:?}");
        }
        assert!(rect_of(&a, Kind::Task(0)).bottom <= rect_of(&a, Kind::Task(1)).top);
        assert_eq!(rect_of(&a, Kind::ShowDesktop).bottom, 1080);
    }
}

/// Wi-Fi, Bluetooth and volume stand closer at a side than along the bottom;
/// what is as tall as it is wide keeps its length.
#[test]
fn system_buttons_are_shorter_at_a_side() {
    let of = |edge: Edge| {
        let mut a = app(5, 1920, edge);
        dress(&mut a, |_| 1);
        move |k: Kind| if edge.vertical() { rect_of(&a, k).height() } else { rect_of(&a, k).width() }
    };
    let (bottom, side) = (of(Edge::Bottom), of(Edge::Left));
    for k in [Kind::Wifi, Kind::Bluetooth, Kind::Volume] {
        assert_eq!((bottom(k), side(k)), (44, 34), "{k:?}");
    }
    for k in [Kind::Start, Kind::TaskView, Kind::Task(0), Kind::Tray(0), Kind::Battery(0)] {
        assert_eq!(bottom(k), side(k), "{k:?}");
    }
}

#[test]
fn apps_that_dont_fit_go_behind_the_more_button() {
    let mut a = app(60, 1280, Edge::Bottom);
    let (on, behind) = (shown(&a), a.apps_behind());
    assert!(!behind.is_empty());
    assert_eq!(on.iter().chain(&behind).copied().collect::<Vec<_>>(), (0..60).collect::<Vec<_>>());
    // After the last app, and nothing overlaps.
    assert_eq!(rect_of(&a, Kind::More).left, rect_of(&a, Kind::Task(*on.last().unwrap())).right);
    let mut spans: Vec<(i32, i32)> =
        a.items.iter().filter(|i| !matches!(i.kind, Kind::Slider(_))).map(|i| (i.rect.left, i.rect.right)).collect();
    spans.sort();
    assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "{spans:?}");
    // One pulled forward is shown last, and stays from one layout to the next.
    a.pulled = a.tasks.slot_key(55);
    for _ in 0..2 {
        a.relayout();
        assert_eq!(shown(&a).last(), Some(&55));
        assert!(!a.apps_behind().contains(&55));
    }
}

#[test]
fn another_shape_leaves_the_bar_as_it_was() {
    let mut a = app(60, 1280, Edge::Bottom);
    a.pulled = a.tasks.slot_key(55);
    a.relayout();
    let before =
        (a.items.iter().map(|i| (i.kind, Rect::from(i.rect))).collect::<Vec<_>>(), a.pulled.clone(), a.bar_rect());
    let left = a.bar_pixels_as(BarShape { edge: Some(Edge::Left), length: Some(1080), ..Default::default() }).unwrap();
    assert_eq!((left.0, left.1), (a.bar_h(), 1080));
    // `bar_pixels_as` ends drawing on the screen again; not here.
    a.offscreen = true;
    let top = a.bar_pixels_as(BarShape { edge: Some(Edge::Top), pins_only: true, ..Default::default() }).unwrap();
    assert_eq!((top.0, top.1), (1280, a.bar_h()));
    let after =
        (a.items.iter().map(|i| (i.kind, Rect::from(i.rect))).collect::<Vec<_>>(), a.pulled.clone(), a.bar_rect());
    assert_eq!(before, after);
}

/// Apps with windows, badges and progress of every kind.
pub fn working(a: &mut App) {
    use super::taskband::{Msg, What};
    use crate::progress::Said;
    let icon = |id| unsafe { windows::Win32::UI::WindowsAndMessaging::LoadIconW(None, id) }.unwrap().0 as isize;
    use windows::Win32::UI::WindowsAndMessaging::{IDI_ERROR, IDI_INFORMATION};
    let said: [Vec<What>; 6] = [
        vec![What::Badge(icon(IDI_INFORMATION))],
        vec![What::Progress(Said::Value(0x6000))],
        vec![What::Progress(Said::Value(0xA000)), What::Progress(Said::State(8))],
        vec![What::Progress(Said::Value(0xC000)), What::Progress(Said::State(4)), What::Badge(icon(IDI_ERROR))],
        vec![What::Progress(Said::State(1))],
        vec![],
    ];
    for (i, said) in said.into_iter().enumerate() {
        let window = window();
        a.tasks.picture_windows(&format!("app{i}"), vec![window], i == 5);
        for what in said {
            a.tasks.on_button(Msg { window, what });
        }
    }
    a.relayout();
}

/// No word of NimbleBar's own is cut off in a panel, in any language.
#[test]
fn every_language_fits_the_panels() {
    use super::flyout::Panel;
    use super::surface::CUT;
    use crate::wifi::Why;
    let mut cut = Vec::new();
    for (code, _) in crate::lang::choices() {
        crate::lang::speak(code, &[]);
        for dpi in [96, 144] {
            let mut a = app(5, 1920, Edge::Bottom);
            a.dpi = dpi;
            a.apply_metrics();
            dress(&mut a, square);
            a.pc_power = Some(crate::power::Status {
                percent: 100,
                plugged_in: false,
                charging: false,
                secs_left: Some(36_000 + 50 * 60),
                saver: true,
            });
            a.bt_devices = [true, false]
                .map(|connected| super::bt::BtDevice {
                    id: String::new(),
                    name: "Headphones".into(),
                    connected,
                    last_connected: 0,
                    address: String::new(),
                })
                .into();
            let whys = [Why::Password, Why::MaybePassword, Why::NoAnswer, Why::Windows(String::new().into())]
                .map(|w| w.words().here());
            let mut nets = Vec::new();
            for link in ["wifi", "cable", "mobile", "none"] {
                for reach in ["internet", "nothing", "local", "sign-in"] {
                    nets.push(serde_json::json!({ "link": link, "reach": reach }));
                }
            }
            nets.push(serde_json::json!({ "wifi": "off" }));
            nets.push(serde_json::json!({ "joining": "Garden" }));
            nets.extend(whys.iter().map(|w| serde_json::json!({ "failed": "Garden", "why": w })));
            nets.extend(whys.iter().map(|w| serde_json::json!({ "asking": "Garden", "why": w })));
            nets.push(
                serde_json::json!({ "asking": "Shed", "why": t!("This password has 5, 10, 13 or 26 characters") }),
            );
            nets.push(serde_json::json!({ "joining": "Shed" }));
            let seen = |name: &str, lock| crate::wifi::Seen {
                ssid: name.into(),
                signal: 100,
                secured: true,
                lock,
                raw: name.into(),
                profile: None,
                connected: false,
            };
            a.wifi_state = crate::wifi::build(
                vec![seen("Garden", crate::wifi::Lock::Wpa2), seen("Shed", crate::wifi::Lock::Wep)],
                Vec::new(),
            );
            CUT.with(|c| c.borrow_mut().clear());
            for n in nets {
                super::pictures::network(&mut a, &n);
                a.panel_picture(Panel::Wifi);
            }
            for p in [Panel::Bluetooth, Panel::Calendar, Panel::Quick, Panel::PcBattery, Panel::Battery(0)] {
                a.panel_picture(p);
            }
            cut.extend(
                CUT.with(|c| std::mem::take(&mut *c.borrow_mut())).into_iter().map(|t| format!("{code} {dpi}: {t}")),
            );
        }
    }
    cut.dedup();
    assert!(cut.is_empty(), "{} cut off:\n{}", cut.len(), cut.join("\n"));
}

/// Pictures of the bar at every edge and of its "more" panel, for a look
/// without a running NimbleBar:
/// `cargo test --release -- --ignored bar_pictures`. They're saved in the
/// folder named by `NIMBLEBAR_PICTURES`, or else the temporary folder, in the
/// language named by `NIMBLEBAR_LANGUAGE`, or else English.
#[test]
#[ignore]
fn bar_pictures() {
    crate::lang::speak(&std::env::var("NIMBLEBAR_LANGUAGE").unwrap_or_default(), &[]);
    let dir = std::env::var_os("NIMBLEBAR_PICTURES").map(Into::into).unwrap_or_else(std::env::temp_dir);
    let save = |name: String, p: Option<(i32, i32, Vec<u32>)>| {
        let (w, h, px) = p.unwrap();
        std::fs::write(dir.join(name), crate::png::encode_bgra(w as u32, h as u32, &px)).unwrap();
    };
    super::surface::load_mdi_font();
    let real = |i: usize| super::icons::sys_icon(&format!("C:\\Windows\\{}", EXES[i % EXES.len()]), 24);
    let entries = {
        use super::menu::Entry::{Heading, Item, Separator};
        let rows = |v: &[&str]| v.iter().map(|t| Item(1, t.to_string())).collect::<Vec<_>>();
        let mut e = vec![Heading(t!("Pinned").into())];
        e.extend(rows(&["Garden plan.docx"]));
        e.push(Heading(t!("Recent").into()));
        e.extend(rows(&["Shopping list.docx", "A letter to the council about the footpath behind the school.docx"]));
        e.push(Heading(t!("Tasks").into()));
        e.extend(rows(&["New blank document"]));
        e.push(Separator);
        e.extend(rows(&[t!("New window"), t!("Unpin from taskbar"), t!("Change icon..."), t!("Icon brightness...")]));
        e.push(Separator);
        e.extend(rows(&[t!("Close window"), t!("End task")]));
        e
    };
    let look = app(1, 1000, Edge::Bottom);
    let s = super::menu::picture(&entries, look.look.fg, look.fill, 144);
    save("menu.png".into(), Some((s.w, s.h, s.pixels())));
    for edge in Edge::ALL {
        for scale in [60, 100, 150] {
            let mut a = app_with(8, if edge.vertical() { 1300 } else { 1700 }, edge, real);
            a.cfg.sliders.set(crate::config::MAIN_ICON_SIZE, scale);
            a.apply_metrics();
            dress(&mut a, real);
            working(&mut a);
            save(format!("bar-{}-{scale}.png", edge.key()), a.bar_pixels());
            for (what, on) in
                [("app", super::tip::On::App(7)), ("tray", super::tip::On::Tray(super::tray::Area::Bar, 1))]
            {
                if a.item_rect(if what == "app" { Kind::Task(7) } else { Kind::Tray(1) }).is_none() {
                    continue;
                }
                let bar = a.bar_pixels().unwrap();
                let (at, s) = a.tip_picture(on).unwrap();
                save(
                    format!("name-{what}-{}-{scale}.png", edge.key()),
                    Some(super::shot::beside(
                        bar,
                        a.bar_rect().into(),
                        (s.w, s.h, s.pixels()),
                        at,
                        160,
                        crate::theme::Rgb(90, 110, 140),
                    )),
                );
            }
            if scale == 100 {
                let mon = RECT { left: 3000, top: 0, right: 4600, bottom: 1300 };
                let (bar, px) = a.sec_picture(7, mon, 96);
                let (at, s) = a.tip_picture(super::tip::On::OtherApp(7, 1)).unwrap();
                let around = crate::theme::Rgb(90, 110, 140);
                save(
                    format!("other-{}.png", edge.key()),
                    Some(super::shot::beside(px, bar, (s.w, s.h, s.pixels()), at, 200, around)),
                );
                let shape = BarShape { full: true, ..Default::default() };
                save(format!("bar-{}-full.png", edge.key()), a.bar_pixels_as(shape));
                a.offscreen = true;
                save(format!("more-{}.png", edge.key()), a.more_pixels_as(shape));
            }
        }
    }
    for edge in Edge::ALL {
        use super::flyout::Panel;
        let mut a = app_with(8, 1300, edge, real);
        dress(&mut a, real);
        super::tray::pretend_behind();
        a.relayout();
        let (r, px, _) = a.panel_picture(Panel::Overflow).unwrap();
        a.pretend_open(Some(Panel::Overflow));
        let (at, s) = a.tip_picture(super::tip::On::Tray(super::tray::Area::Overflow, 1)).unwrap();
        a.pretend_open(None);
        save(
            format!("name-overflow-{}.png", edge.key()),
            Some(super::shot::beside(px, r.into(), (s.w, s.h, s.pixels()), at, 0, crate::theme::Rgb(90, 110, 140))),
        );
    }
}

/// Joining a new network in the panel: the box, what is typed, the wait, a
/// wrong password, and the end.
#[test]
fn a_new_network_is_joined_in_the_panel() {
    use super::wifi::{pretend, Cmd};
    use crate::net::{Medium, Reach, Status};
    use crate::wifi::{build, Lock, Seen, Why};
    let seen = |name: &str, lock, profile: Option<&str>| Seen {
        ssid: name.into(),
        signal: 50,
        secured: lock != Lock::Open,
        lock,
        raw: name.into(),
        profile: profile.map(Into::into),
        connected: false,
    };
    let list = || {
        vec![
            seen("A home", Lock::Wpa2, Some("A home")),
            seen("B new", Lock::Wpa3, None),
            seen("C work", Lock::Other, None),
            seen("D cafe", Lock::Open, None),
        ]
    };
    let mut a = app(3, 1920, Edge::Bottom);
    let (handle, sent) = pretend();
    a.wifi = Some(handle);
    a.radios.wifi = Some(true);
    a.net = Some(Status { link: Some(Medium::Wifi), reach: Reach::Internet });
    a.wifi_state = build(list(), Vec::new());
    a.pretend_open(Some(super::flyout::Panel::Wifi));
    let rows = a.wifi_row_count();
    // Power, A home, B new.
    a.wifi_activate(2, 0);
    assert_eq!(a.wifi_row_count(), rows + 1);
    // A scan that ends meanwhile waits: the rows stay put.
    a.wifi_update(build(vec![seen("Z", Lock::Open, None)], Vec::new()));
    assert_eq!(a.wifi_row_count(), rows + 1);
    let typed = |a: &mut App, t: &str| t.encode_utf16().for_each(|c| a.wifi_key(c));
    typed(&mut a, "short\r");
    assert_eq!(a.wifi_row_count(), rows + 2, "too short is said under the box");
    assert!(sent.try_recv().is_err());
    typed(&mut a, "er password\u{8}d\r");
    let Ok(Cmd::Join(n)) = sent.try_recv() else { panic!("nothing was joined") };
    assert_eq!((n.ssid.as_str(), n.lock, n.secret.len()), ("B new", Lock::Wpa3, 16));
    assert_eq!(a.wifi_joining.as_deref(), Some("B new"));
    // Nothing more is taken while it connects.
    typed(&mut a, "more than eight\r");
    assert!(sent.try_recv().is_err());
    a.wifi_joined("B new".into(), Err(Why::MaybePassword));
    assert_eq!((a.wifi_joining.as_deref(), a.wifi_row_count()), (None, rows + 2));
    // The box was emptied when the password went.
    typed(&mut a, "1234567\r");
    assert!(sent.try_recv().is_err());
    typed(&mut a, "8\r");
    assert!(matches!(sent.try_recv(), Ok(Cmd::Join(n)) if n.secret.len() == 8));
    a.wifi_joined("B new".into(), Ok(()));
    // Closed, and the list that waited is there: power, Z, settings.
    assert!(a.flyout.ask.is_none() && a.wifi_held.is_none());
    assert_eq!(a.wifi_row_count(), 3);

    // Escape puts the box away, and so does closing the panel.
    a.wifi_update(build(list(), Vec::new()));
    a.wifi_activate(2, 0);
    a.wifi_key(0x1B);
    assert!(a.flyout.ask.is_none());
    a.wifi_activate(2, 0);
    a.close_panel();
    assert!(a.flyout.ask.is_none());
    assert!(matches!(sent.try_recv(), Ok(Cmd::Watch(false))));

    // An open one asks first too, and a saved one's failure is said under it.
    a.pretend_open(Some(super::flyout::Panel::Wifi));
    a.wifi_activate(4, 0);
    assert!(sent.try_recv().is_err());
    a.wifi_activate(5, 10_000);
    assert!(matches!(sent.try_recv(), Ok(Cmd::Join(n)) if n.lock == Lock::Open && n.secret.is_empty()));
    a.wifi_joined("D cafe".into(), Err(Why::NoAnswer));
    a.wifi_activate(1, 0);
    assert!(matches!(sent.try_recv(), Ok(Cmd::Connect(p, Lock::Wpa2)) if p == "A home"));
    a.wifi_joined("A home".into(), Err(Why::Password));
    assert_eq!(a.wifi_row_count(), rows + 1);
}

/// An old kind of network is joined like a new one, and called weak.
#[test]
fn an_old_network_is_joined_in_the_panel() {
    use super::wifi::{pretend, Cmd};
    use crate::wifi::{build, Lock, Seen};
    let mut a = app(3, 1920, Edge::Bottom);
    let (handle, sent) = pretend();
    a.wifi = Some(handle);
    a.radios.wifi = Some(true);
    a.net = Some(crate::net::Status { link: Some(crate::net::Medium::Wifi), reach: crate::net::Reach::Internet });
    a.wifi_state = build(
        vec![Seen {
            ssid: "Old".into(),
            signal: 50,
            secured: true,
            lock: Lock::Wep,
            raw: b"Old".to_vec(),
            profile: None,
            connected: false,
        }],
        Vec::new(),
    );
    a.pretend_open(Some(super::flyout::Panel::Wifi));
    assert!(a.wifi_parts().iter().any(|(_, p)| p.name.contains("Weak security")));
    let rows = a.wifi_row_count();
    a.wifi_activate(1, 0);
    "eight888\r".encode_utf16().for_each(|c| a.wifi_key(c));
    assert_eq!(a.wifi_row_count(), rows + 2, "no such key: said under the box");
    assert!(sent.try_recv().is_err());
    "\u{8}\u{8}\u{8}\r".encode_utf16().for_each(|c| a.wifi_key(c));
    assert!(matches!(sent.try_recv(), Ok(Cmd::Join(n)) if n.lock == Lock::Wep && n.secret.len() == 5));
}

/// The network button is on every PC, whatever it's online through.
#[test]
fn a_pc_without_wifi_has_a_network_button() {
    use crate::net::{Medium, Reach, Status};
    let mut a = app(3, 1920, Edge::Bottom);
    a.radios = Default::default();
    a.relayout();
    assert_eq!(a.item_rect(Kind::Wifi), None);
    a.net_update(Status { link: Some(Medium::Cable), reach: Reach::Internet });
    assert!(a.item_rect(Kind::Wifi).is_some());
    // The connection, and settings: nothing about Wi-Fi.
    assert_eq!((a.wifi_row_count(), a.net_page()), (2, "ms-settings:network-status"));
}

/// Which panels open on hover, by the one setting, and what a click does.
#[test]
fn panels_open_on_hover_or_with_a_click() {
    use super::flyout::Panel;
    let mut a = app(3, 1920, Edge::Bottom);
    dress(&mut a, square);
    let mut pods = a.batteries[0].clone();
    pods.kind = crate::battery::Kind::Earbuds;
    a.batteries.push(pods);
    a.relayout();
    let shared = [
        (Kind::Volume, Panel::Volume),
        (Kind::Wifi, Panel::Wifi),
        (Kind::Bluetooth, Panel::Bluetooth),
        (Kind::TrayChevron, Panel::Overflow),
        (Kind::TrayGroup(0), Panel::TrayGroup(0)),
        (Kind::Clock, Panel::Calendar),
        (Kind::Battery(1), Panel::Battery(1)),
        (Kind::PcBattery, Panel::PcBattery),
    ];
    assert!(a.cfg.panels_on_hover);
    for (k, p) in shared {
        assert_eq!(a.hover_panel(k), Some(p), "{k:?}");
    }
    // A mouse's battery has no panel, and "more" waits for a click.
    assert_eq!((a.hover_panel(Kind::Battery(0)), a.hover_panel(Kind::More)), (None, None));

    // A click on a button whose panel the pointer opened leaves it open.
    let r = rect_of(&a, Kind::Clock);
    a.pretend_open(Some(Panel::Calendar));
    a.pressed = Some(Kind::Clock);
    a.button_up((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    assert_eq!(a.flyout.panel(), Some(Panel::Calendar));

    a.cfg.panels_on_hover = false;
    for (k, p) in shared {
        assert_eq!((a.hover_panel(k), a.panel_of(k)), (None, Some(p)), "{k:?}");
        // The click that opens it also closes it.
        a.pretend_open(Some(p));
        a.press_kind(k);
        assert_eq!(a.flyout.panel(), None, "{k:?}");
    }
}
