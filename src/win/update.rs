//! Checking for a new version and putting it in place.
//!
//! Nothing here runs by itself. [`look`] and [`fetch`] are the settings
//! window's buttons; [`daily`] is called on the clock's tick and does nothing unless the
//! automatic check is on, and then at most once a day. An automatic check
//! only reports: installing is always the user's click.
//!
//! An update never leaves NimbleBar without its programs. Everything is
//! downloaded, checked and tried first, in a folder of its own. Then each
//! running program is renamed away (Windows allows that, not overwriting)
//! and the new one takes its name; if any step fails, the old ones get their
//! names back. They are deleted by [`finish`], once the new version has
//! started. `settings` and `data` are not touched, but for the time of the
//! last automatic check.

use super::util::{data_dir, exe_dir, post_box, wide, LOG, WM_APP_RUN};
use super::winhttp;
use crate::files::write_atomic;
use crate::lang::Said;
use crate::update::{self, Place, Release, PROGRAMS};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Registry::*;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Beside the programs while an update is under way: `new` holds what was
/// downloaded, `previous` the programs it replaced.
const FOLDER: &str = "nimblebar-update";
const LAST_CHECK: &str = "nimblebar-update-check.txt";
/// What a new program answers to `--self-check <its version>`.
const WORKS: i32 = 42;

const LIMIT: Duration = Duration::from_secs(20);
const MOST_TEXT: usize = 4 * 1024 * 1024;
const MOST_ZIP: usize = 64 * 1024 * 1024;

/// One check or install at a time.
static BUSY: AtomicBool = AtomicBool::new(false);

struct Busy;

