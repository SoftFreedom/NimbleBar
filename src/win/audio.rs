//! Per-app volume through Core Audio, on a worker
//! thread. EarTrumpet was the reference for the session handling.
//!
//! The worker owns every COM object. Core Audio's callbacks (new session,
//! volume changed, default device changed, master volume changed) only send
//! `Refresh`/`Rebuild` into the worker's channel; the worker then takes a
//! fresh snapshot and posts it to the UI. Commands from the UI (set, adjust,
//! mute) go through the same channel and are coalesced when they pile up
//! during a drag.

use super::tasks::exe_of_pid;
use super::util::{post_box, WM_APP_AUDIO, WM_APP_PEAKS};
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::{implement, Interface, Ref, Result, BOOL, GUID, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Row key of the master (device) volume.
pub const MASTER: &str = "";
const SYSTEM: &str = "system";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// `""` master, `"system"` system sounds, else the lower-case exe path.
    pub key: String,
    pub name: String,
    pub volume: f64,
    pub muted: bool,
    /// One of its sessions is playing (Windows' Active state): a stream is
    /// open, which is nearly always sound going out.
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mixer {
    /// Master first, then apps in the order Windows lists their sessions.
    pub rows: Vec<Row>,
    /// Active output devices, for the panel's device row.
    pub outputs: Vec<Output>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// The endpoint id, for switching to it.
    pub id: String,
    /// As Windows shows it ("Headphones (AirPods Pro)").
    pub name: String,
    pub bluetooth: bool,
    /// Headphones or a headset, says Windows.
    pub headphones: bool,
    /// Windows' current default output.
    pub default: bool,
}

impl Output {
    /// Its icon unless the user chose one.
    pub fn icon(&self) -> crate::outputs::DevIcon {
        crate::outputs::default_icon(&self.name, self.bluetooth, self.headphones)
    }
}

impl Row {
    /// What `[volume] hide` calls it: the program's file name.
    pub fn exe(&self) -> String {
        crate::grouping::exe_name(&self.key)
    }

    /// A part of Windows, not an app: the text input host, search and the
    /// like, which open a sound stream but have no volume anyone sets. They
    /// all run from Windows' `SystemApps` folder.
    pub fn windows_part(&self) -> bool {
        self.key.contains("\\windows\\systemapps\\")
    }
}

impl Mixer {
    pub fn master(&self) -> Option<&Row> {
        self.rows.iter().find(|r| r.key == MASTER)
    }

    pub fn merge_from(&mut self, m: Mixer) {
        *self = m;
    }
}

/// Each row's output level now, 0 to 1, by row key: the device's for the
/// master row, and for an app the loudest of its sessions. A session's level
/// is taken after its own volume, so a longer bar is a louder app.
pub type Peaks = Vec<(String, f32)>;

enum Cmd {
    /// Read the meters once, for the open volume panel.
    Peaks,
    Set(String, f64),
    Adjust(String, f64),
    ToggleMute(String),
    /// Make this endpoint the default output for every role, and with
    /// `true` the same device's microphone the default input.
    SetDefault(String, bool),
    Refresh,
    Rebuild,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    pub fn set(&self, key: &str, v: f64) {
        let _ = self.tx.send(Cmd::Set(key.into(), v));
    }
    pub fn adjust(&self, key: &str, delta: f64) {
        let _ = self.tx.send(Cmd::Adjust(key.into(), delta));
    }
    /// Wheel over a taskbar button: `exe` is the window's lower-case exe path.
    pub fn adjust_app(&self, exe: &str, delta: f64) {
        self.adjust(exe, delta);
    }
    pub fn toggle_mute(&self, key: &str) {
        let _ = self.tx.send(Cmd::ToggleMute(key.into()));
    }
    pub fn refresh(&self) {
        let _ = self.tx.send(Cmd::Refresh);
    }
    pub fn set_default(&self, id: &str, mic: bool) {
        let _ = self.tx.send(Cmd::SetDefault(id.into(), mic));
    }
    /// Ask for the meters once; the answer comes as `WM_APP_PEAKS`.
    pub fn peaks(&self) {
        let _ = self.tx.send(Cmd::Peaks);
    }
}

pub fn start() -> Handle {
    let (tx, rx) = mpsc::channel();
    let tx2 = tx.clone();
    let _ = std::thread::Builder::new().name("audio".into()).stack_size(512 * 1024).spawn(move || worker(tx2, rx));
    Handle { tx }
}

// ------------------------------------------------------------- callbacks

#[implement(IAudioSessionNotification)]
struct SessionCreated(Sender<Cmd>);

impl IAudioSessionNotification_Impl for SessionCreated_Impl {
    fn OnSessionCreated(&self, _s: Ref<'_, IAudioSessionControl>) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct SessionEvents(Sender<Cmd>);

impl IAudioSessionEvents_Impl for SessionEvents_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct MasterChanged(Sender<Cmd>);

impl IAudioEndpointVolumeCallback_Impl for MasterChanged_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceChanged(Sender<Cmd>);

impl IMMNotificationClient_Impl for DeviceChanged_Impl {
    // Devices coming and going change the panel's device row.
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.send(Cmd::Rebuild);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------- worker

struct Session {
    key: String,
    control: IAudioSessionControl,
    volume: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
}

struct Device {
    endpoint: IAudioEndpointVolume,
    meter: Option<IAudioMeterInformation>,
    manager: IAudioSessionManager2,
    master_cb: IAudioEndpointVolumeCallback,
    session_cb: IAudioSessionNotification,
    registered: Vec<(IAudioSessionControl, IAudioSessionEvents)>,
    seen: HashSet<String>,
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let _ = self.endpoint.UnregisterControlChangeNotify(&self.master_cb);
            let _ = self.manager.UnregisterSessionNotification(&self.session_cb);
            for (c, e) in &self.registered {
                let _ = c.UnregisterAudioSessionNotification(e);
            }
        }
    }
}

fn open_device(enumerator: &IMMDeviceEnumerator, tx: &Sender<Cmd>) -> Result<Device> {
    unsafe {
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let endpoint: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None)?;
        let manager: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
        let meter: Option<IAudioMeterInformation> = dev.Activate(CLSCTX_ALL, None).ok();
        let master_cb: IAudioEndpointVolumeCallback = MasterChanged(tx.clone()).into();
        endpoint.RegisterControlChangeNotify(&master_cb)?;
        let session_cb: IAudioSessionNotification = SessionCreated(tx.clone()).into();
        manager.RegisterSessionNotification(&session_cb)?;
        // Session notifications only start once the enumerator has been read.
        let _ = manager.GetSessionEnumerator()?;
        Ok(Device { endpoint, meter, manager, master_cb, session_cb, registered: Vec::new(), seen: HashSet::new() })
    }
}

fn file_stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => stem.to_string(),
    }
}

