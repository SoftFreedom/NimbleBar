//! Jump lists, for the right-click menu of an app: what is pinned to it, the
//! files opened with it, and the app's own sections and tasks. Read afresh
//! on the shell worker when the menu is asked for (`crate::jump_list` has
//! the files' forms), and nothing is kept.
//!
//! Windows changes the lists, never NimbleBar. Removing a file has a
//! documented interface (`IApplicationDestinations`). Pinning has one that
//! isn't documented ([`PinnedList`]), so it is used with care: it is asked for by
//! an id that Windows gives a new one when the interface changes, in a
//! process of its own that can fail without the bar, and only after what it
//! says about the list agrees with the file.

use super::shell_names::{ids, resolve, take};
use super::util::*;
use crate::jump_list::{custom, dest_list, file_name, Remembered, Section as Raw};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{IStorage, PropVariantToStringAlloc, StgOpenStorage};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::{IObjectArray, ITEMIDLIST};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_SHOWNORMAL};

/// As many rows as Windows shows of files and an app's own sections
/// together, and of its tasks.
const MOST: usize = 10;

const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
const SEPARATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 6 };

/// One row, with all that opening it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    /// The target as the shell's own id, or its path if it has none.
    idl: Vec<u8>,
    path: String,
    args: String,
    dir: String,
    show: i32,
    /// A file, to open with the app whose list this is.
    file: bool,
    pub pinned: bool,
}

impl Item {
    /// Whether it's one Windows keeps for the app and can be told about.
    pub fn can_change(&self) -> bool {
        self.file && !self.path.is_empty() && !self.idl.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Default)]
pub struct List {
    pub sections: Vec<Section>,
    /// The app id Windows keeps its files under, if they can be changed.
    pub id: Option<String>,
    /// This Windows has the interface that pins.
    pub can_pin: bool,
}

/// What the menu needs, posted to the bar as `WM_APP_JUMPS`.
pub struct Msg {
    /// Which asking this answers.
    pub ask: u32,
    pub list: List,
}

fn idl_bytes(p: *const ITEMIDLIST) -> Vec<u8> {
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: not null, and `ILGetSize` walks the list to give its whole length.
    // Copied before the caller can free it.
    unsafe { std::slice::from_raw_parts(p as *const u8, ILGetSize(Some(p)) as usize) }.to_vec()
}

/// None for a separator, or a shortcut to nothing.
fn item(link: &IShellLinkW, file: bool) -> Option<Item> {
    unsafe {
        let props = link.cast::<IPropertyStore>().ok();
        let prop = |k: &PROPERTYKEY| {
            let v = props.as_ref()?.GetValue(k).ok()?;
            (!v.is_empty()).then(|| PropVariantToStringAlloc(&v).ok().and_then(take)).flatten()
        };
        if prop(&SEPARATOR).is_some_and(|v| v != "0") {
            return None;
        }
        let text = |f: &dyn Fn(&mut [u16]) -> windows::core::Result<()>| {
            let mut buf = vec![0u16; 2048];
            f(&mut buf).map(|_| from_wide(&buf)).unwrap_or_default()
        };
        let path = text(&|b| link.GetPath(b, std::ptr::null_mut(), 0));
        let idl = link.GetIDList().map_or(Vec::new(), |p| {
            let bytes = idl_bytes(p);
            CoTaskMemFree(Some(p as *const _));
            bytes
        });
        if path.is_empty() && idl.is_empty() {
            return None;
        }
        // From the path alone: asking the shell could wait on a network.
        let of_path = || {
            Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .or_else(|| (!path.is_empty()).then(|| path.clone()))
        };
        let of_shell = || SHGetNameFromIDList(idl.as_ptr() as *const _, SIGDN_NORMALDISPLAY).ok().and_then(take);
        let title = if file { None } else { prop(&TITLE).and_then(|t| resolve(&t)) };
        let title = title.or_else(of_path).or_else(|| if idl.is_empty() { None } else { of_shell() })?;
        Some(Item {
            title,
            args: {
                // Up to what a program can be started with.
                let mut buf = vec![0u16; 32 * 1024];
                link.GetArguments(&mut buf).map(|_| from_wide(&buf)).unwrap_or_default()
            },
            dir: text(&|b| link.GetWorkingDirectory(b)),
            show: link.GetShowCmd().map_or(SW_SHOWNORMAL.0, |s| s.0),
            idl,
            path,
            file,
            pinned: false,
        })
    }
}

