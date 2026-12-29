//! How app windows share buttons: windows of the same app
//! share one button by default, the user can turn that off, make exceptions
//! per app, and put different apps into one button of their own.
//!
//! In `nimblebar.ini`: `group_windows = 1` under `[general]`, and a
//! `[grouping]` section with any number of `never = notepad.exe`,
//! `always = explorer.exe` and `custom = chrome.exe, firefox.exe` lines.
//! Apps are named by exe file name, case ignored.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grouping {
    /// Windows of the same app share a button unless listed in `never`.
    pub by_default: bool,
    /// Always one button per window.
    pub never: Vec<String>,
    /// Always grouped, even when `by_default` is off.
    pub always: Vec<String>,
    /// Each list of exe names shares one button.
    pub custom: Vec<Vec<String>>,
}

impl Default for Grouping {
    fn default() -> Self {
        Grouping { by_default: true, never: Vec::new(), always: Vec::new(), custom: Vec::new() }
    }
}

/// `C:\Program Files\App\App.EXE` → `app.exe`.
pub fn exe_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// Split `a.exe, b.exe` into lower-case names, dropping blanks.
pub fn split_list(v: &str) -> Vec<String> {
    v.split([',', ';']).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect()
}

impl Grouping {
    /// The key of the button a window goes on. `app_key` is the app's own
    /// identity (AUMID or exe path), `exe` its exe path, `hwnd` the window.
    pub fn key(&self, app_key: &str, exe: &str, hwnd: isize) -> String {
        let name = exe_name(exe);
        if !name.is_empty() {
            if let Some(i) = self.custom.iter().position(|g| g.contains(&name)) {
                return format!("group:{}", self.custom[i].join(","));
            }
        }
        let listed = |l: &Vec<String>| !name.is_empty() && l.contains(&name);
        let grouped = if listed(&self.never) {
            false
        } else if listed(&self.always) {
            true
        } else {
            self.by_default
        };
        if grouped {
            app_key.to_string()
        } else {
            format!("{app_key}#{hwnd:x}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let mut g = Grouping::default();
        assert_eq!(g.key("c:\\a\\chrome.exe", "c:\\a\\Chrome.exe", 0x10), "c:\\a\\chrome.exe");
        g.never = vec!["notepad.exe".into()];
        assert_eq!(g.key("np", "C:\\Windows\\notepad.exe", 0x1f), "np#1f");
        g.by_default = false;
        assert_eq!(g.key("ch", "chrome.exe", 0x2), "ch#2");
        g.always = vec!["chrome.exe".into()];
        assert_eq!(g.key("ch", "C:/x/chrome.exe", 0x2), "ch");
        g.custom = vec![split_list("Chrome.exe, firefox.exe")];
        assert_eq!(g.key("ff", "c:\\ff\\firefox.exe", 0x3), "group:chrome.exe,firefox.exe");
        assert_eq!(g.key("ch", "chrome.exe", 0x4), "group:chrome.exe,firefox.exe");
    }
}
