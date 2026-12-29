//! Updating, the part that only decides: which version is newer, what a
//! release holds, whether a download is the published one, and where each
//! file of it goes. `win/update.rs` does the fetching and the swapping.

use crate::lang::Said;
use crate::zip;
use serde_json::Value;

/// Where releases are published. A changed version of NimbleBar with
/// releases of its own puts its own repository here.
pub const REPO: &str = "SoftFreedom/NimbleBar";

/// The programs an update swaps, in that order.
pub const PROGRAMS: [&str; 2] = ["nimblebar-guard.exe", "nimblebar.exe"];

/// At most one automatic check in this many seconds.
const DAY: u64 = 24 * 60 * 60;

/// `1.2.3`, with a `v` before it or not. Something after the numbers
/// (`-beta`) comes before the plain version of the same numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    numbers: [u32; 3],
    plain: bool,
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [a, b, c] = self.numbers;
        write!(f, "{a}.{b}.{c}")
    }
}

pub fn version(text: &str) -> Option<Version> {
    let t = text.trim();
    let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
    let (core, plain) = match t.find(['-', '+']) {
        Some(i) => (&t[..i], !t[i..].starts_with('-')),
        None => (t, true),
    };
    let mut numbers = [0; 3];
    let mut parts = core.split('.');
    for n in &mut numbers {
        let p = parts.next()?;
        // (`parse` alone would take "+1".)
        if !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = p.parse().ok()?;
    }
    parts.next().is_none().then_some(Version { numbers, plain })
}

/// A published release: its version and what to download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub zip: String,
    pub sums: String,
}

impl Release {
    pub fn zip_name(&self) -> String {
        format!("NimbleBar-{}.zip", self.version)
    }

    fn sums_name(&self) -> String {
        format!("NimbleBar-{}-SHA256.txt", self.version)
    }
}

/// The addresses downloads must start with.
pub fn downloads() -> String {
    format!("https://github.com/{REPO}/releases/download/")
}

/// Read GitHub's description of a release. Both files must be there, under
/// their exact names, at an address that starts with `downloads`.
pub fn release(json: &str, downloads: &str) -> Result<Release, Said> {
    let v: Value = serde_json::from_str(json).map_err(|_| said!("GitHub's answer couldn't be read"))?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let tag = text(&v, "tag_name");
    let version = version(&tag)
        .filter(|v| v.plain)
        .ok_or_else(|| said!("the latest release has a version NimbleBar can't read (`{tag}`)", tag = tag))?;
    let mut r = Release { version, zip: String::new(), sums: String::new() };
    let asset = |name: String| -> Result<String, Said> {
        let url = v
            .get("assets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|a| text(a, "name") == name)
            .map(|a| text(a, "browser_download_url"));
        let url = url.ok_or_else(|| said!("release {version} has no {name}", version = version, name = name))?;
        let inside = url
            .strip_prefix(downloads)
            .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_graphic()) && !rest.contains(".."));
        if inside {
            Ok(url)
        } else {
            Err(said!(
                "release {version} has {name} at an address NimbleBar doesn't download from",
                version = version,
                name = name
            ))
        }
    };
    (r.zip, r.sums) = (asset(r.zip_name())?, asset(r.sums_name())?);
    Ok(r)
}

/// `release` if it is newer than `current` (this program's own version).
pub fn newer(release: Release, current: &str) -> Option<Release> {
    // A version of its own that can't be read is never "older".
    version(current).filter(|c| release.version > *c).map(|_| release)
}

/// Whether the bar shows its button for `new`: only when the first or the
/// second number went up. A release that changes only the last number is
/// there for whoever looks, and disturbs nobody.
pub fn worth_a_button(new: &Version, current: &str) -> bool {
    version(current).is_some_and(|c| new.numbers[..2] > c.numbers[..2])
}

/// The checksum given for `name` in a list of `<64 hex digits>  <name>`
/// lines, in lower case. An error if there is none, or two.
pub fn checksum(list: &str, name: &str) -> Result<String, Said> {
    let mut found = None;
    for line in list.lines() {
        let Some((hash, file)) = line.trim().split_once(char::is_whitespace) else { continue };
        if file.trim_start().trim_start_matches('*') != name {
            continue;
        }
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(said!("the checksum for {name} isn't one", name = name));
        }
        if found.replace(hash.to_ascii_lowercase()).is_some() {
            return Err(said!("there are two checksums for {name}", name = name));
        }
    }
    found.ok_or_else(|| said!("there is no checksum for {name}", name = name))
}

/// What an update does with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// One of [`PROGRAMS`].
    Program,
    /// Documents and licences: replaced.
    Replace,
    /// Examples and scripts, which the user may have changed: written only
    /// where there is no such file.
    IfMissing,
}