fn new_link() -> Option<IShellLinkW> {
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()
}

fn load(link: &IShellLinkW, from: &IStream) -> Option<()> {
    unsafe { link.cast::<IPersistStream>().ok()?.Load(from) }.ok()
}

/// The shortcut at the start of `bytes`, and how long it was.
fn link_in(bytes: &[u8]) -> Option<(Option<Item>, usize)> {
    unsafe {
        let stream = SHCreateMemStream(Some(bytes))?;
        let link = new_link()?;
        load(&link, &stream)?;
        let mut at = 0u64;
        stream.Seek(0, STREAM_SEEK_CUR, Some(&mut at)).ok()?;
        (at > 0).then(|| (item(&link, false), at as usize))
    }
}

/// The files Windows remembers for the app: pinned, by last use, by count.
#[derive(Default)]
struct Files {
    pinned: Vec<Item>,
    recent: Vec<Item>,
    frequent: Vec<Item>,
}

fn stream(s: &IStorage, name: &str) -> Option<IStream> {
    let w = wide(name);
    unsafe { s.OpenStream(PCWSTR(w.as_ptr()), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0) }.ok()
}

/// The list in a file, and the file to read its rows from.
fn remembered(path: &Path) -> Option<(IStorage, Vec<Remembered>)> {
    let w = wide(&path.to_string_lossy());
    let s = unsafe {
        StgOpenStorage(PCWSTR(w.as_ptr()), None, STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_NONE, None, 0)
    }
    .ok()?;
    let list = stream(&s, "DestList")?;
    let mut stat = STATSTG::default();
    unsafe { list.Stat(&mut stat, STATFLAG_NONAME) }.ok()?;
    let mut bytes = vec![0u8; usize::try_from(stat.cbSize).ok().filter(|&n| n < 4 << 20)?];
    let mut got = 0u32;
    unsafe { list.Read(bytes.as_mut_ptr() as *mut _, bytes.len() as u32, Some(&mut got)) }.ok().ok()?;
    Some((s, dest_list(bytes.get(..got as usize)?)?))
}

fn row(s: &IStorage, r: &Remembered) -> Option<Item> {
    let link = new_link()?;
    load(&link, &stream(s, &format!("{:x}", r.id))?)?;
    Some(Item { pinned: r.pinned.is_some(), ..item(&link, true)? })
}

fn files(path: &Path) -> Option<Files> {
    let (s, all) = remembered(path)?;
    let mut pinned: Vec<_> = all.iter().filter(|r| r.pinned.is_some()).collect();
    pinned.sort_by_key(|r| r.pinned);
    let loose: Vec<_> = all.iter().filter(|r| r.pinned.is_none()).collect();
    let mut often = loose.clone();
    often.sort_by_key(|r| std::cmp::Reverse(r.uses));
    let items = |v: &[&crate::jump_list::Remembered]| v.iter().filter_map(|r| row(&s, r)).take(MOST).collect();
    Some(Files { pinned: items(&pinned), recent: items(&loose), frequent: items(&often) })
}

/// Windows' switch "Show recently opened items in Start, Jump Lists and File
/// Explorer". Off, files opened are neither remembered nor shown.
fn keeps_recent() -> bool {
    super::app::reg_dword(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_TrackDocs") != Some(0)
}

fn recent() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Recent"))
}

/// The file with the files of the app `id`.
fn file_of(base: &Path, id: &str) -> PathBuf {
    base.join("AutomaticDestinations").join(format!("{}.automaticDestinations-ms", file_name(id)))
}

