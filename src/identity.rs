//! Which app a window or pin is, and how to start another window of it.
//!
//! An app is its AppUserModelID (AUMID). Chrome and Brave give each profile
//! its own: the main profile is `Chrome`, the others `Chrome.UserData.Profile8`
//! and so on, all from the same `chrome.exe`. Each window also carries
//! relaunch details: the command that opens another window like it
//! (`chrome.exe --profile-directory="Profile 8"`), a name (`Alex (Work) - Chrome`)
//! and an icon (the profile's `Google Profile.ico`, Chrome with the profile
//! picture in the corner). The native taskbar pins and launches from these,
//! and so does NimbleBar.

/// A pin's identity: the AUMID its shortcut carries, and the exe it starts
/// (lower case).
#[derive(Clone, Copy, Debug)]
pub struct PinId<'a> {
    pub aumid: Option<&'a str>,
    pub target: Option<&'a str>,
}

/// A running app's identity: its AUMID and exe path (lower case).
#[derive(Clone, Copy, Debug)]
pub struct AppId<'a> {
    pub aumid: Option<&'a str>,
    pub exe: &'a str,
}

/// Which running app (an index into `apps`) each pin stands for, if any.
///
/// A pin with an AUMID takes only the app with that AUMID, so a Chrome pin for
/// the main profile never takes another profile's windows. A pin with none (a
/// bare exe path) takes an app with that exe, preferring one with no AUMID of
/// its own. No app goes to two pins, and pins with an AUMID choose first.
pub fn claim(pins: &[PinId], apps: &[AppId]) -> Vec<Option<usize>> {
    let mut used = vec![false; apps.len()];
    let mut out = vec![None; pins.len()];
    for (pi, p) in pins.iter().enumerate() {
        let Some(want) = p.aumid else { continue };
        let hit = (0..apps.len()).find(|&a| !used[a] && apps[a].aumid.is_some_and(|x| x.eq_ignore_ascii_case(want)));
        if let Some(a) = hit {
            used[a] = true;
            out[pi] = Some(a);
        }
    }
    for (pi, p) in pins.iter().enumerate() {
        let (None, Some(target)) = (p.aumid, p.target) else { continue };
        let fits = |a: usize| !used[a] && apps[a].exe.eq_ignore_ascii_case(target);
        let hit = (0..apps.len())
            .find(|&a| fits(a) && apps[a].aumid.is_none())
            .or_else(|| (0..apps.len()).find(|&a| fits(a)));
        if let Some(a) = hit {
            used[a] = true;
            out[pi] = Some(a);
        }
    }
    out
}

/// `"C:\x y\app.exe" --a "b c"` → (`C:\x y\app.exe`, `--a "b c"`). Some
/// programs give their path without the quotes it needs, or with forward
/// slashes: a whole path then ends at the first program's extension.
pub fn split_command(cmd: &str) -> (String, String) {
    let c = cmd.trim();
    let whole = |p: &str| p.get(1..3).is_some_and(|s| s == ":\\" || s == ":/");
    let slashes = |p: &str| if whole(p) { p.replace('/', "\\") } else { p.to_string() };
    if let Some(rest) = c.strip_prefix('"') {
        return match rest.find('"') {
            Some(i) => (slashes(&rest[..i]), rest[i + 1..].trim().to_string()),
            None => (slashes(rest), String::new()),
        };
    }
    if whole(c) || c.starts_with("\\\\") {
        // The same length as `c`, whatever the letters.
        let low = c.to_ascii_lowercase();
        let ends = [".exe", ".com", ".bat", ".cmd", ".lnk"]
            .iter()
            .flat_map(|e| low.match_indices(e).map(|(i, e)| i + e.len()));
        if let Some(end) = ends.filter(|&e| low[e..].chars().next().is_none_or(char::is_whitespace)).min() {
            return (slashes(&c[..end]), c[end..].trim().to_string());
        }
    }
    match c.find(char::is_whitespace) {
        Some(i) => (c[..i].to_string(), c[i..].trim().to_string()),
        None => (c.to_string(), String::new()),
    }
}

/// `C:\p\Google Profile.ico,0` → (`C:\p\Google Profile.ico`, 0). A leading
/// `@` (an indirect resource) and quotes are dropped.
pub fn split_icon_resource(resource: &str) -> (String, i32) {
    let (path, index) = match resource.rsplit_once(',') {
        Some((p, i)) if i.trim().parse::<i32>().is_ok() => (p, i.trim().parse().unwrap_or(0)),
        _ => (resource, 0),
    };
    (path.trim().trim_start_matches('@').trim_matches('"').to_string(), index)
}

