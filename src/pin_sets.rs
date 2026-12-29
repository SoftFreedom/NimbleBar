//! Pin sets: what's on the bar's app row, apart
//! from the settings. A set is the pinned apps, the order of the row and
//! the spacers and dividers in it, in one file, `pin-sets\<name>.txt`. One
//! set is on the bar at a time (`nimblebar-pin-set.txt` names it), and
//! pinning, unpinning and dragging change that set as they happen: nothing
//! to save, so nothing goes stale. Versions of the settings never carry
//! pins. Pure, so it's tested on any OS; `win` reads and writes the files.
//!
//! The file is the row, top to bottom as the bar reads left to right:
//!
//! ```text
//! pin = C:\...\pins\Chrome.lnk
//! divider:1
//! pin = C:\...\pins\scrcpy.lnk | c:\...\scrcpy.exe
//! app:chrome.userdata.profile13
//! ```
//!
//! A `pin = ` line is a pinned app, as `[pins]` held it (`config::split_pin`);
//! `divider:N` and `spacer:N` are separators; `app:<key>` is where an app
//! that isn't pinned goes while it runs.

/// The folder of sets, in the settings folder.
pub const DIR: &str = "pin-sets";
/// The file naming the set that's on the bar.
pub const CURRENT_FILE: &str = "nimblebar-pin-set.txt";
/// The set an existing bar's pins become, and a new install's.
pub const DEFAULT_NAME: &str = "Main";
/// Where a removed set's file is kept, under [`DIR`].
pub const REMOVED_DIR: &str = "removed";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Set {
    /// Pin lines in file order: `<spec>` or `<spec> | <exe>`.
    pub pins: Vec<String>,
    /// The row's keys in order: `pin:<spec, lower case>`, `app:<key>`,
    /// `divider:N`, `spacer:N` (`crate::order`).
    pub order: Vec<String>,
}

/// A pin line's spec: the part before any `|`.
fn spec_of(line: &str) -> &str {
    crate::config::split_pin(line).0
}

/// The order's key for a pin line.
pub fn pin_key(line: &str) -> String {
    format!("pin:{}", spec_of(line).to_lowercase())
}

/// Whether `set` pins `spec` (compared without case).
pub fn has_pin(set: &Set, spec: &str) -> bool {
    set.pins.iter().any(|p| spec_of(p).eq_ignore_ascii_case(spec))
}

/// A pin line from a set's file with its shortcut's whole path: in the
/// file, one in the settings folder (`base`) is written from there
/// (`pins\App.lnk`), so that the folder can be moved or copied. A bare name
/// stays as it is.
fn whole(line: &str, base: &str) -> String {
    let relative =
        !line.starts_with(['\\', '/', '%']) && !spec_of(line).contains(':') && spec_of(line).contains(['\\', '/']);
    if relative {
        format!("{base}\\{line}")
    } else {
        line.to_string()
    }
}

/// And back, for writing.
fn from_base<'a>(line: &'a str, base: &str) -> &'a str {
    let inside = line.get(..base.len()).is_some_and(|l| !base.is_empty() && l.to_lowercase() == base.to_lowercase());
    if inside {
        line[base.len()..].strip_prefix('\\').unwrap_or(line)
    } else {
        line
    }
}

/// Read a set's file. `base` is the settings folder; the set holds whole
/// paths.
pub fn parse(text: &str, base: &str) -> Set {
    let mut set = Set::default();
    for l in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if l.is_empty() || l.starts_with(';') || l.starts_with('#') {
            continue;
        }
        let pin = l.split_once('=').filter(|(k, _)| k.trim().eq_ignore_ascii_case("pin")).map(|(_, v)| v.trim());
        match pin {
            Some(line) if !spec_of(line).is_empty() => {
                let line = whole(line, base);
                if !has_pin(&set, spec_of(&line)) {
                    set.order.push(pin_key(&line));
                    set.pins.push(line);
                }
            }
            Some(_) => {}
            None => {
                if !set.order.iter().any(|k| k == l) {
                    set.order.push(l.to_string());
                }
            }
        }
    }
    set
}