pub fn read(aumid: Option<&str>, exe: &str) -> List {
    let Some(base) = recent() else { return List::default() };
    let ids = ids(aumid, exe);
    let names: Vec<String> = ids.iter().map(|id| file_name(id)).collect();
    let own = names.iter().find_map(|n| {
        let bytes = std::fs::read(base.join("CustomDestinations").join(format!("{n}.customDestinations-ms"))).ok()?;
        custom(&bytes, link_in).filter(|s| !s.is_empty())
    });
    let (id, files) = ids.iter().find_map(|id| Some((id.clone(), files(&file_of(&base, id))?))).unzip();
    List {
        sections: arrange(own, files.unwrap_or_default(), keeps_recent()),
        // File Explorer's list is also the pinned folders in its side pane.
        id: id.filter(|id| !id.eq_ignore_ascii_case("Microsoft.Windows.Explorer")),
        can_pin: pinned_list().is_some(),
    }
}

/// Windows' own list of an app's files. Not documented: known are the id of
/// the class, the id of the interface in this form, and these calls.
/// `get_list` has a number for its first argument: 0 is the pinned ones.
#[windows_core::interface("E9C5EF8D-FD41-4F72-BA87-EB03BAD5817C")]
unsafe trait PinnedList: windows_core::IUnknown {
    unsafe fn initialize(&self, app: PCWSTR, link: PCWSTR, other: PCWSTR) -> HRESULT;
    unsafe fn has_list(&self, yes: *mut i32) -> HRESULT;
    unsafe fn get_list(&self, kind: i32, most: u32, flags: u32, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
    unsafe fn add_usage_point(&self, item: *mut c_void) -> HRESULT;
    unsafe fn pin_item(&self, item: *mut c_void, at: i32) -> HRESULT;
    unsafe fn get_pin_index(&self, item: *mut c_void, at: *mut i32) -> HRESULT;
}

const PINNED_LIST: GUID = GUID::from_u128(0xF0AE1542_F497_484B_A175_A20DB09144BA);
/// `pin_item`'s places that aren't one.
const PIN_LAST: i32 = -1;
const UNPIN: i32 = -2;

/// None if this Windows doesn't have it, or has it in another form.
fn pinned_list() -> Option<PinnedList> {
    unsafe { CoCreateInstance(&PINNED_LIST, None, CLSCTX_INPROC_SERVER) }.ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Pin,
    Unpin,
    Remove,
}

fn shell_item(i: &Item) -> windows::core::Result<IShellItem> {
    // From the id, so a file that's gone or away can be taken off too.
    unsafe { SHCreateItemFromIDList(i.idl.as_ptr() as *const _) }
}

/// Have Windows change the list of the app `id` (on the shell worker). The
/// error is for the log and names no file.
pub fn change(id: &str, item: &Item, how: Change) -> Result<(), String> {
    let word = match how {
        Change::Remove => return remove(id, item).map_err(|e| e.to_string()),
        Change::Pin => "pin",
        Change::Unpin => "unpin",
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .args(["--jump-list", word, id, &item.path])
        .spawn()
        .map_err(|e| e.to_string())?;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(s)) => return Err(format!("the process that pins ended with {s}")),
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the process that pins took too long".into());
            }
        }
    }
}

fn remove(id: &str, item: &Item) -> windows::core::Result<()> {
    unsafe {
        let list: IApplicationDestinations = CoCreateInstance(&ApplicationDestinations, None, CLSCTX_INPROC_SERVER)?;
        let id = wide(id);
        list.SetAppID(PCWSTR(id.as_ptr()))?;
        list.RemoveDestination(&shell_item(item)?)
    }
}

