//! `nimblebar.exe --shot [bar|flyout|settings|settings:<page>[:row[:scroll]]|all] [dir]`:
//! ask the running
//! NimbleBar to save what it draws as PNG files, so a change can be checked
//! without a screenshot of the user's desktop.
//!
//! The running process does the capture, because it owns the windows: the bar
//! and an open panel from their own frames, the settings window with
//! `PrintWindow`. If the settings window isn't open, it is opened off-screen
//! and without focus, captured, and closed again. The files land in `dir`
//! (default `data\shots\` next to the exe) with `shots.txt` listing them, written
//! last. Pages are `home`, `appearance`, `apps`, `sound`, `clock`, `tray`,
//! `live`, `ha`, `behaviour` and `advanced` (`general` still names
//! Appearance); `settings:ha:0` also
//! selects Home Assistant button 0, and `settings:apps::900` shows the Apps
//! page scrolled 900 pixels down (as far as it goes, if that's less). A
//! page shot is saved as `settings-<page>.png`. Three more names show what
//! isn't in the rail: `chooser` (the picture chooser, for the first app),
//! `pick` (the device list under a button's entity) and `items` (the first
//! menu item opened). `"settings:find=<words>"`
//! shows what Find a setting finds for those words (`settings-find.png`).
//!
//! `bar:1600` draws the bar as on a monitor 1600 pixels wide (or high, for a
//! bar at a side), `bar:1600:pins` leaves out apps that aren't pinned: for
//! pictures that are readable in a document. `bar:edge=top` draws it as at
//! that edge of the screen (`bar_edge`), and goes with the others:
//! `bar:edge=left:1080:pins`. `bar:full` repeats the apps until there are too
//! many for the bar. The bar on screen stays as it is. `more` takes the same
//! words and draws the open panel of the apps that bar has no room for, with
//! the bar beside it (nothing if every app fits). `light` draws the light panel of the first
//! button that has one.

use super::surface::Surface;
use super::util::*;
use crate::edge::Rect;
use std::cell::RefCell;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const TIMER_SHOT: usize = 40;
/// `COPYDATASTRUCT::dwData` for a shot request ("SHOT").
const MAGIC: usize = 0x5348_4F54;
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

struct Shot {
    name: String,
    w: i32,
    h: i32,
    px: Vec<u32>,
}

/// A request waiting for the settings window to finish drawing.
struct Pending {
    dir: PathBuf,
    shots: Vec<Shot>,
    opened: bool,
    /// File name for the settings capture (`settings` or `settings-<page>`).
    name: String,
}

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
}

/// The bar in another shape than the one on screen: `bar:<parts>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarShape {
    /// The monitor's size along the bar.
    pub length: Option<i32>,
    pub pins_only: bool,
    /// The apps repeated until they don't fit.
    pub full: bool,
    pub edge: Option<crate::edge::Edge>,
}

impl BarShape {
    fn parse(what: &str) -> BarShape {
        let mut s = BarShape::default();
        for part in what.split(':').skip(1) {
            if let Some(e) = part.strip_prefix("edge=") {
                s.edge = crate::edge::Edge::parse(e);
            } else if part == "pins" {
                s.pins_only = true;
            } else if part == "full" {
                s.full = true;
            } else if let Some(n) = part.parse().ok().filter(|n| (200..=16_000).contains(n)) {
                s.length = Some(n);
            }
        }
        s
    }
}

type Pixels = (i32, i32, Vec<u32>);

/// A picture of `panel` open at `at` against the bar at `bar_at` (both on the
/// screen), with `margin` pixels more of the bar at each end and `around`
/// where neither is.
pub fn beside(bar: Pixels, bar_at: Rect, panel: Pixels, at: Rect, margin: i32, around: crate::theme::Rgb) -> Pixels {
    let mut all = Rect::new(
        bar_at.left.min(at.left),
        bar_at.top.min(at.top),
        bar_at.right.max(at.right),
        bar_at.bottom.max(at.bottom),
    );
    if bar_at.width() > bar_at.height() {
        (all.left, all.right) = ((at.left - margin).max(all.left), (at.right + margin).min(all.right));
    } else {
        (all.top, all.bottom) = ((at.top - margin).max(all.top), (at.bottom + margin).min(all.bottom));
    }
    let (w, h) = (all.width(), all.height());
    let back = 0xFF00_0000 | (around.0 as u32) << 16 | (around.1 as u32) << 8 | around.2 as u32;
    let mut out = vec![back; (w * h) as usize];
    for ((pw, ph, px), r) in [(bar, bar_at), (panel, at)] {
        for y in r.top.max(all.top)..(r.top + ph).min(all.bottom) {
            for x in r.left.max(all.left)..(r.left + pw).min(all.right) {
                out[((y - all.top) * w + x - all.left) as usize] = px[((y - r.top) * pw + x - r.left) as usize];
            }
        }
    }
    (w, h, out)
}

