//! Now playing: the track the system media controls
//! report (Spotify, a browser tab, a game launcher...), with previous,
//! play/pause and next, at the bottom of the volume panel. Read through
//! `GlobalSystemMediaTransportControlsSessionManager` on a worker that
//! wakes only on its events; commands go to it over a channel.

use super::util::{post_box, WM_APP_MEDIA};
use std::sync::mpsc::{self, Receiver, Sender};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    /// The app's id (an AUMID or exe name), for its icon and name.
    pub app: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

pub enum Cmd {
    Refresh,
    PlayPause,
    Next,
    Prev,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

pub fn start() -> Handle {
    let (tx, rx) = mpsc::channel();
    let t = tx.clone();
    let _ = std::thread::Builder::new().name("media".into()).stack_size(256 * 1024).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let _ = worker(t, rx);
    });
    Handle { tx }
}

fn read(s: &GlobalSystemMediaTransportControlsSession) -> Option<NowPlaying> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let info = s.GetPlaybackInfo().ok()?;
    let controls = info.Controls().ok();
    Some(NowPlaying {
        title: props.Title().map(|h| h.to_string()).unwrap_or_default(),
        artist: props.Artist().map(|h| h.to_string()).unwrap_or_default(),
        app: s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default(),
        playing: info
            .PlaybackStatus()
            .map(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false),
        can_prev: controls.as_ref().and_then(|c| c.IsPreviousEnabled().ok()).unwrap_or(false),
        can_next: controls.as_ref().and_then(|c| c.IsNextEnabled().ok()).unwrap_or(false),
    })
}

fn worker(tx: Sender<Cmd>, rx: Receiver<Cmd>) -> windows::core::Result<()> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
    let t = tx.clone();
    mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = t.send(Cmd::Refresh);
        Ok(())
    }))?;
    // The session whose own events are subscribed, so each new one is
    // subscribed once.
    let mut watched: Option<GlobalSystemMediaTransportControlsSession> = None;
    let mut last: Option<NowPlaying> = None;
    let _ = tx.send(Cmd::Refresh);
    for cmd in rx {
        let cur = mgr.GetCurrentSession().ok();
        match (&cmd, &cur) {
            (Cmd::PlayPause, Some(s)) => {
                let _ = s.TryTogglePlayPauseAsync().and_then(|op| op.get());
            }
            (Cmd::Next, Some(s)) => {
                let _ = s.TrySkipNextAsync().and_then(|op| op.get());
            }
            (Cmd::Prev, Some(s)) => {
                let _ = s.TrySkipPreviousAsync().and_then(|op| op.get());
            }
            _ => {}
        }
        if cur.as_ref().map(|c| c.SourceAppUserModelId().ok())
            != watched.as_ref().map(|w| w.SourceAppUserModelId().ok())
        {
            if let Some(s) = &cur {
                let t1 = tx.clone();
                let _ = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = t1.send(Cmd::Refresh);
                    Ok(())
                }));
                let t2 = tx.clone();
                let _ = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = t2.send(Cmd::Refresh);
                    Ok(())
                }));
            }
            watched = cur.clone();
        }
        let now = cur.as_ref().and_then(read).filter(|n| !n.title.is_empty() || !n.artist.is_empty());
        if now != last {
            last = now.clone();
            post_box(WM_APP_MEDIA, now);
        }
    }
    Ok(())
}