/// `--jump-list pin|unpin <app id> <file>`: 0 if that's how it is now.
pub fn from_command_line(args: &[String]) -> i32 {
    let [word, id, path] = args else { return 2 };
    let pin = match word.as_str() {
        "pin" => true,
        "unpin" => false,
        _ => return 2,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    match recent().and_then(|base| set_pinned(&file_of(&base, id), id, path, pin)) {
        Some(()) => 0,
        None => 1,
    }
}

/// Pin or unpin `path` in the list of the app `id`, which is in `file`. None
/// if it wasn't done, which is also when anything isn't as expected.
fn set_pinned(file: &Path, id: &str, path: &str, pin: bool) -> Option<()> {
    let rows = || {
        let (s, all) = remembered(file)?;
        all.iter().map(|r| row(&s, r)).collect::<Option<Vec<Item>>>()
    };
    let before = rows()?;
    let at = before.iter().position(|r| r.path.eq_ignore_ascii_case(path) && r.can_change())?;
    if before[at].pinned == pin {
        return Some(());
    }
    let list = pinned_list()?;
    let id = wide(id);
    unsafe {
        list.initialize(PCWSTR(id.as_ptr()), PCWSTR::null(), PCWSTR::null()).ok().ok()?;
        // Asked what only reads, on both sides of the call that changes
        // something, it has to say what is in the file.
        let mut out = std::ptr::null_mut();
        list.get_list(0, 1000, 1, &IObjectArray::IID, &mut out).ok().ok()?;
        // SAFETY: `get_list` succeeded and was asked for an `IObjectArray`;
        // `from_raw` takes over the reference it returned.
        let pinned = (!out.is_null()).then(|| IObjectArray::from_raw(out))?;
        if pinned.GetCount().ok()? as usize != before.iter().filter(|r| r.pinned).count() {
            return None;
        }
        let near = before.iter().take(MOST).chain([&before[at]]);
        for r in near.filter(|r| r.can_change()) {
            let mut place = -1;
            let says = list.get_pin_index(shell_item(r).ok()?.as_raw(), &mut place).is_ok() && place >= 0;
            if says != r.pinned {
                return None;
            }
        }
        list.pin_item(shell_item(&before[at]).ok()?.as_raw(), if pin { PIN_LAST } else { UNPIN }).ok().ok()?;
    }
    // Only that, and nothing else.
    let after = rows()?;
    let same = |r: &Item| {
        after.iter().any(|a| a.path == r.path && a.pinned == if r.path == before[at].path { pin } else { r.pinned })
    };
    (after.len() == before.len() && before.iter().all(same)).then_some(())
}

/// The sections in Windows' order: pinned, then the app's own or else the
/// recent files, then its tasks.
fn arrange(own: Option<Vec<Raw<Option<Item>>>>, files: Files, recent: bool) -> Vec<Section> {
    let mut left = MOST;
    let mut out = Vec::new();
    let mut add = |name: &str, mut items: Vec<Item>, left: &mut usize| {
        items.truncate(*left);
        *left -= items.len();
        if !items.is_empty() {
            out.push(Section { name: name.to_string(), items });
        }
    };
    add(t!("Pinned"), files.pinned, &mut left);
    let mut tasks = Vec::new();
    let (mut last, mut often) = if recent { (files.recent, files.frequent) } else { Default::default() };
    for s in own.unwrap_or_else(|| vec![Raw::Recent]) {
        match s {
            Raw::Named(name, items) => {
                add(&resolve(&name).unwrap_or(name), items.into_iter().flatten().collect(), &mut left)
            }
            Raw::Recent => add(t!("Recent"), std::mem::take(&mut last), &mut left),
            Raw::Frequent => add(t!("Frequent"), std::mem::take(&mut often), &mut left),
            Raw::Tasks(items) => tasks.extend(items.into_iter().flatten()),
        }
    }
    add(t!("Tasks"), tasks, &mut MOST.clone());
    out
}

/// Open a file with the program `exe`, if that is among those Windows offers
/// for it.
fn open_with(i: &Item, exe: &str) -> Option<()> {
    let ext = wide(&format!(".{}", Path::new(&i.path).extension()?.to_string_lossy()));
    unsafe {
        let all = SHAssocEnumHandlers(PCWSTR(ext.as_ptr()), ASSOC_FILTER_NONE).ok()?;
        loop {
            let mut one = [None];
            let mut n = 0u32;
            all.Next(&mut one, Some(&mut n)).ok()?;
            let h = one[0].take().filter(|_| n == 1)?;
            if h.GetName().ok().and_then(take).is_some_and(|p| p.eq_ignore_ascii_case(exe)) {
                let path = wide(&i.path);
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None).ok()?;
                let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).ok()?;
                return h.Invoke(&data).ok();
            }
        }
    }
}