/// The `--shot` process: send the request, wait for `shots.txt`, print it.
pub fn request(args: &[String]) -> i32 {
    use std::io::Write;
    let what = args.first().map(String::as_str).unwrap_or("all");
    let dir = args.get(1).map(PathBuf::from).unwrap_or_else(|| data_dir().join("shots"));
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    let marker = dir.join("shots.txt");
    let _ = std::fs::remove_file(&marker);
    let class = wide("NimbleBar.Bar");
    let Ok(bar) = (unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }) else {
        let _ = writeln!(std::io::stderr(), "NimbleBar isn't running");
        return 2;
    };
    let msg = wide(&format!("{what}|{}", dir.display()));
    let cds = COPYDATASTRUCT { dwData: MAGIC, cbData: (msg.len() * 2) as u32, lpData: msg.as_ptr() as *mut _ };
    let mut result = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            bar,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut result),
        )
    };
    if sent.0 == 0 || result != 1 {
        let _ = writeln!(std::io::stderr(), "the running NimbleBar didn't take the request (an older build?)");
        return 3;
    }
    for _ in 0..200 {
        if let Ok(list) = std::fs::read_to_string(&marker) {
            let _ = writeln!(std::io::stdout(), "{list}");
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = writeln!(std::io::stderr(), "timed out waiting for {}", marker.display());
    4
}

/// `WM_COPYDATA` on the bar. Returns whether it was a shot request.
pub fn handle(bar: HWND, lp: LPARAM) -> bool {
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != MAGIC || cds.lpData.is_null() {
        return false;
    }
    // SAFETY: for `WM_COPYDATA` Windows copies `cbData` bytes into this process,
    // and they stay until this message is answered.
    let words = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    let text = from_wide(words);
    let Some((what, dir)) = text.split_once('|') else { return false };
    // `settings:<page>` or `settings:ha:<row>` shows that page first.
    let mut parts = what.split(':');
    let what = parts.next().unwrap_or("");
    let page = parts.next().filter(|p| !p.is_empty()).map(str::to_string);
    let row = parts.next().and_then(|r| r.parse::<usize>().ok());
    // `settings:apps::900`: that page scrolled 900 pixels down.
    let scroll = parts.next().and_then(|r| r.parse::<i32>().ok());
    let name = match &page {
        Some(p) if p.starts_with("find=") => "settings-find".to_string(),
        Some(p) => format!("settings-{p}"),
        None => "settings".to_string(),
    };
    let all = what == "all";
    let mut shots = Vec::new();
    if all || what == "bar" {
        let shape = BarShape::parse(text.split('|').next().unwrap_or(""));
        if let Some((w, h, px)) =
            super::with_app(|a| if shape == BarShape::default() { a.bar_pixels() } else { a.bar_pixels_as(shape) })
                .flatten()
        {
            shots.push(Shot { name: "bar".into(), w, h, px });
        }
    }
    if what == "more" {
        let shape = BarShape::parse(text.split('|').next().unwrap_or(""));
        if let Some((w, h, px)) = super::with_app(|a| a.more_pixels_as(shape)).flatten() {
            shots.push(Shot { name: "more".into(), w, h, px });
        }
    }
    if all || what == "flyout" {
        if let Some((w, h, px)) = super::with_app(|a| a.flyout_pixels()).flatten() {
            shots.push(Shot { name: "flyout".into(), w, h, px });
        }
    }
    if what == "light" {
        if let Some((w, h, px)) = super::with_app(|a| a.light_pixels()).flatten() {
            shots.push(Shot { name: "light".into(), w, h, px });
        }
    }
    let dir = PathBuf::from(dir);
    let want_settings = all || what == "settings";
    match super::settings::hwnd_if_open() {
        Some(_) if want_settings && page.is_some() => {
            super::settings::show_page(page.as_deref().unwrap_or(""), row, scroll);
            PENDING.with(|p| *p.borrow_mut() = Some(Pending { dir, shots, opened: false, name }));
            // Let the page draw before it's captured.
            unsafe { SetTimer(Some(bar), TIMER_SHOT, 400, None) };
        }
        Some(s) if want_settings => {
            if let Some(shot) = capture(s, &name) {
                shots.push(shot);
            }
            write(dir, shots);
        }
        None if what == "settings" => {
            super::open_settings_quiet();
            if let Some(p) = &page {
                super::settings::show_page(p, row, scroll);
            }
            PENDING.with(|p| *p.borrow_mut() = Some(Pending { dir, shots, opened: true, name }));
            // Give it time to draw before it's captured.
            unsafe { SetTimer(Some(bar), TIMER_SHOT, 400, None) };
        }
        _ => write(dir, shots),
    }
    true
}

/// `TIMER_SHOT`: the settings window has drawn; capture it and finish.
pub fn timer(bar: HWND) {
    unsafe {
        let _ = KillTimer(Some(bar), TIMER_SHOT);
    }
    let Some(mut p) = PENDING.with(|p| p.borrow_mut().take()) else { return };
    if let Some(s) = super::settings::hwnd_if_open() {
        if let Some(shot) = capture(s, &p.name) {
            p.shots.push(shot);
        }
        if p.opened {
            super::settings::close_window();
        }
    }
    write(p.dir, p.shots);
}

/// A window's visible frame (without the invisible resize border), drawn by
/// DWM into a bitmap whether or not it's on screen.
fn capture(h: HWND, name: &str) -> Option<Shot> {
    let mut wr = RECT::default();
    let mut fr = RECT::default();
    unsafe {
        GetWindowRect(h, &mut wr).ok()?;
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut fr as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_err()
        {
            fr = wr;
        }
    }
    let (w, ht) = (wr.right - wr.left, wr.bottom - wr.top);
    let s = Surface::new(w, ht)?;
    if !unsafe { PrintWindow(h, s.dc, PW_RENDERFULLCONTENT) }.as_bool() {
        return None;
    }
    let all = s.pixels();
    let (x0, y0) = ((fr.left - wr.left).max(0), (fr.top - wr.top).max(0));
    let (cw, ch) = ((fr.right - fr.left).min(w - x0), (fr.bottom - fr.top).min(ht - y0));
    let mut px = Vec::with_capacity((cw * ch) as usize);
    for y in y0..y0 + ch {
        let row = (y * w + x0) as usize;
        px.extend_from_slice(&all[row..row + cw as usize]);
    }
    Some(Shot { name: name.into(), w: cw, h: ch, px })
}

/// A window's visible frame, for `--pictures`.
pub fn pixels_of(h: HWND) -> Option<(i32, i32, Vec<u32>)> {
    capture(h, "").map(|s| (s.w, s.h, s.px))
}

/// Encode and write on a worker (the UI thread never waits on the disk),
/// then `shots.txt`, which the `--shot` process waits for.
fn write(dir: PathBuf, shots: Vec<Shot>) {
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let mut done = Vec::new();
        for s in shots {
            let path = dir.join(format!("{}.png", s.name));
            if std::fs::write(&path, crate::png::encode_bgra(s.w as u32, s.h as u32, &s.px)).is_ok() {
                done.push(format!("{} {}x{}", path.display(), s.w, s.h));
            }
        }
        let _ = std::fs::write(dir.join("shots.txt"), done.join("\n"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edge::Edge;

    #[test]
    fn bar_shapes() {
        assert_eq!(BarShape::parse("bar"), BarShape::default());
        assert_eq!(BarShape::parse("all"), BarShape::default());
        assert_eq!(BarShape::parse("bar:1600"), BarShape { length: Some(1600), ..Default::default() });
        assert_eq!(
            BarShape::parse("bar:1600:pins"),
            BarShape { length: Some(1600), pins_only: true, ..Default::default() }
        );
        assert_eq!(BarShape::parse("bar:edge=left"), BarShape { edge: Some(Edge::Left), ..Default::default() });
        assert_eq!(
            BarShape::parse("bar:edge=top:1200:pins"),
            BarShape { length: Some(1200), pins_only: true, edge: Some(Edge::Top), ..Default::default() }
        );
        assert_eq!(
            BarShape::parse("more:full:edge=right"),
            BarShape { full: true, edge: Some(Edge::Right), ..Default::default() }
        );
        // Too narrow to lay out, and an edge that isn't one.
        assert_eq!(BarShape::parse("bar:50:edge=middle"), BarShape::default());
    }
}
