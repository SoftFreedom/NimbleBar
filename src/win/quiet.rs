//! Night light and do not disturb: whether they are on, for their buttons
//! and the Quick settings panel, and switching them.
//!
//! Night light's state is a registry value (`crate::night_light` knows its
//! one form); Windows acts on a change to it by itself. Do not disturb is
//! read from the notification manager. It is switched through the service
//! behind Windows' own switch, which has no public name: it is asked for by
//! its exact interface, and must first give an answer that is one of the
//! three known ones. When either isn't as expected, nothing is changed and
//! the button opens Windows' page.
//!
//! One worker, which waits for the registry value, Windows' word that do not
//! disturb changed, or a click. No timer. It ends when its [`Handle`] goes.

use super::util::{post_box, WM_APP_RUN};
use crate::night_light;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use windows::core::{h, w, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, WAIT_EVENT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationManagerForUser, ToastNotificationMode};

/// On, off, or not known, which is also what a PC without it has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quiet {
    pub night_light: Option<bool>,
    pub do_not_disturb: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    NightLight,
    DoNotDisturb,
}

impl What {
    pub fn page(self) -> &'static str {
        match self {
            What::NightLight => "ms-settings:nightlight",
            What::DoNotDisturb => "ms-settings:quiethours",
        }
    }
}

/// An event that resets itself, closed once nobody has it any more.
struct Event(isize);

impl Event {
    fn new() -> Option<Arc<Event>> {
        unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok().map(|h| Arc::new(Event(h.0 as isize)))
    }

    fn raw(&self) -> HANDLE {
        HANDLE(self.0 as *mut _)
    }

    fn set(&self) {
        unsafe {
            let _ = SetEvent(self.raw());
        }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.raw());
        }
    }
}

pub struct Handle {
    tx: Mutex<Sender<What>>,
    event: Arc<Event>,
    stop: Arc<AtomicBool>,
}

impl Handle {
    pub fn toggle(&self, what: What) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(what);
        }
        self.look();
    }

    /// Read both again, for a panel that is about to show them.
    pub fn look(&self) {
        self.event.set();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.event.set();
    }
}

pub fn start() -> Option<Handle> {
    // Set by a click, by do not disturb and to stop; Windows sets the other
    // when the night light's value changes.
    let (event, changed) = (Event::new()?, Event::new()?);
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<What>();
    let handle = Handle { tx: Mutex::new(tx), event: event.clone(), stop: stop.clone() };
    std::thread::Builder::new()
        .name("quiet".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            watch(&event, &changed, &stop, &rx);
            unsafe { CoUninitialize() };
        })
        .ok()?;
    Some(handle)
}

fn watch(event: &Arc<Event>, changed: &Event, stop: &AtomicBool, rx: &mpsc::Receiver<What>) {
    let night = NightLight::open();
    let toasts = ToastNotificationManager::GetDefault().ok();
    let token = toasts.as_ref().and_then(|t| {
        let event = event.clone();
        t.NotificationModeChanged(&TypedEventHandler::new(move |_, _| {
            event.set();
            Ok(())
        }))
        .ok()
    });
    let mut last = None;
    // Whether Windows is to be asked for word of the next change: once for
    // each change.
    let mut ask = true;
    while !stop.load(Ordering::Acquire) {
        // Asked first, then read, so a change between isn't missed.
        if let Some(n) = night.as_ref().filter(|_| ask) {
            n.notify(changed.raw());
        }
        for what in rx.try_iter() {
            let done = match what {
                What::NightLight => night.as_ref().and_then(NightLight::toggle),
                What::DoNotDisturb => toasts.as_ref().and_then(toggle_do_not_disturb),
            };
            tell(move |a| a.quiet_switched(what, done.is_some()));
        }
        let now = Quiet {
            night_light: night.as_ref().and_then(NightLight::on),
            do_not_disturb: toasts.as_ref().and_then(do_not_disturb),
        };
        if last != Some(now) {
            last = Some(now);
            tell(move |a| a.quiet_update(now));
        }
        ask = unsafe { WaitForMultipleObjects(&[event.raw(), changed.raw()], false, INFINITE) } == WAIT_EVENT(1);
    }
    if let (Some(t), Some(token)) = (&toasts, token) {
        let _ = t.RemoveNotificationModeChanged(token);
    }
}

fn tell(f: impl FnOnce(&mut super::app::App) + Send + 'static) {
    post_box::<Box<dyn FnOnce() + Send>>(
        WM_APP_RUN,
        Box::new(move || {
            super::with_app(f);
        }),
    );
}

// -------------------------------------------------------------- night light

const STATE: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);

struct NightLight(HKEY);

impl Drop for NightLight {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl NightLight {
    fn open() -> Option<NightLight> {
        let mut key = HKEY::default();
        let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, STATE, Some(0), KEY_QUERY_VALUE | KEY_NOTIFY, &mut key) };
        (r == ERROR_SUCCESS).then_some(NightLight(key))
    }

    fn notify(&self, event: HANDLE) {
        unsafe {
            let _ = RegNotifyChangeKeyValue(self.0, false, REG_NOTIFY_CHANGE_LAST_SET, Some(event), true);
        }
    }

    fn data(&self) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 256];
        let (mut len, mut kind) = (buf.len() as u32, REG_VALUE_TYPE::default());
        let r = unsafe {
            RegQueryValueExW(self.0, w!("Data"), None, Some(&mut kind), Some(buf.as_mut_ptr()), Some(&mut len))
        };
        buf.truncate(len as usize);
        (r == ERROR_SUCCESS && kind == REG_BINARY).then_some(buf)
    }

    fn on(&self) -> Option<bool> {
        night_light::read(&self.data()?).map(|v| v.on)
    }

    fn toggle(&self) -> Option<()> {
        let was = self.data()?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let new = night_light::switched(&was, !night_light::read(&was)?.on, now)?;
        // Opened for writing only here, and only if it still holds what the
        // new value was made from.
        let mut key = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, STATE, Some(0), KEY_SET_VALUE, &mut key) } != ERROR_SUCCESS {
            return None;
        }
        let same = self.data()? == was;
        let ok = same && unsafe { RegSetValueExW(key, w!("Data"), Some(0), REG_BINARY, Some(&new)) } == ERROR_SUCCESS;
        unsafe {
            let _ = RegCloseKey(key);
        }
        ok.then_some(())
    }
}