impl Busy {
    fn take() -> Option<Busy> {
        (!BUSY.swap(true, Ordering::AcqRel)).then_some(Busy)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

fn log(line: String) {
    if let Some(l) = LOG.get() {
        l.info(format!("update: {line}"));
    }
}

fn worker(run: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("update".into()).stack_size(512 * 1024).spawn(run);
}

/// Where releases come from. Only the tests have another than GitHub.
struct Source {
    latest: String,
    downloads: String,
    get: Get,
}

type Get = fn(&str, &mut dyn FnMut(usize), usize) -> Result<winhttp::Answer, Said>;

impl Source {
    fn github() -> Source {
        Source {
            latest: format!("https://api.github.com/repos/{}/releases/latest", update::REPO),
            downloads: update::downloads(),
            get: |url, progress, most| {
                winhttp::get(url, "application/vnd.github+json, application/octet-stream;q=0.9", LIMIT, most, progress)
            },
        }
    }

    fn fetch(&self, url: &str, most: usize, progress: &mut dyn FnMut(usize)) -> Result<Vec<u8>, Said> {
        let a = (self.get)(url, progress, most)?;
        match a.status {
            200 => Ok(a.body),
            404 if url == self.latest => Err(said!("No version has been published yet")),
            403 | 429 => Err(said!("GitHub takes no more questions from this address for now. Try again in an hour")),
            s => Err(said!("GitHub answered with an error (HTTP {s})", s = s)),
        }
    }

    /// The published version, if it is newer than `current`.
    fn newer(&self, current: &str) -> Result<Option<Release>, Said> {
        let json = self.fetch(&self.latest, MOST_TEXT, &mut |_| ())?;
        Ok(update::newer(update::release(&String::from_utf8_lossy(&json), &self.downloads)?, current))
    }
}

/// Look for a newer version, now. `done` runs on a worker thread: `None`
/// means this is the newest. Nothing happens if a check or an install is
/// already under way (`false`).
fn check(done: impl FnOnce(Result<Option<Release>, Said>) + Send + 'static) -> bool {
    let Some(busy) = Busy::take() else { return false };
    worker(move || {
        let r = Source::github().newer(CURRENT);
        log(match &r {
            Ok(Some(r)) => format!("{} is out; this is {CURRENT}", r.version),
            Ok(None) => format!("this is the newest version ({CURRENT})"),
            Err(e) => format!("couldn't check: {e}"),
        });
        drop(busy);
        done(r);
    });
    true
}

/// When the next automatic check may be, in seconds; 0 until the time of
/// the last one has been read.
static NEXT: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The clock ticked. With the automatic check `on`, look for a newer version
/// if the last look was a day ago or more; `found` runs on a worker thread,
/// and only when there is one. A check that fails is logged and waits for
/// the next day like any other.
fn tick(on: bool, found: impl FnOnce(Release) + Send + 'static) {
    if !on || now() < NEXT.load(Ordering::Relaxed) {
        return;
    }
    // Until the worker below has set the real time.
    NEXT.store(now() + 60, Ordering::Relaxed);
    worker(move || {
        let file = data_dir().join(LAST_CHECK);
        let last = std::fs::read_to_string(&file).ok().and_then(|t| t.trim().parse().ok());
        let now = now();
        if !update::due(last, now) {
            NEXT.store(update::next(last.unwrap_or(now)), Ordering::Relaxed);
            return;
        }
        // Noted before asking. If it can't be, a restart could ask again
        // the same day, so it doesn't ask at all.
        NEXT.store(update::next(now), Ordering::Relaxed);
        if let Err(e) = write_atomic(&file, format!("{now}\n")) {
            log(format!("no automatic check: {LAST_CHECK} couldn't be written ({e})"));
            return;
        }
        check(|r| {
            if let Ok(Some(r)) = r {
                found(r);
            }
        });
    });
}

/// Download `release` and put it in place of the running version. Both
/// functions run on a worker thread: `progress` with the percentage
/// downloaded, `done` at the end. After `Ok` the new version is in place and
/// NimbleBar has to restart into it (`WM_APP_RESTART`); after `Err`,
/// everything is as it was. `false` if a check or install is under way.
fn install(
    release: Release,
    mut progress: impl FnMut(u8) + Send + 'static,
    done: impl FnOnce(Result<(), Said>) + Send + 'static,
) -> bool {
    let Some(busy) = Busy::take() else { return false };
    worker(move || {
        let r = install_from(&Source::github(), &release, &exe_dir(), &mut progress, &self_check);
        match &r {
            Ok(notes) => {
                notes.iter().for_each(|n| log(n.clone()));
                log(format!("{} is in place", release.version));
            }
            Err(e) => log(format!("{} was not installed: {e}", release.version)),
        }
        drop(busy);
        done(r.map(|_| ()));
    });
    true
}

/// Where the user is with updating. Kept here and not in the settings
/// window, which may be closed and opened meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Checking,
    Newest,
    Found(Release),
    /// The version and the percentage downloaded.
    Installing(String, u8),
    /// In place; it runs after a restart.
    InPlace(String),
    Failed(String),
}

impl Stage {
    /// What the settings window says.
    pub fn words(&self) -> String {
        match self {
            Stage::Idle => tf!("This is version {this}.", this = CURRENT),
            Stage::Checking => t!("Looking for a newer version...").into(),
            Stage::Newest => tf!("This is version {this}, the newest.", this = CURRENT),
            Stage::Found(r) => {
                tf!("Version {version} is out. This is version {this}.", version = r.version, this = CURRENT)
            }
            Stage::Installing(v, p) if *p < 99 => tf!("Downloading version {v}: {p}%", v = v, p = p),
            Stage::Installing(v, _) => tf!("Checking version {v} and putting it in place...", v = v),
            Stage::InPlace(v) => tf!("Version {v} is in place. Restart NimbleBar to use it.", v = v),
            Stage::Failed(why) => format!("{}.", why.trim_end_matches('.')),
        }
    }
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);
/// The automatic check found something the user hasn't looked at yet.
static ANNOUNCED: AtomicBool = AtomicBool::new(false);

pub fn stage() -> Stage {
    STAGE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_stage(s: Stage) {
    *STAGE.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// From a worker: the new stage, shown by the UI thread, which then runs
/// `then`.
fn moved(s: Stage, then: impl FnOnce() + Send + 'static) {
    set_stage(s);
    post_box::<Box<dyn FnOnce() + Send>>(
        WM_APP_RUN,
        Box::new(move || {
            super::settings::update_changed();
            then();
        }),
    );
}

/// Whether the bar shows its button for a new version.
pub fn announced() -> bool {
    ANNOUNCED.load(Ordering::Relaxed)
}

/// The user has seen that there is one.
pub fn seen() {
    ANNOUNCED.store(false, Ordering::Relaxed);
}

/// "Check for updates".
pub fn look() {
    set_stage(Stage::Checking);
    let began = check(|r| {
        moved(
            match r {
                Ok(Some(r)) => Stage::Found(r),
                Ok(None) => Stage::Newest,
                Err(e) => Stage::Failed(tf!("Couldn't check for updates: {e}", e = e)),
            },
            || (),
        )
    });
    if !began {
        set_stage(Stage::Failed(t!("Another check hasn't finished yet. Try again in a moment").into()));
    }
    super::settings::update_changed();
}

/// "Install and restart", for the version [`look`] or [`daily`] found.
pub fn fetch() {
    let Stage::Found(release) = stage() else { return };
    let v = release.version.to_string();
    set_stage(Stage::Installing(v.clone(), 0));
    seen();
    let shown = v.clone();
    let began = install(
        release.clone(),
        move |p| moved(Stage::Installing(shown.clone(), p), || ()),
        move |r| match r {
            Ok(()) => moved(Stage::InPlace(v), super::settings::restart_into_update),
            Err(e) => moved(Stage::Failed(tf!("Version {v} wasn't installed: {e}", v = v, e = e)), || ()),
        },
    );
    if !began {
        set_stage(Stage::Found(release));
    }
    super::settings::update_changed();
}

/// The clock ticked: the automatic check, if it's `on` and due. A bigger
/// update it finds is a button on the bar, and nothing more until the user clicks.
pub fn daily(on: bool) {
    // An update that only waits for the restart would be found again.
    tick(on && !matches!(stage(), Stage::InPlace(_)), |r| {
        if !update::worth_a_button(&r.version, CURRENT) {
            log(format!("{} is a small update: no button", r.version));
            return;
        }
        ANNOUNCED.store(true, Ordering::Relaxed);
        moved(Stage::Found(r), show_button);
    });
}

fn show_button() {
    super::with_app(|a| {
        a.relayout();
        a.repaint();
    });
}

/// For `--pictures`: as if the automatic check had found `version`.
pub fn pretend(version: &str) {
    if let Some(version) = update::version(version) {
        set_stage(Stage::Found(Release { version, zip: String::new(), sums: String::new() }));
        ANNOUNCED.store(true, Ordering::Relaxed);
    }
}

fn sha256(data: &[u8]) -> Result<String, Said> {
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }
        .ok()
        .map_err(|e| said!("Windows couldn't compute a checksum: {message}", message = e.message()))?;
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

fn verify(name: &str, data: &[u8], sums: &str) -> Result<(), Said> {
    if sha256(data)? == update::checksum(sums, name)? {
        Ok(())
    } else {
        Err(said!("{name} isn't the file that was published: its checksum is another", name = name))
    }
}

/// The whole of an install into `dir`. `try_it` runs the new program before
/// anything is replaced. Returns lines for the log.
fn install_from(
    from: &Source,
    release: &Release,
    dir: &Path,
    progress: &mut dyn FnMut(u8),
    try_it: &dyn Fn(&Path, &str) -> Result<(), Said>,
) -> Result<Vec<String>, Said> {
    let sums = from.fetch(&release.sums, MOST_TEXT, &mut |_| ())?;
    let sums = String::from_utf8(sums).map_err(|_| said!("the list of checksums can't be read"))?;
    // Its size isn't known beforehand; about what a release weighs.
    let (mut shown, about) = (0, 2_500_000usize);
    let zip = from.fetch(&release.zip, MOST_ZIP, &mut |n| {
        let p = (n * 100 / about).min(99) as u8;
        if p != shown {
            shown = p;
            progress(p);
        }
    })?;
    verify(&release.zip_name(), &zip, &sums)?;
    let files = update::unpack(&zip)?;
    drop(zip);

    let folder = dir.join(FOLDER);
    let (new, previous) = (folder.join("new"), folder.join("previous"));
    put_back(dir, &previous)
        .and_then(|()| clear(&folder))
        .map_err(|e| said!("the last update hasn't finished yet ({e}). Try again in a minute", e = e))?;
    let cant = |e: std::io::Error| said!("NimbleBar's folder can't be written to ({e})", e = e);
    std::fs::create_dir_all(&new).map_err(cant)?;
    let staged = (|| {
        for f in files.iter().filter(|f| f.place == Place::Program) {
            verify(&f.path[0], &f.data, &sums)?;
            write_atomic(new.join(&f.path[0]), &f.data).map_err(cant)?;
        }
        try_it(&new.join("nimblebar.exe"), &release.version.to_string())?;
        std::fs::create_dir_all(&previous).map_err(cant)?;
        swap(dir, &new, &previous)
    })();
    if let Err(e) = staged {
        // The previous programs are in it only if they couldn't go back.
        if !PROGRAMS.iter().any(|p| previous.join(p).exists()) {
            let _ = clear(&folder);
        }
        return Err(e);
    }
    progress(100);
    // The programs are in place. A document that can't be written (open in
    // an editor, say) is no reason to go back.
    let mut notes = Vec::new();
    for f in files.iter().filter(|f| f.place != Place::Program) {
        let to = f.path.iter().fold(dir.to_path_buf(), |d, p| d.join(p));
        if f.place == Place::IfMissing && to.exists() {
            continue;
        }
        let wrote = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| write_atomic(&to, &f.data));
        if let Err(e) = wrote {
            notes.push(format!("{} stays as it was: {e}", f.path.join("\\")));
        }
    }
    Ok(notes)
}

/// Put the programs in `new` in place of those in `dir`, which move to
/// `previous`. All of them or none.
fn swap(dir: &Path, new: &Path, previous: &Path) -> Result<(), Said> {
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for p in PROGRAMS {
        for (from, to) in [(dir.join(p), previous.join(p)), (new.join(p), dir.join(p))] {
            if let Err(e) = rename(&from, &to) {
                let stuck: Vec<String> = moved
                    .iter()
                    .rev()
                    .filter(|(from, to)| rename(to, from).is_err())
                    .map(|(_, to)| to.display().to_string())
                    .collect();
                let mut why = said!("{p} couldn't be replaced ({e})", p = p, e = e);
                if !stuck.is_empty() {
                    why = said!(
                        "{why}. These couldn't be put back, so move them back by hand: {files}",
                        why = why,
                        files = stuck.join(", ")
                    );
                }
                return Err(why);
            }
            moved.push((from, to));
        }
    }
    Ok(())
}

/// Rename, trying for two seconds: an antivirus may hold a new program open
/// for a moment. Never over an existing file.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..20 {
        if to.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                said!("{file} is in the way", file = to.display()),
            ));
        }
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            r => return r,
        }
    }
    std::fs::rename(from, to)
}