/// The file for `pins` in the remembered `order`. A pin the order doesn't
/// know goes at the end, as the bar shows it; a `pin:` key with no pin
/// behind it is dropped.
pub fn format(pins: &[String], order: &[String], base: &str) -> String {
    let mut out = String::from("; A pin set (NimbleBar): the app row, left to right. Settings > Apps > Pin sets.\n");
    let mut written = vec![false; pins.len()];
    for k in order {
        if k.starts_with("pin:") {
            if let Some(i) = (0..pins.len()).find(|&i| !written[i] && pin_key(&pins[i]) == *k) {
                written[i] = true;
                out += &format!("pin = {}\n", from_base(pins[i].trim(), base));
            }
        } else {
            out += &format!("{k}\n");
        }
    }
    for (i, p) in pins.iter().enumerate() {
        if !written[i] && !spec_of(p).is_empty() {
            out += &format!("pin = {}\n", from_base(p.trim(), base));
        }
    }
    out
}

/// The first set, from what the bar had before sets: `[pins]` in the
/// settings file (already resolved) and `nimblebar-apps.txt`.
pub fn from_legacy(pins: &[String], apps_txt: &str) -> Set {
    let mut set = Set { pins: Vec::new(), order: crate::order::parse(apps_txt) };
    for p in pins {
        if !spec_of(p).is_empty() && !has_pin(&set, spec_of(p)) {
            set.pins.push(p.clone());
        }
    }
    set
}

/// A set file's text with one pin added at the end of its pins (after the
/// last pinned app, before what only runs), or `None` if it has it already.
pub fn with_pin(text: &str, line: &str, base: &str) -> Option<String> {
    let mut set = parse(text, base);
    if spec_of(line).is_empty() || has_pin(&set, spec_of(line)) {
        return None;
    }
    let key = pin_key(line);
    set.order.retain(|k| *k != key);
    let at = set.order.iter().rposition(|k| k.starts_with("pin:")).map_or(0, |i| i + 1);
    set.order.insert(at, key);
    set.pins.push(line.trim().to_string());
    Some(format(&set.pins, &set.order, base))
}

/// Whether a shortcut NimbleBar made for a pin (`spec`) can go once it's
/// unpinned: only if no other set (their files' texts) still pins it.
pub fn link_unused(spec: &str, others: &[String], base: &str) -> bool {
    !others.iter().any(|t| has_pin(&parse(t, base), spec))
}

/// A set's name from its file's, and back. Names are made safe by
/// `versions::clean_name`.
pub fn name_of(file: &str) -> Option<&str> {
    file.strip_suffix(".txt").filter(|n| !n.is_empty())
}

pub fn file_of(name: &str) -> String {
    format!("{name}.txt")
}