/// A file of the new version: what is done with it, where it goes under
/// NimbleBar's folder, and what is in it.
pub struct File {
    pub place: Place,
    pub path: Vec<String>,
    pub data: Vec<u8>,
}

/// Everything to write from a release's zip. The whole zip is refused if a
/// name in it leaves its folder; files under `settings` and `data` are left
/// out, since an update never touches those.
pub fn unpack(archive: &[u8]) -> Result<Vec<File>, Said> {
    let mut files: Vec<File> = Vec::new();
    let entries = zip::entries(archive)?;
    let mut seen = std::collections::HashSet::new();
    // Every name first, so that nothing is unpacked from a zip that is refused.
    let mut wanted = Vec::new();
    for e in &entries {
        let parts = zip::safe_path(&e.name).filter(|p| p[0] == "NimbleBar").ok_or_else(|| {
            said!("the zip holds a file with a name NimbleBar doesn't accept ({name})", name = format!("{:?}", e.name))
        })?;
        // Windows takes A.txt and a.txt for the same file.
        if !seen.insert(e.name.trim_end_matches('/').to_lowercase()) {
            return Err(said!("the zip holds {name} twice", name = format!("{:?}", e.name)));
        }
        if !e.is_folder() {
            if let Some(place) = place(&parts[1..]) {
                wanted.push((e, place, parts));
            }
        }
    }
    for (e, place, parts) in wanted {
        files.push(File {
            place,
            path: parts[1..].iter().map(|p| p.to_string()).collect(),
            data: zip::read(archive, e)?,
        });
    }
    if let Some(p) = PROGRAMS.iter().find(|p| !files.iter().any(|f| f.place == Place::Program && f.path[0] == **p)) {
        return Err(said!("the zip has no {p}", p = p));
    }
    Ok(files)
}

/// `None`: not written.
fn place(path: &[&str]) -> Option<Place> {
    let top = path.first()?.to_lowercase();
    match (top.as_str(), path.len()) {
        (crate::files::SETTINGS_DIR | crate::files::DATA_DIR, _) => None,
        (p, 1) if PROGRAMS.contains(&p) => Some(Place::Program),
        ("docs" | "licenses", 2..) => Some(Place::Replace),
        ("readme.md" | "contributing.md" | "license", 1) => Some(Place::Replace),
        _ => Some(Place::IfMissing),
    }
}

/// Whether an automatic check is due. Times in seconds; `last` is `None`
/// when there never was one. A clock set back makes one due, not none ever.
pub fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|l| now < l || now - l >= DAY)
}