fn sessions(dev: &mut Device, tx: &Sender<Cmd>) -> Vec<Session> {
    let mut out = Vec::new();
    unsafe {
        let Ok(list) = dev.manager.GetSessionEnumerator() else { return out };
        let n = list.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(control) = list.GetSession(i) else { continue };
            if control.GetState().map(|s| s == AudioSessionStateExpired).unwrap_or(true) {
                continue;
            }
            let Ok(c2) = control.cast::<IAudioSessionControl2>() else { continue };
            let Ok(volume) = control.cast::<ISimpleAudioVolume>() else { continue };
            let key = if c2.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK {
                SYSTEM.to_string()
            } else {
                let pid = c2.GetProcessId().unwrap_or(0);
                exe_of_pid(pid).map(|e| e.to_lowercase()).unwrap_or_else(|| format!("pid:{pid}"))
            };
            if let Ok(id) = c2.GetSessionInstanceIdentifier() {
                let ids = id.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id.0 as *const _));
                if dev.seen.insert(ids) {
                    let ev: IAudioSessionEvents = SessionEvents(tx.clone()).into();
                    if control.RegisterAudioSessionNotification(&ev).is_ok() {
                        dev.registered.push((control.clone(), ev));
                    }
                }
            }
            let meter = control.cast::<IAudioMeterInformation>().ok();
            out.push(Session { key, control, volume, meter });
        }
    }
    out
}

/// What kind of thing an endpoint is (`EndpointFormFactor`).
const PKEY_AUDIO_ENDPOINT_FORM_FACTOR: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), pid: 0 };
const HEADPHONES: u32 = 3;
const HEADSET: u32 = 5;

/// Every active output device, with which one is the default.
fn outputs(enumerator: &IMMDeviceEnumerator) -> Vec<Output> {
    use super::bt::{prop_string, PKEY_DEVICE_ENUMERATOR_NAME, PKEY_DEVICE_FRIENDLY_NAME};
    let mut out = Vec::new();
    unsafe {
        let default = default_output(enumerator).unwrap_or_default();
        let Ok(list) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ep) = list.Item(i) else { continue };
            let Ok(pid) = ep.GetId() else { continue };
            let id = pid.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pid.0 as *const _));
            let Ok(store) = ep.OpenPropertyStore(STGM_READ) else { continue };
            let name = prop_string(&store, &PKEY_DEVICE_FRIENDLY_NAME).unwrap_or_default();
            let bluetooth =
                prop_string(&store, &PKEY_DEVICE_ENUMERATOR_NAME).unwrap_or_default().to_uppercase().starts_with("BTH");
            let form = prop_string(&store, &PKEY_AUDIO_ENDPOINT_FORM_FACTOR).and_then(|v| v.parse::<u32>().ok());
            let headphones = matches!(form, Some(HEADPHONES | HEADSET));
            out.push(Output { default: id == default, id, name, bluetooth, headphones });
        }
    }
    out
}

