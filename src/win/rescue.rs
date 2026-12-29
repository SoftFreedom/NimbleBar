//! Bluetooth headphones dropping out, the Windows side of
//! [`crate::rescue`]: notices the drop from Core Audio's device
//! notifications, pauses what was playing through the system media controls,
//! asks them to connect with the Bluetooth panel's own call, and plays
//! on once they're the output again.
//!
//! One worker, started only while `bluetooth_rescue` is on. It sleeps until
//! Windows says something changed, and uses a timeout only while a drop is
//! being dealt with. The adverts of AirPods come from the battery listener
//! (`super::airpods`), started here once AirPods are the output; it only
//! leaves them in a list unless they're being waited for.

use super::audio::{default_output, set_default};
use super::bt::{self, BtOutput};
use super::util::{log_limited, LOG};
use crate::airpods::Advert;
use crate::rescue::{is_apple, model_of_device, Do, Heard, Rescue, Signal, Why};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{implement, Result, PCWSTR};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

enum Msg {
    /// An audio device came, went or became the default.
    Devices,
    /// The list of players changed.
    Players,
    /// A player started or stopped.
    Playback,
    /// An advert, while they're being waited for.
    Heard(Heard),
    /// Heard again after a silence of this many ms.
    Gap(Heard, u64),
    UserDisconnected,
    Stop,
}

struct Shared {
    signal: Signal,
    /// The worker's queue while it runs.
    tx: Option<Sender<Msg>>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { signal: Signal::new(), tx: None });
static LISTENING: AtomicBool = AtomicBool::new(false);
static GAPS_LOGGED: AtomicU32 = AtomicU32::new(0);

fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn log(m: String) {
    if let Some(l) = LOG.get() {
        l.info(format!("Bluetooth recovery: {m}"));
    }
}

fn send(m: Msg) {
    if let Some(tx) = SHARED.lock().ok().and_then(|s| s.tx.clone()) {
        let _ = tx.send(m);
    }
}

/// An advert, from the battery listener's thread.
pub fn heard(a: &Advert, rssi: i16) {
    let Ok(mut s) = SHARED.lock() else { return };
    let Some(tx) = s.tx.clone() else { return };
    let h = Heard::new(now(), rssi, a);
    let gap = s.signal.push(h);
    if LISTENING.load(Ordering::Relaxed) {
        let _ = tx.send(Msg::Heard(h));
    } else if let Some(g) = gap {
        let _ = tx.send(Msg::Gap(h, g));
    }
}

/// The user disconnected a device from the bar: leave it disconnected.
pub fn user_disconnected() {
    send(Msg::UserDisconnected);
}

pub fn start() {
    let (tx, rx) = mpsc::channel();
    match SHARED.lock() {
        Ok(mut s) if s.tx.is_none() => {
            s.signal = Signal::new();
            s.tx = Some(tx.clone());
        }
        _ => return,
    }
    let _ = std::thread::Builder::new().name("bt-rescue".into()).stack_size(256 * 1024).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Err(e) = worker(tx, rx) {
            log(format!("not running: {e}"));
        }
    });
}

pub fn stop() {
    send(Msg::Stop);
    if let Ok(mut s) = SHARED.lock() {
        s.tx = None;
    }
    LISTENING.store(false, Ordering::Relaxed);
}

#[implement(IMMNotificationClient)]
struct Changed(Sender<Msg>);

impl IMMNotificationClient_Impl for Changed_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Msg::Devices);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Msg::Devices);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.send(Msg::Devices);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// How long the default may have moved off them before they go: Windows can
/// report the two in either order.
const MOVED_MS: u64 = 2_000;

struct Worker {
    en: IMMDeviceEnumerator,
    media: Media,
    r: Rescue,
    /// The headphones that are the output, or were when they dropped.
    current: Option<BtOutput>,
    /// When the default output moved off them while they were connected.
    moved: Option<u64>,
    /// Where Windows sent the sound when they dropped.
    fallback: Option<String>,
    trying: Arc<AtomicBool>,
}

