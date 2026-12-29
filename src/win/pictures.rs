//! `nimblebar.exe --pictures <sample.json> <folder>`: draw the bar and its
//! panels from made-up values, for the pictures in the documents.
//!
//! It runs beside a NimbleBar that is in use and leaves it alone: no window
//! is shown, Windows' taskbar and the tray aren't touched, and nothing is
//! read from this PC but the settings beside the exe, the pinned apps' icons
//! and the clock. So the exe to run is a copy in a folder with settings of
//! its own. What's drawn is the bar's own drawing code.
//!
//! The sample file names each picture (`shots`): the panel to open and the
//! button under the pointer. For each, the folder gets `<name>-bar.png`,
//! `<name>-panel.png` and, in `pictures.json`, where they go on the screen.

use super::app::App;
use super::audio::{Mixer, Output, Row};
use super::flyout::Panel;
use super::util::*;
use super::with_app;
use crate::battery::{Kind as Device, Raw};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Not the bar's own class: `--restart` and the rest must find the real one.
const CLASS: &str = "NimbleBar.Pictures";

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn percent(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(0.0) / 100.0
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v[key].as_array().into_iter().flatten()
}

fn rect(r: RECT) -> Value {
    json!({ "x": r.left, "y": r.top, "w": r.right - r.left, "h": r.bottom - r.top })
}

pub fn run(args: &[String], hinst: HINSTANCE) -> i32 {
    let (Some(sample), Some(out)) = (args.first(), args.get(1).map(PathBuf::from)) else { return 2 };
    let read = std::fs::read_to_string(sample).map_err(|e| e.to_string());
    let sample: Value = match read.and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
        Ok(v) => v,
        Err(e) => return fail(&out, &format!("{sample}: {e}")),
    };
    let ini = std::fs::read_to_string(settings_dir().join("nimblebar.ini")).unwrap_or_default();
    let mut cfg = crate::config::load(&ini, &settings_dir());
    cfg.language = sample["language"].as_str().unwrap_or("en").into();
    let log = crate::log::Logger::open(data_dir().join("nimblebar.log"), false, super::this_run());
    let _ = LOG.set(log.clone());
    super::register_class(hinst, CLASS, Some(super::bar_proc), false);
    super::register_class(hinst, super::flyout::CLASS, Some(super::flyout_proc), false);
    super::settings::register(hinst);
    super::surface::load_mdi_font();
    super::locale::speak(sample["language"].as_str().unwrap_or("en"));
    let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let [bar, trigger, panel] = [CLASS, CLASS, super::flyout::CLASS].map(|c| super::create(hinst, c, ex));
    BAR_HWND.store(hval(bar), std::sync::atomic::Ordering::Release);

    let size = |key: &str, or: i64| sample[key].as_i64().unwrap_or(or) as i32;
    let mut app = App::new(cfg, log, hinst, bar, trigger);
    app.mon = RECT { left: 0, top: 0, right: size("width", 1920), bottom: size("height", 1080) };
    app.dpi = size("dpi", 144) as u32;
    app.apply_metrics();
    app.flyout.hwnd = hval(panel);
    let icon_px = app.app_icon_px();
    app.tasks.start_worker(bar, icon_px);
    super::APP.with(|a| *a.borrow_mut() = Some(app));
    // The pins are read and their icons fetched by the worker.
    pump(Duration::from_secs(3));
    with_app(|a| fill(a, &sample, hinst));
    // Drawn once for the icons that are only asked for by drawing.
    for s in list(&sample, "shots") {
        with_app(|a| picture(a, s));
    }
    pump(Duration::from_secs(2));

    let _ = std::fs::create_dir_all(&out);
    let mut done = Vec::new();
    for s in list(&sample, "shots") {
        if let Some(Some((about, images))) = with_app(|a| picture(a, s)) {
            for (part, (w, h, px)) in images {
                let _ = std::fs::write(
                    out.join(format!("{}-{part}.png", text(s, "name"))),
                    crate::png::encode_bgra(w as u32, h as u32, &px),
                );
            }
            done.push(about);
        }
    }
    for page in list(&sample, "settings").filter_map(Value::as_str) {
        super::open_settings_quiet();
        super::settings::show_page(page, None, None);
        pump(Duration::from_millis(800));
        if let Some((w, h, px)) = super::settings::hwnd_if_open().and_then(super::shot::pixels_of) {
            let _ = std::fs::write(
                out.join(format!("settings-{page}.png")),
                crate::png::encode_bgra(w as u32, h as u32, &px),
            );
        }
    }
    let _ = std::fs::write(out.join("pictures.json"), json!({ "shots": done }).to_string());
    // Without the usual shutdown: it would show Windows' taskbar, which the
    // NimbleBar in use keeps hidden.
    std::process::exit(0)
}