/// The physical device an endpoint belongs to (`DEVPKEY_Device_ContainerId`):
/// a headset's speakers and microphone share it.
const PKEY_DEVICE_CONTAINER_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };

fn container_of(enumerator: &IMMDeviceEnumerator, id: &str) -> Option<String> {
    let w: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let dev = enumerator.GetDevice(PCWSTR(w.as_ptr())).ok()?;
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        super::bt::prop_string(&store, &PKEY_DEVICE_CONTAINER_ID).map(|s| s.to_lowercase())
    }
}

/// Make the microphone of the device whose output is `render_id` the
/// default input for every role, if it has one that's turned on.
fn switch_mic(enumerator: &IMMDeviceEnumerator, render_id: &str) {
    let Some(want) = container_of(enumerator, render_id) else { return };
    unsafe {
        let Ok(list) = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ep) = list.Item(i) else { continue };
            let Ok(p) = ep.GetId() else { continue };
            let id = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            if container_of(enumerator, &id).as_deref() == Some(want.as_str()) {
                if !set_default(&id) {
                    if let Some(log) = super::util::LOG.get() {
                        log.error(format!("couldn't make the microphone {id} the default input"));
                    }
                }
                return;
            }
        }
    }
}

/// The default output's endpoint id.
pub fn default_output(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let p = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.GetId()).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Make `id` the default output for the console, multimedia and
/// communications roles. Windows has no public call for this; every audio
/// switcher (EarTrumpet, SoundSwitch) uses the `IPolicyConfig` interface of
/// the `PolicyConfigClient` class, as the Sound control panel does. Its
/// `SetDefaultEndpoint` is the 11th method after `IUnknown`'s three.
pub fn set_default(id: &str) -> bool {
    const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    type SetDefaultEndpoint = unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> windows::core::HRESULT;
    let w: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let Ok(unk) = CoCreateInstance::<_, windows::core::IUnknown>(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
        else {
            return false;
        };
        let mut p = std::ptr::null_mut();
        if unk.query(&IID_POLICY_CONFIG, &mut p).is_err() || p.is_null() {
            return false;
        }
        // Owns the reference `query` added; released when dropped.
        let policy = windows::core::IUnknown::from_raw(p);
        let vtbl = *(p as *const *const usize);
        // SAFETY: `p` is an `IPolicyConfig`, whose table has `SetDefaultEndpoint` in
        // slot 13 with this signature. The interface is undocumented: `query` above
        // fails if Windows no longer has it.
        let f: SetDefaultEndpoint = std::mem::transmute(*vtbl.add(13));
        let mut ok = true;
        for role in [eConsole, eMultimedia, eCommunications] {
            ok &= f(p, PCWSTR(w.as_ptr()), role).is_ok();
        }
        drop(policy);
        ok
    }
}

/// What NimbleBar calls the two rows that aren't an app's.
fn own_name(key: &str) -> String {
    if key == MASTER { t!("Master~the volume of everything") } else { t!("System sounds") }.into()
}

impl Mixer {
    /// NimbleBar speaks another language.
    pub fn rename(&mut self) {
        for r in self.rows.iter_mut().filter(|r| r.key == MASTER || r.key == SYSTEM) {
            r.name = own_name(&r.key);
        }
    }
}

fn snapshot(dev: &mut Device, tx: &Sender<Cmd>) -> (Mixer, Vec<Session>) {
    let mut rows = Vec::new();
    unsafe {
        rows.push(Row {
            key: MASTER.into(),
            name: own_name(MASTER),
            volume: dev.endpoint.GetMasterVolumeLevelScalar().unwrap_or(0.0) as f64,
            muted: dev.endpoint.GetMute().map(|b| b.as_bool()).unwrap_or(false),
            active: false,
        });
    }
    let ss = sessions(dev, tx);
    for s in &ss {
        let active = unsafe { s.control.GetState() }.map(|st| st == AudioSessionStateActive).unwrap_or(false);
        if let Some(r) = rows.iter_mut().find(|r| r.key == s.key) {
            r.active |= active;
            continue;
        }
        let _ = &s.control;
        unsafe {
            rows.push(Row {
                key: s.key.clone(),
                name: if s.key == SYSTEM { own_name(SYSTEM) } else { file_stem(&s.key) },
                volume: s.volume.GetMasterVolume().unwrap_or(0.0) as f64,
                muted: s.volume.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                active,
            });
        }
    }
    (Mixer { rows, outputs: Vec::new() }, ss)
}

