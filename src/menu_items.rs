//! The user's own items on the bar's right-click menu: `[commands]` in
//! `nimblebar.ini`, one line each, in menu order:
//!
//! ```text
//! open = Backup | C:\Tools\backup.exe | --quiet
//! command = Lights off | powershell -File C:\Scripts\lights-off.ps1
//! ```
//!
//! `open` starts a program, file, folder or web address as a double-click
//! would, and leaves it running. `command` runs a command line with no
//! window and a time limit, for scripts.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// What to open, and the options after it (usually none).
    Open(String, String),
    Command(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub name: String,
    pub run: Run,
}

/// Without line ends, which would start another line in the file.
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_string()
}

/// A path as typed or pasted, and the options after it: Explorer's "Copy as
/// path" puts quotes on it, and a shortcut's target has both.
fn target(s: &str) -> (String, String) {
    let s = one_line(s);
    if let Some((path, options)) = s.strip_prefix('"').and_then(|s| s.split_once('"')) {
        if !path.trim().is_empty() {
            return (path.trim().to_string(), options.trim().to_string());
        }
    }
    (s.trim_matches('"').trim().to_string(), String::new())
}

/// The options typed after the path, then those in their own box.
fn joined(a: &str, b: &str) -> String {
    format!("{} {}", a.trim(), b.trim()).trim().to_string()
}

impl MenuItem {
    pub fn empty() -> MenuItem {
        MenuItem { name: String::new(), run: Run::Open(String::new(), String::new()) }
    }

    /// A `[commands]` line; `None` if it isn't one.
    pub fn parse(key: &str, value: &str) -> Option<MenuItem> {
        let (name, rest) = value.split_once('|')?;
        let run = match key {
            "command" => Run::Command(rest.trim().to_string()),
            "open" => {
                let (what, options) = rest.split_once('|').unwrap_or((rest, ""));
                let (what, more) = target(what);
                Run::Open(what, joined(&more, options))
            }
            _ => return None,
        };
        let item = MenuItem { name: name.trim().chars().take(60).collect(), run };
        item.complete().then_some(item)
    }

    /// Whether it has a name and something to do.
    pub fn complete(&self) -> bool {
        let does = match &self.run {
            Run::Open(what, _) => target(what).0,
            Run::Command(line) => one_line(line),
        };
        !self.name.replace('|', " ").trim().is_empty() && !does.is_empty()
    }

    /// The line that [`MenuItem::parse`] reads back.
    pub fn line(&self) -> String {
        let name = one_line(&self.name.replace('|', " "));
        match &self.run {
            Run::Command(line) => format!("command = {name} | {}", one_line(line)),
            // No path has a `|`.
            Run::Open(what, options) => {
                let (what, more) = target(&what.replace('|', " "));
                match joined(&more, &one_line(options)) {
                    o if o.is_empty() => format!("open = {name} | {what}"),
                    o => format!("open = {name} | {what} | {o}"),
                }
            }
        }
    }

    /// What it opens or runs, for the settings window's list.
    pub fn does(&self) -> &str {
        match &self.run {
            Run::Open(what, _) => what,
            Run::Command(line) => line,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(m: &MenuItem) -> Option<MenuItem> {
        let line = m.line();
        let (k, v) = line.split_once('=').unwrap();
        MenuItem::parse(k.trim(), v.trim())
    }

    #[test]
    fn lines_round_trip() {
        for m in [
            MenuItem { name: "Backup".into(), run: Run::Open(r"C:\My Tools\backup.exe".into(), String::new()) },
            MenuItem {
                name: "Backup".into(),
                run: Run::Open(r"C:\Tools\backup.exe".into(), "--to \"D:\\x\" | more".into()),
            },
            MenuItem { name: "Lights off".into(), run: Run::Command("dir | sort".into()) },
        ] {
            assert_eq!(back(&m), Some(m));
        }
    }

    #[test]
    fn what_was_typed_is_tidied() {
        let m = MenuItem { name: " A|B\n".into(), run: Run::Open("\"C:\\a b\\c.exe\"\r\n".into(), String::new()) };
        assert_eq!(m.line(), r"open = A B | C:\a b\c.exe");
        let m =
            MenuItem { name: "A".into(), run: Run::Open("\"C:\\a b\\c.exe\" --flag \"x y\"".into(), "--more".into()) };
        assert_eq!(m.line(), r#"open = A | C:\a b\c.exe | --flag "x y" --more"#);
        assert_eq!(back(&m).unwrap().line(), m.line());
        assert!(!MenuItem::empty().complete());
        assert!(!MenuItem { name: "|".into(), run: Run::Command("x".into()) }.complete());
        assert_eq!(MenuItem::parse("open", "no bar"), None);
        assert_eq!(MenuItem::parse("open", "Name | \"\""), None);
        assert_eq!(MenuItem::parse("other", "a | b"), None);
    }
}