/// An update cut short (the PC lost power, say) may have left a program only
/// in `previous`: it goes back beside the others.
fn put_back(dir: &Path, previous: &Path) -> std::io::Result<()> {
    for p in PROGRAMS {
        if !dir.join(p).exists() && previous.join(p).exists() {
            rename(&previous.join(p), &dir.join(p))?;
        }
    }
    Ok(())
}

fn clear(folder: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Start the new program with `--self-check`: it says whether it is that
/// version and leaves, without a window. This finds a program that Windows
/// or an antivirus won't run while the old one is still in place.
fn self_check(exe: &Path, version: &str) -> Result<(), Said> {
    let no = |why: &dyn std::fmt::Display| said!("the new version doesn't run on this PC ({why})", why = why);
    let mut child = std::process::Command::new(exe).arg("--self-check").arg(version).spawn().map_err(|e| no(&e))?;
    for _ in 0..200 {
        match child.try_wait().map_err(|e| no(&e))? {
            Some(s) if s.code() == Some(WORKS) => return Ok(()),
            Some(s) => return Err(no(&said!("it ended with {s}", s = s))),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(no(&said!("it didn't answer")))
}

/// `nimblebar.exe --self-check <version>`: the answer to [`self_check`].
pub fn answer_self_check(version: &str) -> i32 {
    if version == CURRENT {
        WORKS
    } else {
        1
    }
}

/// NimbleBar has started. If it was updated, delete the programs it
/// replaced; the old guardian may still be running for a moment.
pub fn finish() {
    let folder = exe_dir().join(FOLDER);
    if !folder.exists() {
        return;
    }
    worker(move || {
        let Some(_busy) = Busy::take() else { return };
        for _ in 0..20 {
            if put_back(&exe_dir(), &folder.join("previous")).and_then(|()| clear(&folder)).is_ok() {
                log(format!("finished; this is {CURRENT}"));
                note_installed_version(&exe_dir());
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        log(format!("{FOLDER} couldn't be deleted yet; the next start tries again"));
    });
}

/// The entry the installer made in Windows' list of installed apps
/// (`dev\installer.iss` has the same id).
const INSTALLED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{C152B838-0264-44AA-BB98-ACC2638E07D9}_is1";

/// Have Windows' list of installed apps show the version that runs now, if
/// this copy is the one that was installed.
fn note_installed_version(dir: &Path) {
    let (key, place, version) = (wide(INSTALLED), wide("InstallLocation"), wide("DisplayVersion"));
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    unsafe {
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(place.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        );
        let at = super::util::from_wide(&buf);
        if r.is_err() || !at.trim_end_matches('\\').eq_ignore_ascii_case(&dir.to_string_lossy()) {
            return;
        }
        let v = wide(CURRENT);
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(version.as_ptr()),
            REG_SZ.0,
            Some(v.as_ptr() as *const _),
            (v.len() * 2) as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip;
    use std::collections::HashMap;
    use std::io::{Read, Write};

    /// A web server on this PC for one test, in place of GitHub.
    fn serve(files: HashMap<String, Vec<u8>>) -> Source {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    if s.read_exact(&mut b).is_err() {
                        break;
                    }
                    head.push(b[0]);
                }
                let head = String::from_utf8(head).unwrap();
                let path = head.split(' ').nth(1).unwrap_or("");
                let (status, body) = files.get(path).map_or(("404 Not Found", &b""[..]), |b| ("200 OK", b));
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(body);
            }
        });
        Source {
            latest: format!("{base}/latest"),
            downloads: format!("{base}/download/"),
            get: |url, progress, most| winhttp::get_local(url, LIMIT, most, progress),
        }
    }

    /// A release on such a server: `zip` as version `version`.
    fn publish(version: &str, zip: Vec<u8>, sums: String) -> Source {
        // The addresses hold the port, known only once it listens.
        let mut files = HashMap::from([
            (format!("/download/v{version}/NimbleBar-{version}.zip"), zip),
            (format!("/download/v{version}/NimbleBar-{version}-SHA256.txt"), sums.into_bytes()),
        ]);
        let first = serve(files.clone());
        let assets: Vec<String> = files
            .keys()
            .map(|p| {
                format!(
                    r#"{{"name":"{}","browser_download_url":"{}{}"}}"#,
                    p.rsplit('/').next().unwrap(),
                    first.downloads,
                    p.trim_start_matches("/download/")
                )
            })
            .collect();
        files.clear();
        let latest = serve(HashMap::from([(
            "/latest".to_string(),
            format!(r#"{{"tag_name":"v{version}","assets":[{}]}}"#, assets.join(",")).into_bytes(),
        )]));
        Source { latest: latest.latest, ..first }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nimblebar-update-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Every file under `d`, with its contents.
    fn tree(d: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        fn walk(d: &Path, top: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, top, out);
                } else {
                    out.insert(
                        p.strip_prefix(top).unwrap().to_string_lossy().replace('\\', "/"),
                        std::fs::read(&p).unwrap(),
                    );
                }
            }
        }
        let mut out = Default::default();
        walk(d, d, &mut out);
        out
    }

    /// A NimbleBar folder with both "programs" running from it: Windows'
    /// `ping` under their names, so they are truly in use.
    struct Installed {
        dir: PathBuf,
        running: Vec<std::process::Child>,
    }

    impl Installed {
        fn new(name: &str) -> Installed {
            let dir = scratch(name);
            let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("PING.EXE");
            for (f, text) in [
                ("README.md", "old"),
                ("battery-scripts/laptop.ps1", "mine"),
                ("settings/nimblebar.ini", "[general]"),
                ("data/ha-token.txt", "secret"),
            ] {
                let p = dir.join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, text).unwrap();
            }
            let running = PROGRAMS
                .iter()
                .map(|p| {
                    std::fs::copy(&ping, dir.join(p)).unwrap();
                    std::process::Command::new(dir.join(p))
                        .args(["-n", "60", "127.0.0.1"])
                        .stdout(std::process::Stdio::null())
                        .spawn()
                        .unwrap()
                })
                .collect();
            // Overwriting is what Windows doesn't allow here.
            assert!(std::fs::write(dir.join("nimblebar.exe"), b"x").is_err());
            Installed { dir, running }
        }

        fn alive(&mut self) -> bool {
            self.running.iter_mut().all(|c| c.try_wait().unwrap().is_none())
        }
    }

    impl Drop for Installed {
        fn drop(&mut self) {
            for c in &mut self.running {
                let _ = c.kill();
                let _ = c.wait();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn new_zip() -> Vec<u8> {
        zip::make(&[
            ("NimbleBar/", b""),
            ("NimbleBar/nimblebar.exe", b"new bar"),
            ("NimbleBar/nimblebar-guard.exe", b"new guard"),
            ("NimbleBar/README.md", b"new"),
            ("NimbleBar/docs/updating.md", b"new"),
            ("NimbleBar/battery-scripts/laptop.ps1", b"new"),
            ("NimbleBar/settings/nimblebar.ini", b"new"),
        ])
    }

    fn sums_of(version: &str, zip: &[u8]) -> String {
        format!(
            "{}  NimbleBar-{version}.zip\n{}  nimblebar.exe\n{}  nimblebar-guard.exe\n",
            sha256(zip).unwrap(),
            sha256(b"new bar").unwrap(),
            sha256(b"new guard").unwrap()
        )
    }

    #[test]
    fn a_known_checksum() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn an_update_from_start_to_finish_while_the_programs_run() {
        let mut at = Installed::new("whole");
        let before = tree(&at.dir);
        let zip = new_zip();
        let from = publish("9.9.9", zip.clone(), sums_of("9.9.9", &zip));
        assert_eq!(from.newer("9.9.9"), Ok(None));
        let release = from.newer("0.1.0").unwrap().unwrap();
        let mut last = 0;
        let tried = std::cell::Cell::new(false);
        let notes = install_from(&from, &release, &at.dir, &mut |p| last = p, &|exe, version| {
            // Tried from its own folder, with the old ones still in place.
            assert_eq!((std::fs::read(exe).unwrap(), version), (b"new bar".to_vec(), "9.9.9"));
            assert_eq!(std::fs::read(at.dir.join("nimblebar.exe")).unwrap(), before["nimblebar.exe"]);
            tried.set(true);
            Ok(())
        })
        .unwrap();
        assert!(notes.is_empty() && tried.get() && last == 100);
        assert!(at.alive());
        let mut want = before.clone();
        for (f, text) in [
            ("nimblebar.exe", "new bar"),
            ("nimblebar-guard.exe", "new guard"),
            ("README.md", "new"),
            ("docs/updating.md", "new"),
        ] {
            want.insert(f.into(), text.into());
        }
        // The previous programs are kept, for as long as they run at least.
        for p in PROGRAMS {
            want.insert(format!("{FOLDER}/previous/{p}"), before[p].clone());
        }
        assert_eq!(tree(&at.dir), want);
        assert!(clear(&at.dir.join(FOLDER)).is_err());
    }

    /// Whatever goes wrong, the folder is as it was and the programs run on.
    #[test]
    fn a_failure_at_any_step_changes_nothing() {
        let mut at = Installed::new("fail");
        let before = tree(&at.dir);
        let zip = new_zip();
        let good = sums_of("9.9.9", &zip);
        let ok = |_: &Path, _: &str| Ok(());
        let fails = |zip: Vec<u8>, sums: String, try_it: &dyn Fn(&Path, &str) -> Result<(), Said>| {
            let from = publish("9.9.9", zip, sums);
            let release = from.newer("0.1.0").unwrap().unwrap();
            let e = install_from(&from, &release, &at.dir, &mut |_| (), try_it).unwrap_err();
            assert_eq!(tree(&at.dir), before, "{e}");
            e
        };
        let mut changed = zip.clone();
        changed[60] ^= 1;
        assert!(fails(changed, good.clone(), &ok).contains("isn't the file that was published"));
        assert!(fails(zip[..zip.len() / 2].to_vec(), good.clone(), &ok).contains("isn't the file that was published"));
        assert!(fails(zip.clone(), "nothing here\n".into(), &ok).contains("no checksum"));
        assert!(fails(zip.clone(), good.replace(&sha256(b"new guard").unwrap(), &"0".repeat(64)), &ok)
            .contains("nimblebar-guard.exe isn't the file"));
        let evil = zip::make(&[
            ("NimbleBar/nimblebar.exe", b"new bar"),
            ("NimbleBar/nimblebar-guard.exe", b"new guard"),
            ("NimbleBar/../../evil.exe", b"x"),
        ]);
        let sums = sums_of("9.9.9", &evil);
        assert!(fails(evil, sums, &ok).contains("doesn't accept"));
        assert!(
            fails(zip.clone(), good.clone(), &|_, _| Err("it won't start".to_string().into())).contains("won't start")
        );
        // The very last step: the new nimblebar.exe goes missing when both
        // old programs have been moved and the new guardian is in place.
        assert!(fails(zip.clone(), good.clone(), &|exe, _| std::fs::remove_file(exe)
            .map_err(|e| e.to_string().into()))
        .contains("couldn't be replaced"));
        // Nothing published, and no server at all.
        let from = serve(HashMap::new());
        assert!(from.newer("0.1.0").unwrap_err().contains("No version has been published"));
        let from = Source { latest: "http://127.0.0.1:1/latest".into(), ..from };
        assert!(from.newer("0.1.0").unwrap_err().contains("couldn't connect"));
        assert!(at.alive());
    }

    #[test]
    fn a_program_left_behind_goes_back() {
        let dir = scratch("cut-short");
        let previous = dir.join(FOLDER).join("previous");
        std::fs::create_dir_all(&previous).unwrap();
        let [guard, bar] = PROGRAMS;
        std::fs::write(dir.join(bar), "bar in use").unwrap();
        std::fs::write(previous.join(bar), "older bar").unwrap();
        std::fs::write(previous.join(guard), "the only guard").unwrap();
        put_back(&dir, &previous).unwrap();
        assert_eq!(std::fs::read(dir.join(guard)).unwrap(), b"the only guard");
        assert_eq!(std::fs::read(dir.join(bar)).unwrap(), b"bar in use");
        put_back(&dir, &previous).unwrap();
        clear(&dir.join(FOLDER)).unwrap();
        assert_eq!(tree(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_https_is_fetched() {
        for url in ["http://github.com/x", "ftp://github.com/x", "HTTP://github.com", "github.com"] {
            assert!(winhttp::get(url, "*/*", LIMIT, 10, &mut |_| ()).err().unwrap().contains("https"), "{url}");
        }
    }

    /// With real programs: `NIMBLEBAR_TEST_DIST` is the folder
    /// `dev\release.cmd` packed into. The new nimblebar.exe answers its
    /// self-check; no bar is started.
    #[test]
    #[ignore = "needs a packed release"]
    fn a_packed_release_installs() {
        let dist = PathBuf::from(std::env::var_os("NIMBLEBAR_TEST_DIST").expect("NIMBLEBAR_TEST_DIST"));
        let read = |f: String| std::fs::read(dist.join(f)).unwrap();
        let from = publish(
            CURRENT,
            read(format!("NimbleBar-{CURRENT}.zip")),
            String::from_utf8(read(format!("NimbleBar-{CURRENT}-SHA256.txt"))).unwrap(),
        );
        let mut at = Installed::new("packed");
        let release = from.newer("0.0.1").unwrap().unwrap();
        assert_eq!(install_from(&from, &release, &at.dir, &mut |_| (), &self_check), Ok(vec![]));
        assert!(at.alive());
        assert_eq!(self_check(&at.dir.join("nimblebar.exe"), CURRENT), Ok(()));
        assert!(self_check(&at.dir.join("nimblebar.exe"), "9.9.9").is_err());
        let t = tree(&at.dir);
        assert_eq!(
            (&t["settings/nimblebar.ini"][..], &t["data/ha-token.txt"][..], &t["battery-scripts/laptop.ps1"][..]),
            (&b"[general]"[..], &b"secret"[..], &b"mine"[..])
        );
        assert!(t["README.md"].len() > 1000 && t.contains_key("licenses/THIRD-PARTY-LICENSES.txt"));
    }

    /// GitHub itself: reachable over HTTPS, and its answer understood.
    #[test]
    #[ignore = "needs the internet"]
    fn github_answers() {
        match Source::github().newer(CURRENT) {
            Ok(_) => (),
            Err(e) => assert!(e.contains("No version has been published"), "{e}"),
        }
        // A real download, redirects and all, from another project.
        let a = winhttp::get(
            "https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe.issig",
            "*/*",
            LIMIT,
            10_000,
            &mut |_| (),
        )
        .unwrap();
        assert_eq!((a.status, a.body.len()), (200, 380));
    }
}