/// Every row's level now (`Peaks`).
fn read_peaks(dev: &Device, ss: &[Session]) -> Peaks {
    let mut out: Peaks = Vec::new();
    unsafe {
        out.push((MASTER.to_string(), dev.meter.as_ref().and_then(|m| m.GetPeakValue().ok()).unwrap_or(0.0)));
        for s in ss {
            let v = s.meter.as_ref().and_then(|m| m.GetPeakValue().ok()).unwrap_or(0.0);
            match out.iter_mut().find(|(k, _)| *k == s.key) {
                Some((_, p)) => *p = p.max(v),
                None => out.push((s.key.clone(), v)),
            }
        }
    }
    out
}

fn worker(tx: Sender<Cmd>, rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(enumerator) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return;
    };
    let device_cb: IMMNotificationClient = DeviceChanged(tx.clone()).into();
    unsafe {
        let _ = enumerator.RegisterEndpointNotificationCallback(&device_cb);
    }
    'device: loop {
        let mut dev = match open_device(&enumerator, &tx) {
            Ok(d) => d,
            Err(_) => {
                post_box(WM_APP_AUDIO, Mixer { rows: Vec::new(), outputs: outputs(&enumerator) });
                // No output device: wait for one to become the default.
                loop {
                    match rx.recv() {
                        Ok(Cmd::Rebuild) => continue 'device,
                        Ok(Cmd::SetDefault(id, mic)) => {
                            let _ = set_default(&id);
                            if mic {
                                switch_mic(&enumerator, &id);
                            }
                        }
                        Ok(_) => {}
                        Err(_) => return,
                    }
                }
            }
        };
        let (mut m, mut ss) = snapshot(&mut dev, &tx);
        m.outputs = outputs(&enumerator);
        let mut last = m.clone();
        post_box(WM_APP_AUDIO, m);
        loop {
            let Ok(first) = rx.recv() else { return };
            // Take everything queued, keeping only the last Set per row.
            let mut cmds = vec![first];
            while let Ok(c) = rx.try_recv() {
                cmds.push(c);
            }
            let mut sets: Vec<(String, f64)> = Vec::new();
            let mut rebuild = false;
            // Only meter reads: no snapshot, the mixer hasn't changed.
            let only_peaks = cmds.iter().all(|c| matches!(c, Cmd::Peaks));
            if cmds.iter().any(|c| matches!(c, Cmd::Peaks)) {
                post_box(WM_APP_PEAKS, read_peaks(&dev, &ss));
            }
            if only_peaks {
                continue;
            }
            for c in cmds {
                match c {
                    Cmd::Set(k, v) => {
                        sets.retain(|(x, _)| *x != k);
                        sets.push((k, v));
                    }
                    Cmd::Adjust(k, d) => {
                        let queued = sets.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
                        let cur = queued.or_else(|| last.rows.iter().find(|r| r.key == k).map(|r| r.volume));
                        if let Some(cur) = cur {
                            sets.retain(|(x, _)| *x != k);
                            sets.push((k, (cur + d).clamp(0.0, 1.0)));
                        }
                    }
                    Cmd::ToggleMute(k) => {
                        let muted = last.rows.iter().find(|r| r.key == k).map(|r| r.muted).unwrap_or(false);
                        unsafe {
                            if k == MASTER {
                                let _ = dev.endpoint.SetMute(!muted, std::ptr::null());
                            } else {
                                for s in ss.iter().filter(|s| s.key == k) {
                                    let _ = s.volume.SetMute(!muted, std::ptr::null());
                                }
                            }
                        }
                    }
                    Cmd::SetDefault(id, mic) => {
                        if mic {
                            switch_mic(&enumerator, &id);
                        }
                        // Windows then reports the new default, which
                        // rebuilds onto that device.
                        if !set_default(&id) {
                            if let Some(log) = super::util::LOG.get() {
                                log.error(format!("couldn't make {id} the default output"));
                            }
                        }
                    }
                    Cmd::Refresh | Cmd::Peaks => {}
                    Cmd::Rebuild => rebuild = true,
                }
            }
            for (k, v) in sets {
                unsafe {
                    if k == MASTER {
                        let _ = dev.endpoint.SetMasterVolumeLevelScalar(v as f32, std::ptr::null());
                    } else {
                        for s in ss.iter().filter(|s| s.key == k) {
                            let _ = s.volume.SetMasterVolume(v as f32, std::ptr::null());
                        }
                    }
                }
            }
            if rebuild {
                drop(ss);
                drop(dev);
                continue 'device;
            }
            let (mut m, s2) = snapshot(&mut dev, &tx);
            m.outputs = outputs(&enumerator);
            ss = s2;
            if m != last {
                last = m.clone();
                post_box(WM_APP_AUDIO, m);
            }
        }
    }
}
