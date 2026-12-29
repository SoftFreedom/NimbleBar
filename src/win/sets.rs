//! Pin sets on disk and from the command line (`crate::pin_sets`).
//!
//! `pin-sets\<name>.txt` in the settings folder is a set;
//! `nimblebar-pin-set.txt` in the data folder names the one on the bar. `nimblebar.exe --pin-set <name>` asks the
//! running NimbleBar to put another set on the bar (a hotkey or macro key
//! can run it). Reading and writing here is for workers and for start-up;
//! the UI thread never waits on the disk.

use super::tasks::Tasks;
use super::util::*;
use crate::pin_sets::{self, Set};
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

/// `COPYDATASTRUCT::dwData` for a pin-set request ("PSET").
const MAGIC: usize = 0x5053_4554;

pub fn dir() -> PathBuf {
    settings_dir().join(pin_sets::DIR)
}

/// The settings folder, where a set's own shortcuts are written from.
pub fn base() -> String {
    settings_dir().to_string_lossy().into_owned()
}

pub fn path(name: &str) -> PathBuf {
    dir().join(pin_sets::file_of(name))
}

fn current_file() -> PathBuf {
    data_dir().join(pin_sets::CURRENT_FILE)
}

/// Every set's name, by name.
pub fn names() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().is_file())
                .filter_map(|e| pin_sets::name_of(&e.file_name().to_string_lossy()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// What the bar starts with.
pub struct Start {
    pub name: String,
    pub set: Set,
    pub names: Vec<String>,
    /// Lines for the log.
    pub notes: Vec<String>,
    /// The set's file is there and couldn't be read: it must be left as
    /// it is, not written over with the empty set the bar now shows.
    pub unreadable: bool,
}

/// The set to start with. With no sets yet (the first start with them),
/// the first is made from what the bar had: `legacy_pins` (`[pins]` in the
/// settings file) and `nimblebar-apps.txt`, both left as they are.
pub fn at_start(legacy_pins: &[String]) -> Start {
    let mut notes = Vec::new();
    let names = names();
    if names.is_empty() {
        let apps = std::fs::read_to_string(data_dir().join("nimblebar-apps.txt")).unwrap_or_default();
        let set = pin_sets::from_legacy(legacy_pins, &apps);
        let name = pin_sets::DEFAULT_NAME.to_string();
        let text = pin_sets::format(&set.pins, &set.order, &base());
        let wrote = std::fs::create_dir_all(dir())
            .and_then(|_| crate::files::write_atomic(path(&name), &text))
            .and_then(|_| crate::files::write_atomic(current_file(), format!("{name}\n")));
        match wrote {
            Ok(()) => notes.push(format!(
                "pin sets: made the first set, \"{name}\", from the {} pins and the order the bar had",
                set.pins.len()
            )),
            Err(e) => notes.push(format!("pin sets: couldn't write the first set to {}: {e}", path(&name).display())),
        }
        // As the file reads back, so the bar and the file agree.
        return Start {
            set: pin_sets::parse(&text, &base()),
            names: vec![name.clone()],
            name,
            notes,
            unreadable: false,
        };
    }
    let wanted = std::fs::read_to_string(current_file()).unwrap_or_default();
    let name = pin_sets::choose(&wanted, &names).unwrap_or(pin_sets::DEFAULT_NAME).to_string();
    if !wanted.trim().eq_ignore_ascii_case(&name) {
        notes.push(format!("pin sets: \"{}\" isn't there; showing \"{name}\"", wanted.trim()));
        let _ = crate::files::write_atomic(current_file(), format!("{name}\n"));
    }
    let mut unreadable = false;
    let set = match crate::files::read_text(path(&name)) {
        crate::files::Text::Read(t) => pin_sets::parse(&t, &base()),
        crate::files::Text::Missing => {
            notes.push(format!("pin sets: {} isn't there; starting it empty", path(&name).display()));
            Set::default()
        }
        crate::files::Text::Unreadable(e) => {
            notes.push(format!("pin sets: couldn't read {}: {e}. The bar shows no pins, and the file is left as it is: what's pinned now isn't saved until the file can be read or another pin set is chosen", path(&name).display()));
            unreadable = true;
            Set::default()
        }
    };
    Start { name, set, names, notes, unreadable }
}

/// Remember which set is on the bar (off the UI thread).
pub fn write_current(name: &str) {
    let text = format!("{name}\n");
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let _ = crate::files::write_atomic(current_file(), text);
    });
}