fn worker(tx: Sender<Msg>, rx: Receiver<Msg>) -> Result<()> {
    let en: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let cb: IMMNotificationClient = Changed(tx.clone()).into();
    unsafe { en.RegisterEndpointNotificationCallback(&cb)? };
    let media = Media::new(move |list| {
        let _ = tx.send(if list { Msg::Players } else { Msg::Playback });
    })?;
    let mut w =
        Worker { en, media, r: Rescue::default(), current: None, moved: None, fallback: None, trying: Arc::default() };
    w.devices();
    log(match &w.current {
        Some(c) => format!("on; watching {}", c.name),
        None => "on; no Bluetooth device is the output now".into(),
    });
    loop {
        let msg = match w.r.deadline() {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(d) => rx.recv_timeout(Duration::from_millis(d.saturating_sub(now()))),
        };
        match msg {
            Ok(Msg::Devices) => w.devices(),
            Ok(Msg::Players) => w.media.list_changed(),
            Ok(Msg::Playback) => w.media.playback_changed(),
            Ok(Msg::Heard(h)) => {
                let acts = w.r.heard(h);
                if acts.contains(&Do::Connect) {
                    log(format!("heard again at {} dBm", h.rssi));
                }
                w.carry_out(acts);
            }
            Ok(Msg::Gap(h, ms)) => w.gap(h, ms),
            Ok(Msg::UserDisconnected) => w.r.user_disconnected(now()),
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let acts = match SHARED.lock() {
            Ok(s) => w.r.tick(now(), &s.signal),
            Err(_) => Vec::new(),
        };
        w.carry_out(acts);
        LISTENING.store(w.r.listening(), Ordering::Relaxed);
    }
    unsafe {
        let _ = w.en.UnregisterEndpointNotificationCallback(&cb);
    }
    log("off".into());
    Ok(())
}

impl Worker {
    fn devices(&mut self) {
        self.follow();
        if self.current.as_ref().is_some_and(|c| is_apple(&c.filter)) {
            super::airpods::start();
        }
    }

    /// Which device is the output, and whether it's still there.
    fn follow(&mut self) {
        let outs = bt::outputs(&self.en);
        let default = default_output(&self.en);
        let active = |id: &str| outs.iter().any(|o| o.active && o.endpoint == id);
        let the_default = || outs.iter().find(|o| o.active && Some(&o.endpoint) == default.as_ref()).cloned();
        let Some(c) = self.current.clone() else {
            self.current = the_default();
            self.moved = None;
            return;
        };
        if self.r.busy() {
            if active(&c.endpoint) {
                self.r.back(now());
            } else {
                let acts = self.r.dropped(now(), model_of_device(&c.filter));
                self.carry_out(acts);
            }
            return;
        }
        if active(&c.endpoint) {
            if default.as_ref() == Some(&c.endpoint) {
                self.moved = None;
            } else if let Some(other) = the_default() {
                (self.current, self.moved) = (Some(other), None);
            } else if self.moved.get_or_insert_with(now).saturating_add(MOVED_MS) < now() {
                (self.current, self.moved) = (None, None);
            }
        } else if self.moved.is_some_and(|m| m + MOVED_MS < now()) {
            // The sound had been moved elsewhere already: nothing to rescue.
            (self.current, self.moved) = (the_default(), None);
        } else {
            self.moved = None;
            let acts = self.r.dropped(now(), model_of_device(&c.filter));
            self.carry_out(acts);
        }
    }

    /// They went quiet but Windows kept them connected: logged, to learn
    /// whether a fading signal could be acted on before the drop.
    fn gap(&self, h: Heard, ms: u64) {
        let Some(c) = self.current.as_ref().filter(|_| !self.r.busy()) else { return };
        if model_of_device(&c.filter).is_none_or(|m| m == h.model) {
            log_limited(&GAPS_LOGGED, 200, || {
                format!(
                    "Bluetooth recovery: {} not heard for {:.0} s, now {} dBm; Windows kept them connected",
                    c.name,
                    ms as f64 / 1000.0,
                    h.rssi
                )
            });
        }
    }

    fn carry_out(&mut self, acts: Vec<Do>) {
        for a in acts {
            let Some(c) = self.current.clone() else { return };
            match a {
                Do::Pause => {
                    let paused = self.media.pause_playing(|_| true);
                    self.fallback = None;
                    let signal =
                        SHARED.lock().map(|s| s.signal.summary(model_of_device(&c.filter), now())).unwrap_or_default();
                    log(format!("{} dropped out; paused {}; {signal}", c.name, names(&paused)));
                }
                Do::Judged(why) => {
                    self.fallback = default_output(&self.en);
                    log(match why {
                        Why::OutOfRange => "out of range or switched off; trying to get them back".into(),
                        Why::PutAway => "in their case; staying paused".into(),
                        Why::LeftOnPurpose => {
                            "still nearby, so disconnected on purpose or taken by another device; leaving them"
                                .to_string()
                        }
                    });
                }
                Do::Connect => self.connect(c.name),
                Do::Resume { rewind_ms, away_ms } => self.resume(&c, rewind_ms, away_ms),
                Do::StayPaused { away_ms } => {
                    self.media.forget();
                    log(format!("{} back after {} s; staying paused", c.name, away_ms / 1000));
                    self.start_over();
                }
                Do::GiveUp => {
                    self.media.forget();
                    log("no longer waiting for them".into());
                    self.start_over();
                }
            }
        }
    }

    fn start_over(&mut self) {
        self.current = None;
        self.devices();
    }

    /// On a thread of its own: the call can take as long as Bluetooth takes
    /// to find nobody there.
    fn connect(&self, name: String) {
        if self.trying.swap(true, Ordering::AcqRel) {
            return;
        }
        let trying = self.trying.clone();
        let spawned = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                if let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                    bt::connect_named(&en, &name, true);
                }
            }
            trying.store(false, Ordering::Release);
        });
        if spawned.is_err() {
            self.trying.store(false, Ordering::Release);
        }
    }

    fn resume(&mut self, c: &BtOutput, rewind_ms: u64, away_ms: u64) {
        let default = default_output(&self.en);
        if default.as_ref() != Some(&c.endpoint) {
            // Windows normally moves the sound back itself. If it's still
            // where it fell, move it; anywhere else, the user chose that.
            if self.fallback.is_some() && default != self.fallback {
                self.media.forget();
                log(format!(
                    "{} back after {} s, but another output was chosen; staying paused",
                    c.name,
                    away_ms / 1000
                ));
                self.start_over();
                return;
            }
            set_default(&c.endpoint);
            std::thread::sleep(Duration::from_millis(500));
        }
        let played = self.media.resume(rewind_ms);
        log(format!("{} back after {} s; playing {}", c.name, away_ms / 1000, names(&played)));
        self.start_over();
    }
}