// ----------------------------------------------------------- do not disturb

fn do_not_disturb(t: &ToastNotificationManagerForUser) -> Option<bool> {
    match t.NotificationMode().ok()? {
        ToastNotificationMode::Unrestricted => Some(false),
        ToastNotificationMode::PriorityOnly | ToastNotificationMode::AlarmsOnly => Some(true),
        _ => None,
    }
}

const SERVICE: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);

windows::core::imp::define_interface!(
    IQuietHoursSettings,
    IQuietHoursSettings_Vtbl,
    0x6bff4732_81ec_4ffb_ae67_b6c1bc29631f
);
windows::core::imp::interface_hierarchy!(IQuietHoursSettings, windows::core::IUnknown);

/// The first two of its functions; the rest aren't used.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct IQuietHoursSettings_Vtbl {
    base: windows::core::IUnknown_Vtbl,
    chosen: unsafe extern "system" fn(*mut core::ffi::c_void, *mut PWSTR) -> HRESULT,
    choose: unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR) -> HRESULT,
}

const OFF: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const PRIORITY: &str = "Microsoft.QuietHoursProfile.PriorityOnly";
const ALARMS: &str = "Microsoft.QuietHoursProfile.AlarmsOnly";

fn service() -> Option<IQuietHoursSettings> {
    unsafe { CoCreateInstance(&SERVICE, None, CLSCTX_LOCAL_SERVER) }.ok()
}

/// What the user's own switch is at. Windows may be quiet for a reason of
/// its own (a game, a set time) while this is off.
fn chosen(s: &IQuietHoursSettings) -> Option<String> {
    let mut p = PWSTR::null();
    unsafe { (s.vtable().chosen)(s.as_raw(), &mut p) }.ok().ok()?;
    if p.is_null() {
        return None;
    }
    let text = unsafe { p.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    text.filter(|t| [OFF, PRIORITY, ALARMS].contains(&t.as_str()))
}

fn toggle_do_not_disturb(t: &ToastNotificationManagerForUser) -> Option<()> {
    let on = do_not_disturb(t)?;
    let s = service()?;
    let chosen = chosen(&s)?;
    // The user's switch must be what makes it quiet: otherwise a rule of
    // Windows' own does, and only its page can say which.
    if on != (chosen != OFF) {
        return None;
    }
    let to = if on {
        h!("Microsoft.QuietHoursProfile.Unrestricted")
    } else {
        h!("Microsoft.QuietHoursProfile.PriorityOnly")
    };
    unsafe { (s.vtable().choose)(s.as_raw(), PCWSTR(to.as_ptr())) }.ok().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Started and dropped, the worker ends and lets go of its events.
    #[test]
    fn it_ends_with_its_handle() {
        let h = start().unwrap();
        let event = Arc::downgrade(&h.event);
        h.look();
        drop(h);
        for _ in 0..100 {
            if event.upgrade().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the worker still runs");
    }

    /// Switch both on this PC, see that Windows says so too, and switch them
    /// back. Results go to the file in `NIMBLEBAR_QUIET_RESULT`.
    #[test]
    #[ignore = "switches night light and do not disturb for a few seconds"]
    fn switches_and_switches_back() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut out = String::new();
        let wait = || std::thread::sleep(std::time::Duration::from_secs(3));
        let n = NightLight::open().expect("the night light value");
        let t = ToastNotificationManager::GetDefault().unwrap();
        for what in ["night light", "do not disturb"] {
            let read = || if what == "night light" { n.on() } else { do_not_disturb(&t) };
            let switch = || if what == "night light" { n.toggle() } else { toggle_do_not_disturb(&t) };
            let was = read();
            let first = switch();
            wait();
            let then = read();
            let second = if then == was { None } else { switch() };
            wait();
            out += &format!(
                "{what}: {was:?}, switched {} -> {then:?}, back {} -> {:?}\n",
                first.is_some(),
                second.is_some(),
                read()
            );
        }
        println!("{out}");
        if let Some(f) = std::env::var_os("NIMBLEBAR_QUIET_RESULT") {
            std::fs::write(f, &out).unwrap();
        }
    }

    /// This PC's own state, read and not changed:
    /// `cargo test --release reads_this_pcs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_this_pcs_night_light_and_do_not_disturb() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let n = NightLight::open().expect("the night light value");
        println!(
            "night light {:?}, value known: {}",
            n.on(),
            n.data().is_some_and(|d| night_light::read(&d).is_some())
        );
        let t = ToastNotificationManager::GetDefault().unwrap();
        println!(
            "do not disturb {:?}, change event {:?}",
            do_not_disturb(&t),
            t.NotificationModeChanged(&TypedEventHandler::new(|_, _| Ok(())))
        );
        println!("chosen {:?}", service().as_ref().and_then(chosen));
    }
}