/// The file name for a pin's shortcut: the app's display name with the
/// characters Windows forbids in file names replaced, else `fallback` (an
/// indirect `@dll,-id` name is not a usable file name).
pub fn link_file_name(name: &str, fallback: &str) -> String {
    let clean = |s: &str| {
        let s: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        s.trim().trim_end_matches(['.', ' ']).to_string()
    };
    let mut n = if name.trim_start().starts_with('@') { String::new() } else { clean(name) };
    if n.is_empty() {
        n = clean(fallback);
    }
    if n.is_empty() {
        n = "app".into();
    }
    format!("{n}.lnk")
}

/// The ids Windows may keep an app under (its name in the Apps folder, its
/// recent files), best first: the one the app names, then the one Windows
/// makes from the program's path, in which some folders are written as
/// their id. `folders` pairs those ids with this PC's paths.
pub fn app_ids(own: Option<&str>, exe: &str, folders: &[(&str, String)]) -> Vec<String> {
    let mut ids: Vec<String> = own.filter(|a| !a.is_empty()).map(str::to_string).into_iter().collect();
    if exe.is_empty() {
        return ids;
    }
    if exe.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")) {
        ids.push("Microsoft.Windows.Explorer".into());
    }
    let inside = |dir: &str| {
        let rest = exe.get(dir.len()..)?;
        (!dir.is_empty() && exe[..dir.len()].eq_ignore_ascii_case(dir) && rest.starts_with('\\')).then_some(rest)
    };
    // The longest: System32 is inside Windows.
    let best = folders.iter().filter_map(|(id, dir)| inside(dir).map(|rest| (dir.len(), format!("{id}{rest}")))).max();
    ids.extend(best.map(|(_, id)| id));
    ids.push(exe.to_string());
    ids
}