fn names(v: &[String]) -> String {
    if v.is_empty() {
        "nothing".into()
    } else {
        v.join(", ")
    }
}

// --------------------------------------------------------------- players

type Session = GlobalSystemMediaTransportControlsSession;

/// Wait for a media call's answer, but not for an app that never gives one.
macro_rules! answer {
    ($op:expr) => {
        $op.ok().and_then(|op| {
            let t = Instant::now();
            while op.Status().ok()?.0 == 0 {
                if t.elapsed() > Duration::from_secs(2) {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            op.GetResults().ok()
        })
    };
}

struct Player {
    /// The app's id, and which of its sessions this is.
    key: (String, usize),
    session: Session,
    playing: bool,
    /// When it last stopped playing.
    stopped: Option<Instant>,
}

struct Paused {
    key: (String, usize),
    /// Seen not playing since: playing after that is the user's doing.
    seen_stopped: bool,
}

/// Every app with system media controls, and the ones paused here.
pub struct Media {
    mgr: GlobalSystemMediaTransportControlsSessionManager,
    token: i64,
    notify: Arc<dyn Fn(bool) + Send + Sync>,
    players: Vec<Player>,
    paused: Vec<Paused>,
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .is_ok_and(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// A player that stopped by itself this shortly before a drop is noticed
/// stopped because of it (some players pause when headphones go).
const STOPPED_WITH_IT: Duration = Duration::from_millis(1000);

impl Media {
    /// `notify(true)` when players come and go, `notify(false)` when one
    /// starts or stops; call [`list_changed`](Self::list_changed) or
    /// [`playback_changed`](Self::playback_changed) then.
    pub fn new(notify: impl Fn(bool) + Send + Sync + 'static) -> Result<Media> {
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
        let notify: Arc<dyn Fn(bool) + Send + Sync> = Arc::new(notify);
        let n = notify.clone();
        let token = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            n(true);
            Ok(())
        }))?;
        let mut m = Media { mgr, token, notify, players: Vec::new(), paused: Vec::new() };
        m.list_changed();
        Ok(m)
    }

    pub fn list_changed(&mut self) {
        let mut old = std::mem::take(&mut self.players);
        for s in self.mgr.GetSessions().into_iter().flatten() {
            let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            let nth = self.players.iter().filter(|p| p.key.0 == app).count();
            let key = (app, nth);
            if let Some(i) = old.iter().position(|p| p.key == key) {
                self.players.push(old.swap_remove(i));
                continue;
            }
            let n = self.notify.clone();
            let _ = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                n(false);
                Ok(())
            }));
            self.players.push(Player { key, playing: is_playing(&s), session: s, stopped: None });
        }
        self.playback_changed();
    }

    pub fn playback_changed(&mut self) {
        for p in &mut self.players {
            let playing = is_playing(&p.session);
            if p.playing && !playing {
                p.stopped = Some(Instant::now());
            }
            p.playing = playing;
            if let Some(i) = self.paused.iter().position(|q| q.key == p.key) {
                if !playing {
                    self.paused[i].seen_stopped = true;
                } else if self.paused[i].seen_stopped {
                    self.paused.remove(i);
                }
            }
        }
    }

    /// Pause every player that's playing (or just stopped by itself) and
    /// that `which` takes. Returns their app ids.
    pub fn pause_playing(&mut self, which: impl Fn(&str) -> bool) -> Vec<String> {
        self.paused.clear();
        for p in &mut self.players {
            let playing = is_playing(&p.session);
            let was = playing || p.playing || p.stopped.is_some_and(|t| t.elapsed() < STOPPED_WITH_IT);
            if !was || !which(&p.key.0) {
                continue;
            }
            if playing {
                let _ = answer!(p.session.TryPauseAsync());
            }
            p.playing = is_playing(&p.session);
            self.paused.push(Paused { key: p.key.clone(), seen_stopped: !p.playing });
        }
        self.paused.iter().map(|p| p.key.0.clone()).collect()
    }

    /// Play what [`pause_playing`](Self::pause_playing) paused and nobody has
    /// touched since, `rewind_ms` back where the player can. Returns their
    /// app ids.
    pub fn resume(&mut self, rewind_ms: u64) -> Vec<String> {
        self.playback_changed();
        let mut played = Vec::new();
        for q in std::mem::take(&mut self.paused) {
            let Some(p) = self.players.iter().find(|p| p.key == q.key && !p.playing) else { continue };
            let back = rewind(&p.session, rewind_ms);
            if answer!(p.session.TryPlayAsync()) == Some(true) {
                played.push(match back {
                    Some(ms) => format!("{} from {:.0} s back", p.key.0, ms as f64 / 1000.0),
                    None => p.key.0.clone(),
                });
            }
        }
        played
    }

    pub fn forget(&mut self) {
        self.paused.clear();
    }

    /// (app id, playing, can be moved) for each player, for the probe.
    pub fn describe(&self) -> Vec<(String, bool, bool)> {
        self.players.iter().map(|p| (p.key.0.clone(), is_playing(&p.session), can_seek(&p.session))).collect()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.mgr.RemoveSessionsChanged(self.token);
    }
}

fn can_seek(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.Controls()).and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false)
}

/// Move a paused player back. Returns how far, if it could.
fn rewind(s: &Session, ms: u64) -> Option<u64> {
    if !can_seek(s) {
        return None;
    }
    let t = s.GetTimelineProperties().ok()?;
    let (at, start) = (t.Position().ok()?.Duration, t.StartTime().ok()?.Duration);
    // 100 ns units.
    let to = (at - ms as i64 * 10_000).max(start);
    (to < at && answer!(s.TryChangePlaybackPositionAsync(to)) == Some(true)).then_some(((at - to) / 10_000) as u64)
}
