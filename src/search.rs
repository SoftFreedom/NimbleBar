//! The Start menu's search: installed apps and Windows
//! Settings pages only, no files and no web. Pure ranking, tested anywhere;
//! `win::start` fills in the apps and draws the menu.

use crate::lang::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    App,
    Setting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// What to open: `shell:AppsFolder\<id>` for an app, an `ms-settings:`
    /// address for a Settings page.
    pub target: String,
    /// Extra words a Settings page is found by.
    pub keywords: String,
}

/// How well `query` matches: higher is better, `None` is no match. Every
/// word of the query has to match the start of a word in the name (or, for
/// Settings pages, a keyword). A name that starts with the query ranks
/// first, then whole-word matches, then a run of word initials ("vsc" for
/// Visual Studio Code).
pub fn score(query: &str, e: &Entry) -> Option<u32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let name = e.name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let keys: Vec<String> = e.keywords.split(',').map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
    let mut s = 0u32;
    if name == q {
        s += 1000;
    } else if name.starts_with(&q) {
        s += 600;
    }
    let qwords: Vec<&str> = q.split_whitespace().collect();
    let word_hit = |w: &str| {
        words.iter().any(|x| x.starts_with(w)) || keys.iter().any(|k| k.split_whitespace().any(|kw| kw.starts_with(w)))
    };
    if qwords.iter().all(|w| word_hit(w)) {
        s += 300;
        // Matches in the name itself beat keyword-only matches.
        if qwords.iter().all(|w| words.iter().any(|x| x.starts_with(w))) {
            s += 100;
        }
    } else {
        let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
        let compact: String = q.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() >= 2 && initials.starts_with(&compact) {
            s += 200;
        } else if name.contains(&q) || (!q.is_ascii() && keys.iter().any(|k| k.contains(&q))) {
            // Not every language puts spaces between words.
            s += 50;
        } else {
            return None;
        }
    }
    if e.kind == Kind::App {
        s += 20;
    }
    // Shorter names first among equals.
    Some(s * 100 + 99u32.saturating_sub(name.len().min(99) as u32))
}

/// The matches for `query`, best first, at most `limit`. An empty query
/// lists the apps alphabetically.
pub fn find<'a>(query: &str, entries: &'a [Entry], limit: usize) -> Vec<&'a Entry> {
    if query.trim().is_empty() {
        let mut apps: Vec<&Entry> = entries.iter().filter(|e| e.kind == Kind::App).collect();
        apps.sort_by_key(|e| e.name.to_lowercase());
        apps.truncate(limit);
        return apps;
    }
    let mut hits: Vec<(u32, &Entry)> = entries.iter().filter_map(|e| score(query, e).map(|s| (s, e))).collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    hits.into_iter().take(limit).map(|(_, e)| e).collect()
}

