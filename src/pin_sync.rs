//! Keeping NimbleBar's pins in step with Windows' own:
//! "Pin to taskbar" in Explorer, the Start menu or an installer writes a
//! shortcut into Windows' `User Pinned\TaskBar` folder, which NimbleBar
//! watches. A new shortcut there becomes a pin at the end of the bar,
//! unless the app is pinned already; one that goes away takes its pin with
//! it, but only a pin that came from there. This part is pure; `win`
//! watches the folder and reads the shortcuts.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePin {
    /// The shortcut's path, which becomes the pin's spec.
    pub path: String,
    /// Lower-case target exe, and AppUserModelID, when the shortcut has them.
    pub target: Option<String>,
    pub aumid: Option<String>,
}

/// One of NimbleBar's own pins, as resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ours {
    pub spec: String,
    pub target: Option<String>,
    pub aumid: Option<String>,
}

fn same_app(n: &NativePin, o: &Ours) -> bool {
    o.spec.eq_ignore_ascii_case(&n.path)
        || matches!((&n.target, &o.target), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
        || matches!((&n.aumid, &o.aumid), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
}

/// Pins to add and to take away, given the shortcuts seen last time
/// (`known`, paths) and now.
pub fn diff(known: &[String], now: &[NativePin], ours: &[Ours]) -> (Vec<String>, Vec<String>) {
    let seen = |p: &str| known.iter().any(|k| k.eq_ignore_ascii_case(p));
    let mut add: Vec<String> = Vec::new();
    for n in now.iter().filter(|n| !seen(&n.path)) {
        if !ours.iter().any(|o| same_app(n, o)) && !add.iter().any(|a| a.eq_ignore_ascii_case(&n.path)) {
            add.push(n.path.clone());
        }
    }
    let remove = known
        .iter()
        .filter(|k| !now.iter().any(|n| n.path.eq_ignore_ascii_case(k)))
        .filter_map(|k| ours.iter().find(|o| o.spec.eq_ignore_ascii_case(k)).map(|o| o.spec.clone()))
        .collect();
    (add, remove)
}

/// Every Windows pin not already pinned here (the settings window's
/// one-time import).
pub fn import(now: &[NativePin], ours: &[Ours]) -> Vec<String> {
    diff(&[], now, ours).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(path: &str, target: Option<&str>, aumid: Option<&str>) -> NativePin {
        NativePin { path: path.into(), target: target.map(Into::into), aumid: aumid.map(Into::into) }
    }

    fn o(spec: &str, target: Option<&str>, aumid: Option<&str>) -> Ours {
        Ours { spec: spec.into(), target: target.map(Into::into), aumid: aumid.map(Into::into) }
    }

    #[test]
    fn new_pins_added_unless_already_there() {
        let known = vec![r"C:\TB\Steam.lnk".to_string()];
        let now = vec![
            n(r"C:\TB\Steam.lnk", Some(r"c:\steam\steam.exe"), None),
            n(r"C:\TB\Discord.lnk", Some(r"c:\discord\update.exe"), Some("com.squirrel.Discord.Discord")),
            n(r"C:\TB\Code.lnk", Some(r"c:\code\code.exe"), None),
        ];
        let ours = vec![o(r"C:\NimbleBar\pins\VS Code.lnk", Some(r"C:\Code\Code.exe"), None)];
        let (add, remove) = diff(&known, &now, &ours);
        assert_eq!(add, vec![r"C:\TB\Discord.lnk".to_string()]);
        assert!(remove.is_empty());
    }

    #[test]
    fn unpinning_in_windows_removes_only_what_came_from_there() {
        let known = vec![r"C:\TB\Steam.lnk".to_string(), r"C:\TB\Code.lnk".to_string()];
        let now = vec![];
        let ours = vec![o(r"c:\tb\steam.lnk", None, None), o(r"C:\Code\Code.exe", Some(r"c:\code\code.exe"), None)];
        let (add, remove) = diff(&known, &now, &ours);
        assert!(add.is_empty());
        assert_eq!(remove, vec![r"c:\tb\steam.lnk".to_string()]);
    }

    #[test]
    fn import_skips_duplicates() {
        let now = vec![n(r"C:\TB\A.lnk", None, Some("App.A")), n(r"C:\TB\B.lnk", None, None)];
        let ours = vec![o("shell:AppsFolder\\App.A", None, Some("app.a"))];
        assert_eq!(import(&now, &ours), vec![r"C:\TB\B.lnk".to_string()]);
    }
}