/// The set to show: `wanted` if it's among `names` (compared without
/// case), else the default, else the first by name.
pub fn choose<'a>(wanted: &str, names: &'a [String]) -> Option<&'a str> {
    let find = |n: &str| names.iter().find(|x| x.eq_ignore_ascii_case(n.trim())).map(String::as_str);
    find(wanted)
        .or_else(|| find(DEFAULT_NAME))
        .or_else(|| names.iter().min_by_key(|n| n.to_lowercase()).map(String::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    const BASE: &str = "C:\\NB\\settings";

    fn read(text: &str) -> Set {
        parse(text, BASE)
    }

    #[test]
    fn a_moved_settings_folder_keeps_its_pins() {
        let pins = s(&[
            "C:\\nb\\Settings\\pins\\A b.lnk | c:\\a.exe",
            "C:\\NB\\settings-old\\pins\\c.lnk",
            "C:\\b.exe",
            "notepad.exe",
            "shell:AppsFolder\\N!App",
        ]);
        let text = format(&pins, &[], BASE);
        assert!(text.ends_with("pin = pins\\A b.lnk | c:\\a.exe\npin = C:\\NB\\settings-old\\pins\\c.lnk\npin = C:\\b.exe\npin = notepad.exe\npin = shell:AppsFolder\\N!App\n"), "{text}");
        let moved = parse(&text, "D:\\New\\settings");
        assert_eq!(moved.pins[0], "D:\\New\\settings\\pins\\A b.lnk | c:\\a.exe");
        assert_eq!(moved.order[0], "pin:d:\\new\\settings\\pins\\a b.lnk");
        assert_eq!(moved.pins[1..], pins[1..]);
        // The same shortcut written both ways is one pin.
        assert_eq!(read("pin = pins\\a.lnk\npin = C:\\NB\\settings\\pins\\A.lnk\n").pins.len(), 1);
        assert_eq!(with_pin("pin = pins\\a.lnk\n", "C:\\NB\\settings\\pins\\a.lnk", BASE), None);
        assert!(!link_unused("C:\\NB\\settings\\pins\\a.lnk", &s(&["pin = pins\\a.lnk\n"]), BASE));
    }

    #[test]
    fn the_file_is_the_row() {
        let text =
            "; note\npin = C:\\P\\Chrome.lnk\ndivider:1\npin = C:\\p\\s.lnk | c:\\t\\scrcpy.exe\napp:brave\nspacer:2\n";
        let set = read(text);
        assert_eq!(set.pins, s(&["C:\\P\\Chrome.lnk", "C:\\p\\s.lnk | c:\\t\\scrcpy.exe"]));
        assert_eq!(set.order, s(&["pin:c:\\p\\chrome.lnk", "divider:1", "pin:c:\\p\\s.lnk", "app:brave", "spacer:2"]));
        // And back, but for the first line's words.
        let again = format(&set.pins, &set.order, BASE);
        assert_eq!(read(&again), set);
        assert!(
            again.ends_with(
                "pin = C:\\P\\Chrome.lnk\ndivider:1\npin = C:\\p\\s.lnk | c:\\t\\scrcpy.exe\napp:brave\nspacer:2\n"
            ),
            "{again}"
        );
    }

    #[test]
    fn a_pin_twice_counts_once() {
        let set = read("pin = a.exe\npin = A.EXE\napp:x\napp:x\n");
        assert_eq!(set.pins, s(&["a.exe"]));
        assert_eq!(set.order, s(&["pin:a.exe", "app:x"]));
    }

    #[test]
    fn dragging_a_pin_moves_its_line() {
        let pins = s(&["a.exe", "b.exe", "c.exe"]);
        // c dragged first; b isn't in the order yet, a's key is stale-free.
        let text = format(&pins, &s(&["pin:c.exe", "app:x", "pin:gone.exe", "pin:a.exe"]), BASE);
        assert_eq!(read(&text).pins, s(&["c.exe", "a.exe", "b.exe"]));
        assert_eq!(read(&text).order, s(&["pin:c.exe", "app:x", "pin:a.exe", "pin:b.exe"]));
    }

    #[test]
    fn the_old_files_become_the_first_set() {
        let pins = s(&["C:\\P\\A.lnk", "C:\\b.exe | c:\\real.exe", "shell:AppsFolder\\N!App"]);
        let apps = "pin:c:\\b.exe\ndivider:1\npin:c:\\p\\a.lnk\napp:x\npin:c:\\old.exe\n";
        let set = from_legacy(&pins, apps);
        let back = read(&format(&set.pins, &set.order, BASE));
        // The bar's order, the separator between, the launcher's `|` kept,
        // the pin with no place yet at the end, the stale key gone.
        assert_eq!(back.pins, s(&["C:\\b.exe | c:\\real.exe", "C:\\P\\A.lnk", "shell:AppsFolder\\N!App"]));
        assert_eq!(
            back.order,
            s(&["pin:c:\\b.exe", "divider:1", "pin:c:\\p\\a.lnk", "app:x", "pin:shell:appsfolder\\n!app"])
        );
    }

    #[test]
    fn pinning_on_another_set() {
        let text = "pin = a.exe\ndivider:1\npin = b.exe\napp:x\n";
        let t = with_pin(text, "C:\\New.lnk | c:\\n.exe", BASE).unwrap();
        let set = read(&t);
        assert_eq!(set.order, s(&["pin:a.exe", "divider:1", "pin:b.exe", "pin:c:\\new.lnk", "app:x"]));
        assert_eq!(set.pins[2], "C:\\New.lnk | c:\\n.exe");
        // Already there, whatever the case: nothing to write.
        assert_eq!(with_pin(text, "B.EXE", BASE), None);
        assert_eq!(read(&with_pin("", "a.exe", BASE).unwrap()).pins, s(&["a.exe"]));
    }

    #[test]
    fn a_shortcut_stays_while_another_set_pins_it() {
        let others = s(&["pin = C:\\pins\\A.lnk\n", "pin = b.exe\n"]);
        assert!(!link_unused("c:\\pins\\a.lnk", &others, BASE));
        assert!(link_unused("c:\\pins\\z.lnk", &others, BASE));
        assert!(link_unused("c:\\pins\\a.lnk", &[], BASE));
    }

    #[test]
    fn which_set_shows() {
        let names = s(&["School", "Main", "work"]);
        assert_eq!(choose(" WORK\n", &names), Some("work"));
        assert_eq!(choose("gone", &names), Some("Main"));
        assert_eq!(choose("", &s(&["b", "A"])), Some("A"));
        assert_eq!(choose("x", &[]), None);
        assert_eq!(name_of("School.txt"), Some("School"));
        assert_eq!(name_of("notes.md"), None);
        assert_eq!(file_of("School"), "School.txt");
    }
}