/// Open a row (on the shell worker). `exe` is the app's.
pub fn open(i: &Item, exe: &str) -> bool {
    if i.file && !exe.is_empty() && open_with(i, exe).is_some() {
        return true;
    }
    let [path, args, dir] = [&i.path, &i.args, &i.dir].map(|s| wide(s));
    let mut e = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(path.as_ptr()),
        lpParameters: if i.args.is_empty() { PCWSTR::null() } else { PCWSTR(args.as_ptr()) },
        lpDirectory: if i.dir.is_empty() { PCWSTR::null() } else { PCWSTR(dir.as_ptr()) },
        nShow: SHOW_WINDOW_CMD(i.show).0,
        ..Default::default()
    };
    if !i.idl.is_empty() {
        e.fMask |= SEE_MASK_IDLIST;
        e.lpFile = PCWSTR::null();
        e.lpIDList = i.idl.as_ptr() as *mut _;
    }
    unsafe { ShellExecuteExW(&mut e) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str) -> Item {
        Item {
            title: title.into(),
            idl: Vec::new(),
            path: title.into(),
            args: String::new(),
            dir: String::new(),
            show: 1,
            file: true,
            pinned: false,
        }
    }

    fn names(s: &[Section]) -> Vec<(&str, usize)> {
        s.iter().map(|s| (s.name.as_str(), s.items.len())).collect()
    }

    fn some_files() -> Files {
        let rows = |n: usize| (0..n).map(|i| row(&i.to_string())).collect();
        Files { pinned: rows(2), recent: rows(10), frequent: rows(10) }
    }

    #[test]
    fn sections_in_order() {
        let task = || Raw::Tasks(vec![Some(row("New window")), None]);
        // No list of the app's own: the recent files.
        assert_eq!(names(&arrange(None, some_files(), true)), [("Pinned", 2), ("Recent", 8)]);
        // Its own list has them only where it asks for them.
        assert_eq!(names(&arrange(Some(vec![task()]), some_files(), true)), [("Pinned", 2), ("Tasks", 1)]);
        assert_eq!(
            names(&arrange(
                Some(vec![task(), Raw::Named("Sites".into(), vec![Some(row("a"))]), Raw::Frequent]),
                some_files(),
                true
            )),
            [("Pinned", 2), ("Sites", 1), ("Frequent", 7), ("Tasks", 1)]
        );
        // Turned off in Windows.
        assert_eq!(names(&arrange(None, some_files(), false)), [("Pinned", 2)]);
        assert!(arrange(None, Files::default(), true).is_empty());
    }

    /// A task of an app's: a shortcut with arguments, written as it is in an
    /// app's list, read back and run. It writes a file, with no window.
    #[test]
    fn a_task_runs_with_its_arguments() {
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let made = std::env::temp_dir().join(format!("nimblebar-task-{}.txt", std::process::id()));
            let _ = std::fs::remove_file(&made);
            let link = new_link().unwrap();
            let set = |s: &str| wide(s);
            link.SetPath(PCWSTR(set("C:\\Windows\\System32\\cmd.exe").as_ptr())).unwrap();
            link.SetArguments(PCWSTR(set(&format!("/c echo ran> \"{}\"", made.display())).as_ptr())).unwrap();
            let stream = SHCreateMemStream(None).unwrap();
            link.cast::<IPersistStream>().unwrap().Save(&stream, true).unwrap();
            let mut bytes = vec![0u8; 8192];
            stream.Seek(0, STREAM_SEEK_SET, None).unwrap();
            let mut n = 0;
            stream.Read(bytes.as_mut_ptr() as *mut _, 8192, Some(&mut n)).unwrap();
            // Followed by others, as in the file: the length is its own.
            let (item, len) = link_in(&bytes).unwrap();
            assert_eq!(len, n as usize);
            let item = Item { show: 0, ..item.unwrap() };
            assert_eq!(item.title, "cmd.exe");
            assert!(open(&item, ""));
            let there = (0..100).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                std::fs::read_to_string(&made).is_ok_and(|t| t.trim() == "ran")
            });
            let _ = std::fs::remove_file(&made);
            assert!(there);
        })
        .join()
        .unwrap();
    }

    /// Windows itself, on the list of an app that doesn't exist, so that no
    /// real one is touched. Its file is deleted at the end.
    #[test]
    #[ignore]
    fn pinned_unpinned_and_removed() {
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let id = format!("NimbleBar.Test.{}", std::process::id());
            let file = file_of(&recent().unwrap(), &id);
            assert!(!file.exists());
            let dir = std::env::temp_dir().join(&id);
            std::fs::create_dir_all(&dir).unwrap();
            let paths =
                ["one.txt", "two.txt", "three.txt", "four.txt"].map(|n| dir.join(n).to_string_lossy().into_owned());
            let list = pinned_list().unwrap();
            let w = wide(&id);
            list.initialize(PCWSTR(w.as_ptr()), PCWSTR::null(), PCWSTR::null()).unwrap();
            for p in &paths {
                std::fs::write(p, "x").unwrap();
                let p = wide(p);
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(p.as_ptr()), None).unwrap();
                list.add_usage_point(item.as_raw()).unwrap();
            }
            drop(list);
            let now = || {
                let f = files(&file).unwrap();
                let names = |v: Vec<Item>| v.into_iter().map(|i| i.title).collect::<Vec<_>>().join(" ");
                (names(f.pinned), names(f.recent))
            };
            let result = std::panic::catch_unwind(|| {
                let set = |n: usize, pin| set_pinned(&file, &id, &paths[n], pin);
                assert_eq!(now(), ("".into(), "four.txt three.txt two.txt one.txt".into()));
                assert!(set(1, true).is_some() && set(0, true).is_some());
                assert_eq!(now(), ("two.txt one.txt".into(), "four.txt three.txt".into()));
                assert!(set(0, true).is_some(), "already so");
                assert!(set(1, false).is_some());
                // Files that are gone.
                std::fs::remove_file(&paths[0]).unwrap();
                std::fs::remove_file(&paths[2]).unwrap();
                assert!(set(0, false).is_some());
                assert_eq!(now().0, "");
                assert!(set(3, true).is_some());
                let gone = files(&file).unwrap().recent.into_iter().find(|i| i.title == "three.txt").unwrap();
                remove(&id, &gone).unwrap();
                assert_eq!(now().0, "four.txt");
                assert!(!now().1.contains("three"), "{:?}", now());
                // One that isn't in the list.
                assert!(set_pinned(&file, &id, "C:\\nothing.txt", true).is_none());
            });
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_dir_all(&dir);
            result.unwrap();
        })
        .join()
        .unwrap();
    }

    /// Every list on this PC, read. Prints how many could be, and nothing
    /// that is in them.
    #[test]
    #[ignore]
    fn lists_on_this_pc() {
        std::thread::spawn(|| {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let base = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join(r"Microsoft\Windows\Recent");
            let each = |dir: &str, f: &dyn Fn(&Path) -> Option<usize>| {
                let read: Vec<_> = std::fs::read_dir(base.join(dir)).unwrap().flatten().map(|e| f(&e.path())).collect();
                let items: usize = read.iter().flatten().sum();
                println!(
                    "{dir}: {} files, {} not read, {items} rows",
                    read.len(),
                    read.iter().filter(|r| r.is_none()).count()
                );
            };
            each("CustomDestinations", &|p| {
                custom(&std::fs::read(p).ok()?, link_in).map(|s| {
                    s.iter()
                        .map(|s| if let Raw::Named(_, i) | Raw::Tasks(i) = s { i.iter().flatten().count() } else { 0 })
                        .sum()
                })
            });
            each("AutomaticDestinations", &|p| {
                let f = files(p);
                // Pinning needs every row.
                let missing = remembered(p).map(|(s, all)| all.iter().filter(|r| super::row(&s, r).is_none()).count());
                println!(
                    "  {} bytes: {:?}, rows not read: {missing:?}",
                    std::fs::metadata(p).map_or(0, |m| m.len()),
                    f.as_ref().map(|f| (f.pinned.len(), f.recent.len()))
                );
                f.map(|f| f.pinned.len() + f.recent.len())
            });
        })
        .join()
        .unwrap();
    }
}
