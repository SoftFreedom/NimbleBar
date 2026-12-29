//! Try the Bluetooth recovery's media half from a terminal, without the bar or
//! any AirPods:
//!
//! ```text
//! cargo run --example rescue_probe                 the players and Bluetooth outputs Windows has
//! cargo run --example rescue_probe -- <app> <s>    pause that app for <s> seconds, go back, play on
//! ```
//!
//! `<app>` is part of the app id the first form prints; other players are
//! left alone.

#[cfg(windows)]
fn main() {
    use nimblebar::win::{audio, bt, rescue::Media};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::*;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let en: IMMDeviceEnumerator = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).expect("Core Audio")
    };
    let (tx, rx) = mpsc::channel();
    let mut media = Media::new(move |list| {
        let _ = tx.send(list);
    })
    .expect("the system media controls");
    let Some(app) = args.first() else {
        for (app, playing, seek) in media.describe() {
            println!(
                "player: {app} {} {}",
                if playing { "playing" } else { "not playing" },
                if seek { "can go back" } else { "can't go back" }
            );
        }
        let default = audio::default_output(&en);
        for o in bt::outputs(&en) {
            println!(
                "output: {}{}{} model {:04x?}, Apple: {}",
                o.name,
                if o.active { ", connected" } else { "" },
                if Some(&o.endpoint) == default.as_ref() { ", the default" } else { "" },
                nimblebar::rescue::model_of_device(&o.filter),
                nimblebar::rescue::is_apple(&o.filter)
            );
        }
        return;
    };
    let secs = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    println!("paused: {:?}", media.pause_playing(|a| a.to_lowercase().contains(&app.to_lowercase())));
    let end = Instant::now() + Duration::from_secs(secs);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(true) => media.list_changed(),
            Ok(false) => media.playback_changed(),
            Err(_) => break,
        }
    }
    println!("playing: {:?}", media.resume(5_000));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}