/// A set's file read on a worker, for the bar to show.
pub struct Loaded {
    pub name: String,
    pub text: Result<String, String>,
    pub names: Vec<String>,
}

/// Read set `name` on a worker, once what was changed in it is written,
/// then run `then` with it on the UI thread.
pub fn load(tasks: &Tasks, name: String, then: impl FnOnce(Loaded) + Send + 'static) {
    tasks.in_turn(move || {
        let names = names();
        // The name as its file has it, whatever case was asked for.
        let (name, text) = match names.iter().find(|n| n.eq_ignore_ascii_case(&name)) {
            Some(n) => (n.clone(), std::fs::read_to_string(path(n)).map_err(|e| e.to_string())),
            None => (name, Err("there's no pin set of that name".to_string())),
        };
        let f: Box<dyn FnOnce() + Send> = Box::new(move || then(Loaded { name, text, names }));
        post_box(WM_APP_RUN, f);
    });
}

/// Pin `line` on every set but `except`, on a worker. Sets that have it
/// already are left as they are.
pub fn pin_on_others(tasks: &Tasks, line: String, except: String, log: crate::log::Logger) {
    tasks.in_turn(move || {
        let mut added = Vec::new();
        for n in names().into_iter().filter(|n| !n.eq_ignore_ascii_case(&except)) {
            let Ok(text) = std::fs::read_to_string(path(&n)) else { continue };
            if let Some(t) = pin_sets::with_pin(&text, &line, &base()) {
                match crate::files::write_atomic(path(&n), t) {
                    Ok(()) => added.push(n),
                    Err(e) => log.error(format!("couldn't pin on the set \"{n}\": {e}")),
                }
            }
        }
        log.info(format!(
            "pinned on every set: {line} (added to: {})",
            if added.is_empty() { "none, all had it".into() } else { added.join(", ") }
        ));
    });
}

/// A pin's shortcut that NimbleBar wrote, unpinned from set `current`:
/// delete it unless another set still pins it. On a worker.
pub fn remove_link_if_unused(tasks: &Tasks, spec: String, current: String) {
    tasks.in_turn(move || {
        let others: Vec<String> = names()
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(&current))
            .filter_map(|n| std::fs::read_to_string(path(&n)).ok())
            .collect();
        if pin_sets::link_unused(&spec, &others, &base()) {
            let _ = std::fs::remove_file(&spec);
        }
    });
}

/// Take set `name` away: its file goes to `pin-sets\removed\`, to bring
/// back by hand. On a worker.
pub fn remove(tasks: &Tasks, name: String, log: crate::log::Logger) {
    tasks.in_turn(move || {
        let kept = dir().join(pin_sets::REMOVED_DIR);
        let to = kept.join(pin_sets::file_of(&name));
        let _ = std::fs::create_dir_all(&kept);
        let _ = std::fs::remove_file(&to);
        match std::fs::rename(path(&name), &to) {
            Ok(()) => log.info(format!("pin set \"{name}\" removed; its file is kept at {}", to.display())),
            Err(e) => log.error(format!("couldn't remove the pin set \"{name}\": {e}")),
        }
    });
}

/// The `--pin-set <name>` process: ask the running NimbleBar, then exit.
/// 0: asked (or it's on the bar already); 2: NimbleBar isn't running;
/// 3: no such set, or no name given.
pub fn request(args: &[String]) -> i32 {
    use std::io::Write;
    let all = names();
    let Some(name) = args.first().and_then(|a| all.iter().find(|n| n.eq_ignore_ascii_case(a.trim()))) else {
        let _ = writeln!(
            std::io::stderr(),
            "usage: nimblebar.exe --pin-set <name>; the sets are: {}",
            if all.is_empty() { "(none yet)".into() } else { all.join(", ") }
        );
        return 3;
    };
    let class = wide("NimbleBar.Bar");
    let Ok(bar) = (unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }) else {
        let _ = writeln!(std::io::stderr(), "NimbleBar isn't running");
        return 2;
    };
    let msg = wide(name);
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
        return 2;
    }
    0
}

/// `WM_COPYDATA` on the bar. Returns whether it was a pin-set request.
pub fn handle(lp: LPARAM) -> bool {
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != MAGIC || cds.lpData.is_null() {
        return false;
    }
    // SAFETY: for `WM_COPYDATA` Windows copies `cbData` bytes into this process,
    // and they stay until this message is answered.
    let words = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    let name = from_wide(words);
    super::with_app(|a| a.log.info(format!("pin set asked for from the command line: {name}")));
    super::switch_pin_set(&name);
    true
}