/// When the next one is, after one at `last`.
pub fn next(last: u64) -> u64 {
    last.saturating_add(DAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        version(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn versions() {
        assert!(v("v0.2.0") > v("0.1.9"));
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("1.2.3+build5"), v("1.2.3"));
        // A test version comes before the real one.
        assert!(v("1.0.0") > v("1.0.0-beta.2") && v("1.0.0-beta") > v("0.9.0"));
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1..3", "latest", "1.2.+3", "-1.2.3", "99999999999.0.0"] {
            assert_eq!(version(bad), None, "{bad}");
        }
    }

    #[test]
    fn small_versions_show_no_button() {
        let told = |new: &str, current: &str| worth_a_button(&v(new), current);
        assert!(told("0.2.0", "0.1.0") && told("0.2.3", "0.1.9") && told("1.0.0", "0.9.9"));
        assert!(
            !told("0.1.1", "0.1.0") && !told("0.1.30", "0.1.2") && !told("0.1.0", "0.1.0") && !told("0.1.9", "0.2.0")
        );
        assert!(!told("9.0.0", "not a version"));
    }

    const AT: &str = "https://github.com/SoftFreedom/NimbleBar/releases/download/";

    fn json(tag: &str, zip: &str, sums: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","name":"x","draft":false,"assets":[
            {{"name":"NimbleBar-0.2.0-Setup.exe","browser_download_url":"{AT}v0.2.0/NimbleBar-0.2.0-Setup.exe"}},
            {{"name":"NimbleBar-0.2.0-SHA256.txt","browser_download_url":"{sums}"}},
            {{"name":"NimbleBar-0.2.0.zip","browser_download_url":"{zip}"}}]}}"#
        )
    }

    #[test]
    fn a_release_as_github_describes_it() {
        assert_eq!(downloads(), AT);
        let (z, s) = (format!("{AT}v0.2.0/NimbleBar-0.2.0.zip"), format!("{AT}v0.2.0/NimbleBar-0.2.0-SHA256.txt"));
        let r = release(&json("v0.2.0", &z, &s), AT).unwrap();
        assert_eq!((&r.zip, &r.sums), (&z, &s));
        assert_eq!(newer(r.clone(), "0.1.0"), Some(r.clone()));
        assert_eq!(newer(r.clone(), "0.2.0"), None);
        assert_eq!(newer(r.clone(), "0.3.0"), None);
        assert_eq!(newer(r, "unknown"), None);
        // The files must carry the release's own version.
        assert!(release(&json("v0.3.0", &z, &s), AT).unwrap_err().contains("no NimbleBar-0.3.0.zip"));
        assert!(release(&json("nightly", &z, &s), AT).is_err());
        assert!(release("<html>", AT).is_err() && release("{}", AT).is_err());
    }

    #[test]
    fn a_download_from_anywhere_else_is_refused() {
        let s = format!("{AT}v0.2.0/NimbleBar-0.2.0-SHA256.txt");
        for z in [
            "http://github.com/SoftFreedom/NimbleBar/releases/download/v0.2.0/NimbleBar-0.2.0.zip",
            "https://github.com.example.org/SoftFreedom/NimbleBar/releases/download/v0.2.0/NimbleBar-0.2.0.zip",
            "https://github.com/Someone/NimbleBar/releases/download/v0.2.0/NimbleBar-0.2.0.zip",
            "https://github.com/SoftFreedom/NimbleBar/releases/download/../../../../Someone/x.zip",
            "",
        ] {
            let e = release(&json("v0.2.0", z, &s), AT).unwrap_err();
            assert!(e.contains("doesn't download from"), "{z}: {e}");
        }
    }

    #[test]
    fn checksums() {
        let (a, b) = ("a1".repeat(32), "B2".repeat(32));
        let list = format!("{a}  NimbleBar-0.2.0.zip\r\n{b} *nimblebar.exe\n\n# a note\n");
        assert_eq!(checksum(&list, "NimbleBar-0.2.0.zip").unwrap(), a);
        assert_eq!(checksum(&list, "nimblebar.exe").unwrap(), "b2".repeat(32));
        assert!(checksum(&list, "nimblebar-guard.exe").unwrap_err().contains("no checksum"));
        assert!(checksum(&format!("{list}{b}  NimbleBar-0.2.0.zip\n"), "NimbleBar-0.2.0.zip")
            .unwrap_err()
            .contains("two"));
        assert!(checksum("abc  x.zip", "x.zip").is_err());
        assert!(checksum(&format!("{}  x.zip", "zz".repeat(32)), "x.zip").is_err());
    }

    #[test]
    fn where_each_file_goes() {
        let z = zip::make(&[
            ("NimbleBar/", b""),
            ("NimbleBar/nimblebar.exe", b"bar"),
            ("NimbleBar/nimblebar-guard.exe", b"guard"),
            ("NimbleBar/README.md", b"readme"),
            ("NimbleBar/docs/smart-home.md", b"doc"),
            ("NimbleBar/battery-scripts/laptop.ps1", b"script"),
            ("NimbleBar/settings/icons/Put your icons here.txt", b"no"),
            ("NimbleBar/Data/ha-token.txt", b"no"),
        ]);
        let got: Vec<(String, Place)> = unpack(&z).unwrap().into_iter().map(|f| (f.path.join("/"), f.place)).collect();
        let want = [
            ("nimblebar.exe", Place::Program),
            ("nimblebar-guard.exe", Place::Program),
            ("README.md", Place::Replace),
            ("docs/smart-home.md", Place::Replace),
            ("battery-scripts/laptop.ps1", Place::IfMissing),
        ];
        assert_eq!(got, want.map(|(p, w)| (p.to_string(), w)));
    }

    #[test]
    fn a_zip_that_isnt_right_is_refused_whole() {
        let both: [(&str, &[u8]); 2] = [("NimbleBar/nimblebar.exe", b"a"), ("NimbleBar/nimblebar-guard.exe", b"b")];
        let with = |extra: &str| unpack(&zip::make(&[both[0], both[1], (extra, b"x")])).err();
        assert_eq!(with("NimbleBar/docs/new.md"), None);
        for bad in [
            "NimbleBar/../../evil.exe",
            "evil.exe",
            "Other/evil.exe",
            "NimbleBar/docs\\..\\..\\evil.exe",
            "NimbleBar/nimblebar.exe:x",
        ] {
            assert!(with(bad).unwrap().contains("doesn't accept"), "{bad}");
        }
        assert!(with("NimbleBar/NIMBLEBAR.EXE").unwrap().contains("twice"));
        assert!(unpack(&zip::make(&both[..1])).err().unwrap().contains("no nimblebar-guard.exe"));
    }

    #[test]
    fn once_a_day() {
        assert!(due(None, 5));
        assert!(!due(Some(1000), 1000) && !due(Some(1000), 1000 + DAY - 1));
        assert!(due(Some(1000), 1000 + DAY) && due(Some(1000), 999));
        assert_eq!(next(1000), 1000 + DAY);
    }
}