/// An app's name to show, from what it's known by: a shortcut or exe path,
/// or the id of an app from the Store.
pub fn title(known_by: &str) -> String {
    let s = known_by.trim();
    let s = s
        .get(..16)
        .filter(|p| p.eq_ignore_ascii_case("shell:appsfolder"))
        .map_or(s, |_| s[16..].trim_start_matches('\\'));
    let s = if let Some((family, _)) = s.split_once('!').filter(|_| !s.contains(['\\', '/'])) {
        // `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`
        let name = family.split('_').next().unwrap_or(family);
        name.rsplit('.').next().unwrap_or(name)
    } else {
        let file = s.rsplit(['\\', '/']).next().unwrap_or(s);
        match file.rsplit_once('.') {
            Some((stem, ext)) if ["lnk", "exe", "url", "appref-ms"].iter().any(|e| ext.eq_ignore_ascii_case(e)) => stem,
            _ => file,
        }
    };
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = "c:\\program files\\google\\chrome\\application\\chrome.exe";

    fn app(aumid: Option<&'static str>, exe: &'static str) -> AppId<'static> {
        AppId { aumid, exe }
    }

    #[test]
    fn a_pin_with_an_id_takes_only_that_profile() {
        // Another profile was seen first; the main pin must not take it.
        let apps = [app(Some("Chrome.UserData.Profile8"), CHROME), app(Some("Chrome"), CHROME)];
        let pins = [PinId { aumid: Some("chrome"), target: Some(CHROME) }];
        assert_eq!(claim(&pins, &apps), [Some(1)]);
        // Main profile not running: the pin stays dark rather than borrow one.
        assert_eq!(claim(&pins, &apps[..1]), [None]);
    }

    #[test]
    fn a_bare_exe_pin_prefers_an_app_without_an_id_and_never_shares() {
        let apps = [app(Some("Chrome.UserData.Profile8"), CHROME), app(None, CHROME), app(Some("Chrome"), CHROME)];
        let bare = PinId { aumid: None, target: Some(CHROME) };
        assert_eq!(claim(&[bare], &apps), [Some(1)]);
        // An exe pin for an app that labels its windows still finds them.
        assert_eq!(claim(&[bare], &[app(Some("com.example.files"), CHROME)]), [Some(0)]);
        // The id pin chooses first even when listed second.
        let main = PinId { aumid: Some("Chrome"), target: Some(CHROME) };
        assert_eq!(claim(&[bare, main], &[app(Some("Chrome"), CHROME)]), [None, Some(0)]);
        assert_eq!(claim(&[bare, bare], &apps), [Some(1), Some(0)]);
    }

    #[test]
    fn ids_windows_makes_from_a_path() {
        let folders = [
            ("{WIN}", "C:\\Windows".to_string()),
            ("{SYS}", "C:\\Windows\\System32".to_string()),
            ("{PF}", String::new()),
        ];
        assert_eq!(
            app_ids(None, "c:\\windows\\system32\\a.exe", &folders),
            ["{SYS}\\a.exe", "c:\\windows\\system32\\a.exe"]
        );
        assert_eq!(app_ids(Some("My.App"), "d:\\a.exe", &folders), ["My.App", "d:\\a.exe"]);
        assert_eq!(
            app_ids(None, "C:\\Windows\\explorer.exe", &folders)[..2],
            ["Microsoft.Windows.Explorer", "{WIN}\\explorer.exe"]
        );
        assert_eq!(app_ids(None, "c:\\windowsapps\\a.exe", &folders), ["c:\\windowsapps\\a.exe"]);
        assert!(app_ids(None, "", &folders).is_empty());
    }

    #[test]
    fn titles() {
        assert_eq!(title("C:\\Pins\\Google Chrome.lnk"), "Google Chrome");
        assert_eq!(title(CHROME), "Chrome");
        assert_eq!(title("notepad.exe"), "Notepad");
        assert_eq!(title("shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "WindowsCalculator");
        assert_eq!(title("C:\\Oh! Games\\play.exe"), "Play");
        assert_eq!(title("Node 1.2"), "Node 1.2");
        assert_eq!(title(""), "");
    }

    #[test]
    fn commands_split_into_program_and_arguments() {
        let (f, p) = split_command(
            "\"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe\" --profile-directory=\"Profile 8\"",
        );
        assert_eq!(f, "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe");
        assert_eq!(p, "--profile-directory=\"Profile 8\"");
        assert_eq!(split_command("notepad.exe  a.txt"), ("notepad.exe".into(), "a.txt".into()));
        assert_eq!(split_command("  \"C:\\a b\\x.exe\"  "), ("C:\\a b\\x.exe".into(), String::new()));
        assert_eq!(split_command("x.exe"), ("x.exe".into(), String::new()));
        // No quotes round a path with spaces.
        assert_eq!(
            split_command("C:/Some Games/Client/Client.exe --launch=a b.exe"),
            ("C:\\Some Games\\Client\\Client.exe".into(), "--launch=a b.exe".into())
        );
        assert_eq!(
            split_command("C:\\Program Files\\A.exeter\\a.EXE"),
            ("C:\\Program Files\\A.exeter\\a.EXE".into(), String::new())
        );
        assert_eq!(
            split_command("\\\\server\\my share\\a.exe /x"),
            ("\\\\server\\my share\\a.exe".into(), "/x".into())
        );
        assert_eq!(split_command("C:\\Tools\\run now"), ("C:\\Tools\\run".into(), "now".into()));
        assert_eq!(split_command("cmd /c a.exe"), ("cmd".into(), "/c a.exe".into()));
    }

    #[test]
    fn icon_resources_split_into_path_and_index() {
        let (p, i) = split_icon_resource("C:\\U\\Chrome\\User Data\\Profile 8\\Google Profile.ico,0");
        assert_eq!((p.as_str(), i), ("C:\\U\\Chrome\\User Data\\Profile 8\\Google Profile.ico", 0));
        assert_eq!(split_icon_resource("@\"C:\\a,b\\x.dll\",-12"), ("C:\\a,b\\x.dll".into(), -12));
        assert_eq!(split_icon_resource("C:\\a,b\\x.ico"), ("C:\\a,b\\x.ico".into(), 0));
    }

    #[test]
    fn link_names_are_safe_file_names() {
        assert_eq!(link_file_name("Alex (Work) - Chrome", "Chrome"), "Alex (Work) - Chrome.lnk");
        assert_eq!(link_file_name("a/b: c?", "x"), "a_b_ c_.lnk");
        assert_eq!(link_file_name("@shell32.dll,-1", "Vendor.App.Work"), "Vendor.App.Work.lnk");
        assert_eq!(link_file_name("", ""), "app.lnk");
        assert_eq!(link_file_name("end. ", "x"), "end.lnk");
    }
}