/// Windows Settings pages people look for, as `ms-settings:` addresses.
pub const SETTINGS: &[(&str, &str, &str)] = &[
    (
        n!("Display~the screen, a page of Windows' settings"),
        "ms-settings:display",
        n!("screen, resolution, scale, brightness, monitor, hdr, night light"),
    ),
    (n!("Night light"), "ms-settings:nightlight", n!("blue light, warm, colour temperature")),
    (n!("Sound"), "ms-settings:sound", n!("audio, volume, speakers, output, input, microphone")),
    (n!("Volume mixer"), "ms-settings:apps-volume", n!("app volume, audio")),
    (n!("Sound devices"), "ms-settings:sound-devices", n!("speakers, headphones, microphone")),
    (n!("Notifications"), "ms-settings:notifications", n!("do not disturb, focus, alerts")),
    (n!("Focus"), "ms-settings:focus", n!("do not disturb, focus assist")),
    (n!("Power & battery"), "ms-settings:powersleep", n!("sleep, power plan, screen off, battery")),
    (n!("Storage"), "ms-settings:storagesense", n!("disk, space, cleanup, drives")),
    (n!("Clipboard"), "ms-settings:clipboard", n!("copy, paste, history")),
    (n!("Multitasking"), "ms-settings:multitasking", n!("snap, virtual desktops, alt tab")),
    (n!("About"), "ms-settings:about", n!("pc name, system info, specs, version, rename")),
    (n!("Bluetooth & devices"), "ms-settings:bluetooth", n!("pair, devices, airpods, headphones")),
    (n!("Printers & scanners"), "ms-settings:printers", n!("printer, scanner, print")),
    (n!("Mouse"), "ms-settings:mousetouchpad", n!("pointer, scroll, cursor speed, buttons")),
    (n!("Touchpad"), "ms-settings:devices-touchpad", n!("gestures, trackpad")),
    (n!("Pen & Windows Ink"), "ms-settings:pen", "stylus"),
    (n!("AutoPlay"), "ms-settings:autoplay", n!("usb, removable")),
    (n!("USB"), "ms-settings:usb", n!("usb devices")),
    (n!("Network & internet"), "ms-settings:network-status", n!("internet, connection, network")),
    (n!("Wi-Fi"), "ms-settings:network-wifi", n!("wireless, wifi, networks")),
    (n!("Ethernet"), "ms-settings:network-ethernet", n!("wired, lan")),
    (n!("VPN"), "ms-settings:network-vpn", "vpn"),
    (n!("Proxy"), "ms-settings:network-proxy", "proxy"),
    (n!("Mobile hotspot"), "ms-settings:network-mobilehotspot", n!("hotspot, share internet")),
    (n!("Airplane mode"), "ms-settings:network-airplanemode", n!("flight mode")),
    (n!("Personalization"), "ms-settings:personalization", n!("wallpaper, colours, themes")),
    (n!("Background"), "ms-settings:personalization-background", n!("wallpaper, desktop picture")),
    (n!("Colors"), "ms-settings:colors", n!("dark mode, light mode, accent colour, theme")),
    (n!("Themes"), "ms-settings:themes", n!("theme, cursor")),
    (n!("Lock screen"), "ms-settings:lockscreen", n!("lock screen")),
    (n!("Start"), "ms-settings:personalization-start", n!("start menu")),
    (n!("Taskbar"), "ms-settings:taskbar", n!("taskbar, tray")),
    (n!("Fonts"), "ms-settings:fonts", "font"),
    (n!("Installed apps"), "ms-settings:appsfeatures", n!("uninstall, programs, apps, remove")),
    (n!("Default apps"), "ms-settings:defaultapps", n!("default browser, open with, file types")),
    (n!("Startup apps"), "ms-settings:startupapps", n!("startup, run at login, boot")),
    (n!("Optional features"), "ms-settings:optionalfeatures", "features"),
    (n!("Accounts"), "ms-settings:yourinfo", n!("account, profile, microsoft account")),
    (n!("Sign-in options"), "ms-settings:signinoptions", n!("password, pin, windows hello, fingerprint, face")),
    (n!("Email & accounts"), "ms-settings:emailandaccounts", "email"),
    (n!("Date & time"), "ms-settings:dateandtime", n!("clock, time zone, date")),
    (n!("Language & region"), "ms-settings:regionlanguage", n!("language, region, format")),
    (n!("Typing"), "ms-settings:typing", n!("keyboard, autocorrect, spell")),
    (n!("Gaming"), "ms-settings:gaming-gamebar", n!("game bar, xbox")),
    (n!("Game Mode"), "ms-settings:gaming-gamemode", n!("game mode, performance")),
    (n!("Captures"), "ms-settings:gaming-gamedvr", n!("recording, screenshots")),
    (n!("Accessibility"), "ms-settings:easeofaccess", n!("ease of access")),
    (n!("Text size"), "ms-settings:easeofaccess-display", n!("bigger text, font size")),
    (n!("Mouse pointer"), "ms-settings:easeofaccess-mousepointer", n!("cursor size, pointer colour")),
    (n!("Narrator"), "ms-settings:easeofaccess-narrator", n!("screen reader")),
    (n!("Magnifier"), "ms-settings:easeofaccess-magnifier", "zoom"),
    (n!("Privacy & security"), "ms-settings:privacy", n!("privacy, permissions")),
    (n!("Camera privacy"), "ms-settings:privacy-webcam", n!("webcam, camera access")),
    (n!("Microphone privacy"), "ms-settings:privacy-microphone", n!("mic access")),
    (n!("Location"), "ms-settings:privacy-location", n!("gps, location")),
    (n!("Windows Security"), "ms-settings:windowsdefender", n!("antivirus, defender, firewall, virus")),
    (n!("Windows Update"), "ms-settings:windowsupdate", n!("updates, patch, upgrade")),
    (n!("Recovery"), "ms-settings:recovery", n!("reset, restore, advanced startup")),
    (n!("Activation"), "ms-settings:activation", n!("license, product key")),
    (n!("For developers"), "ms-settings:developers", n!("developer mode, sudo")),
    (n!("Remote Desktop"), "ms-settings:remotedesktop", n!("rdp, remote")),
    (n!("Graphics"), "ms-settings:display-advancedgraphics", n!("gpu, graphics preference")),
    (n!("Troubleshoot"), "ms-settings:troubleshoot", n!("troubleshooters, fix")),
];

/// What a page is found by: in another language, the English as well.
fn words(name: &'static str, keys: &'static str) -> String {
    if tr(keys) == keys {
        keys.to_string()
    } else {
        format!("{},{name},{keys}", tr(keys))
    }
}

pub fn settings_entries() -> Vec<Entry> {
    SETTINGS
        .iter()
        .map(|(n, t, k)| Entry {
            name: tr(n).to_string(),
            kind: Kind::Setting,
            target: t.to_string(),
            keywords: words(n, k),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(n: &str) -> Entry {
        Entry { name: n.into(), kind: Kind::App, target: format!("shell:AppsFolder\\{n}"), keywords: String::new() }
    }

    #[test]
    fn ranking() {
        let mut all =
            vec![app("Visual Studio Code"), app("Discord"), app("Steam"), app("Sticky Notes"), app("Spotify")];
        all.extend(settings_entries());
        let names = |q: &str| find(q, &all, 5).iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("st")[0], "Steam");
        assert_eq!(names("vsc")[0], "Visual Studio Code");
        assert_eq!(names("code")[0], "Visual Studio Code");
        assert_eq!(names("dark mode")[0], "Colors");
        assert_eq!(names("bluetooth")[0], "Bluetooth & devices");
        assert!(names("zzzz").is_empty());
        assert_eq!(names("")[0], "Discord");
        assert!(find("", &all, 50).iter().all(|e| e.kind == Kind::App));
    }

    #[test]
    fn settings_are_well_formed() {
        for (n, t, _) in SETTINGS {
            assert!(t.starts_with("ms-settings:"), "{n}");
        }
    }
}