fn fail(out: &Path, why: &str) -> i32 {
    let _ = std::fs::create_dir_all(out);
    let _ = std::fs::write(out.join("failed.txt"), why);
    1
}

fn pump(time: Duration) {
    let end = Instant::now() + time;
    let mut msg = MSG::default();
    while Instant::now() < end {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Everything the workers would have reported.
fn fill(a: &mut App, v: &Value, hinst: HINSTANCE) {
    if let Some(version) = v["update"].as_str() {
        super::update::pretend(version);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let key = |r: &Value| text(r, "exe").to_lowercase();
    a.mixer = Mixer {
        rows: list(v, "volume")
            .map(|r| Row {
                key: key(r),
                name: text(r, "name"),
                volume: percent(r, "volume"),
                muted: false,
                active: r["level"].is_number(),
            })
            .collect(),
        outputs: list(v, "outputs")
            .map(|o| Output {
                id: text(o, "name"),
                name: text(o, "name"),
                bluetooth: o["bluetooth"] == true,
                headphones: o["headphones"] == true,
                default: o["default"] == true,
            })
            .collect(),
    };
    a.levels = list(v, "volume").map(|r| (key(r), percent(r, "level") as f32)).collect();
    if v["playing"].is_object() {
        let p = &v["playing"];
        a.now_playing = Some(super::media::NowPlaying {
            title: text(p, "title"),
            artist: text(p, "artist"),
            app: String::new(),
            playing: true,
            can_prev: true,
            can_next: true,
        });
    }
    a.radios = super::radios::Radios { wifi: Some(true), bluetooth: Some(true) };
    let networks = list(v, "wifi")
        .map(|n| crate::wifi::Seen {
            ssid: text(n, "name"),
            signal: n["signal"].as_u64().unwrap_or(80) as u8,
            secured: n["open"] != true,
            lock: if n["open"] == true {
                crate::wifi::Lock::Open
            } else if n["weak"] == true {
                crate::wifi::Lock::Wep
            } else {
                crate::wifi::Lock::Wpa2
            },
            raw: text(n, "name").into_bytes(),
            profile: (n["saved"] == true).then(|| text(n, "name")),
            connected: n["connected"] == true,
        })
        .collect();
    a.wifi_state = crate::wifi::build(networks, Vec::new());
    a.bt_devices = list(v, "bluetooth")
        .map(|d| super::bt::BtDevice {
            id: String::new(),
            name: text(d, "name"),
            connected: d["connected"] == true,
            last_connected: 0,
            address: String::new(),
        })
        .collect();
    let kind = |k: &str| match k {
        "phone" => Device::Phone,
        "mouse" => Device::Mouse,
        "headphones" => Device::Headphones,
        "keyboard" => Device::Keyboard,
        _ => Device::Other,
    };
    a.battery_update(
        list(v, "batteries")
            .map(|b| Raw {
                name: text(b, "name"),
                level: b["level"].as_u64().unwrap_or(50) as u8,
                kind: Some(kind(&text(b, "kind"))),
                always: true,
                ..Default::default()
            })
            .collect(),
    );
    if let Some(percent) = v["pc_battery"].as_u64() {
        a.pc_power = Some(crate::power::Status {
            percent: percent as u8,
            plugged_in: false,
            charging: false,
            secs_left: Some(9000),
            saver: true,
        });
    }
    if v["airpods"].is_object() {
        let p = &v["airpods"];
        let part = |k: &str| p[k].as_u64().map(|l| (l as u8, false, now));
        let (left, right) = (part("left"), part("right"));
        let state = crate::airpods::State {
            model: p["model"].as_u64().unwrap_or(0) as u16,
            pods: left.min(right),
            case: part("case"),
            left,
            right,
        };
        a.airpods_update(super::airpods::Update { log: None, state: Some(state) });
    }
    a.values = v["values"].as_object().into_iter().flatten().map(|(k, x)| (k.clone(), x.to_string())).collect();
    if let Some(lights) = v["lights"].as_object() {
        for (name, l) in lights {
            let attrs = l["attributes"].as_object().cloned().unwrap_or_default();
            a.entities.insert(name.clone(), crate::ha::Entity { state: Some(text(l, "state")), attrs });
        }
        a.ha = Some(Default::default());
        a.ha_connected = true;
    }
    // Programs whose own icons stand in the tray; `behind` for the arrow's.
    let tray: Vec<&Value> = list(v, "tray").collect();
    if !tray.is_empty() {
        let px = a.app_icon_px();
        super::tray::pretend(
            &tray.iter().map(|t| HICON(super::icons::sys_icon(&text(t, "exe"), px) as *mut _)).collect::<Vec<_>>(),
        );
        for (n, _) in tray.iter().enumerate().filter(|(_, t)| t["behind"] == true) {
            super::tray::pretend_hidden(n);
        }
    }
    for r in list(v, "running") {
        let windows: Vec<isize> = list(r, "windows").filter_map(Value::as_str).map(|t| window(hinst, t)).collect();
        for w in &windows {
            // What the app would have sent for its preview.
            let said = list(r, "buttons").enumerate().map(|(n, b)| {
                crate::thumb_buttons::Said::all(
                    n as u32,
                    glyph_icon(&text(b, "glyph")),
                    &text(b, "tip"),
                    u32::from(b["off"] == true),
                )
            });
            let said: Vec<_> = said.collect();
            if !said.is_empty() {
                a.tasks
                    .on_button(super::taskband::Msg { window: *w, what: super::taskband::What::Buttons(said, true) });
            }
        }
        a.tasks.picture_windows(&text(r, "pin"), windows, r["active"] == true);
    }
}

/// A character of Windows' icon font as a white icon, as an app sends one.
fn glyph_icon(glyph: &str) -> isize {
    const SIZE: i32 = 32;
    let Some(s) = super::surface::Surface::new(SIZE, SIZE) else { return 0 };
    let all = RECT { left: 0, top: 0, right: SIZE, bottom: SIZE };
    let (black, white) = (crate::theme::Rgb(0, 0, 0), crate::theme::Rgb(255, 255, 255));
    s.fill(all, black);
    let font = super::surface::font(SIZE, 400, super::surface::glyph_family());
    s.text_centered(font, all, glyph, white);
    super::surface::delete_font(font);
    // As light as it was drawn, so opaque.
    let bits: Vec<u8> = s.pixels().iter().flat_map(|p| [255, 255, 255, (p >> 8) as u8]).collect();
    let mask = [0u8; (SIZE * SIZE / 8) as usize];
    unsafe { CreateIcon(None, SIZE, SIZE, 1, 32, mask.as_ptr(), bits.as_ptr()) }.map_or(0, |i| i.0 as isize)
}

/// A hidden window with a title, for a running app's button and preview.
fn window(hinst: HINSTANCE, title: &str) -> isize {
    let (class, title) = (wide(CLASS), wide(title));
    let h: HWND = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            1600,
            1000,
            None,
            None,
            Some(hinst),
            None,
        )
    }
    .unwrap_or_default();
    hval(h)
}

/// The connection in a picture: what the PC is online through, and what the
/// network panel is doing. Left out, it's a working Wi-Fi.
pub(super) fn network(a: &mut App, v: &Value) {
    use crate::net::{Medium, Reach, Status};
    let link = match v["link"].as_str() {
        Some("cable") => Some(Medium::Cable),
        Some("mobile") => Some(Medium::Mobile),
        Some("none") => None,
        _ => Some(Medium::Wifi),
    };
    let reach = match v["reach"].as_str() {
        Some("nothing") => Reach::Nothing,
        Some("local") => Reach::Local,
        Some("sign-in") => Reach::SignIn,
        _ => Reach::Internet,
    };
    a.net = Some(Status { link, reach });
    a.radios.wifi = match v["wifi"].as_str() {
        Some("no adapter") => None,
        Some("off") => Some(false),
        _ => Some(true),
    };
    a.wifi_state.adapter = a.radios.wifi.is_some();
    a.quiet =
        super::quiet::Quiet { night_light: v["night_light"].as_bool(), do_not_disturb: v["do_not_disturb"].as_bool() };
    a.wifi_joining = v["joining"].as_str().map(str::to_string);
    a.wifi_note = v["failed"].as_str().map(|n| (n.to_string(), text(v, "why")));
    a.picture_ask(v["asking"].as_str(), v["typed"].as_u64().unwrap_or(0), &text(v, "why"));
}

/// Width, height and pixels.
pub type Image = (i32, i32, Vec<u32>);

/// One picture: the bar with a button under the pointer, and its panel.
fn picture(a: &mut App, s: &Value) -> Option<(Value, Vec<(&'static str, Image)>)> {
    network(a, &s["network"]);
    a.relayout();
    let name = text(s, "panel");
    let (what, which) = name.split_once(':').unwrap_or((&name, ""));
    let task = || {
        (0..a.tasks.len())
            .find(|i| a.tasks.pin_line(*i).is_some_and(|l| l.to_lowercase().contains(&which.to_lowercase())))
    };
    let panel = match what {
        "volume" => Some(Panel::Volume),
        "wifi" => Some(Panel::Wifi),
        "quick" => Some(Panel::Quick),
        "bluetooth" => Some(Panel::Bluetooth),
        "calendar" => Some(Panel::Calendar),
        "pc-battery" => Some(Panel::PcBattery),
        "airpods" => crate::battery::low(&a.batteries, a.cfg.battery_threshold)
            .iter()
            .position(|b| b.kind == Device::Earbuds)
            .map(Panel::Battery),
        "light" => Some(Panel::Light(0)),
        "preview" => task().map(Panel::Preview),
        _ => None,
    };
    a.hover = panel.map(super::flyout::anchor);
    let mut images = vec![("bar", a.bar_pixels()?)];
    let b = a.bar_rect();
    let mut about = json!({ "name": text(s, "name"), "bar": rect(b) });
    let on_screen = |r: RECT| {
        rect(RECT { left: r.left + b.left, top: r.top + b.top, right: r.right + b.left, bottom: r.bottom + b.top })
    };
    if let Some(r) = a.hover.and_then(|k| a.item_rect(k)) {
        about["button"] = on_screen(r);
    }
    // Every button by its name in the code, such as `Live(0)`.
    about["items"] =
        a.items.iter().map(|i| (format!("{:?}", i.kind), on_screen(i.rect))).collect::<serde_json::Map<_, _>>().into();
    if let Some(p) = panel {
        let (r, image, thumbs) = a.panel_picture(p)?;
        about["panel"] = rect(r);
        about["windows"] = thumbs.into_iter().map(rect).collect();
        images.push(("panel", image));
    }
    a.hover = None;
    Some((about, images))
}
