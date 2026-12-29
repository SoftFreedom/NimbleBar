//! Slider geometry shared by the main-light sliders on the bar and the volume
//! flyout. Pure: positions in, values out.

use crate::theme::{blend, Rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Track {
    /// Left end of the track, in window pixels.
    pub x: i32,
    pub width: i32,
}

impl Track {
    /// The value 0.0..=1.0 for the cursor at `px`, clamped to the ends.
    pub fn value_at(&self, px: i32) -> f64 {
        if self.width <= 0 {
            return 0.0;
        }
        ((px - self.x) as f64 / self.width as f64).clamp(0.0, 1.0)
    }

    /// Where the knob's centre sits for `v`.
    pub fn knob_x(&self, v: f64) -> i32 {
        self.x + (v.clamp(0.0, 1.0) * self.width as f64).round() as i32
    }
}

/// A track on the bar, which runs along it: left to right, or bottom to top
/// on a bar at a side of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarTrack {
    /// Along the bar, from its left or its top.
    pub line: Track,
    pub up: bool,
}

impl BarTrack {
    /// The value for the pointer at `(x, y)` on the bar.
    pub fn value_at(&self, x: i32, y: i32) -> f64 {
        if self.up {
            1.0 - self.line.value_at(y)
        } else {
            self.line.value_at(x)
        }
    }

    /// Where the knob's centre sits for `v`, along the bar.
    pub fn knob(&self, v: f64) -> i32 {
        self.line.knob_x(if self.up { 1.0 - v } else { v })
    }

    /// The part of the track up to the knob at `v`: where it starts along
    /// the bar, and how long it is.
    pub fn filled(&self, v: f64) -> (i32, i32) {
        let k = self.knob(v);
        if self.up {
            (k, self.line.x + self.line.width - k)
        } else {
            (self.line.x, k - self.line.x)
        }
    }

    /// The value the track stands for `n` pixels along it.
    pub fn at(&self, n: i32) -> f64 {
        let v = n as f64 / self.line.width as f64;
        if self.up {
            1.0 - v
        } else {
            v
        }
    }
}

/// The colour a colour-temperature track has at `v`, from 0.0 (warmest,
/// amber) through white to 1.0 (coolest, pale blue).
pub fn temperature_color(v: f64) -> Rgb {
    const WARM: Rgb = Rgb(255, 147, 41);
    const WHITE: Rgb = Rgb(255, 250, 244);
    const COOL: Rgb = Rgb(140, 190, 255);
    let v = v.clamp(0.0, 1.0);
    if v < 0.5 {
        blend(WARM, WHITE, v * 2.0)
    } else {
        blend(WHITE, COOL, v * 2.0 - 1.0)
    }
}

/// Wheel notches → new value: each notch moves `step`, clamped.
pub fn wheel(v: f64, wheel_delta: i32, step: f64) -> f64 {
    (v + wheel_delta as f64 / 120.0 * step).clamp(0.0, 1.0)
}

/// Whether a dragged value has moved enough from the last one sent to be
/// worth another service call (1 %).
pub fn worth_sending(last_sent: Option<f64>, v: f64) -> bool {
    match last_sent {
        None => true,
        Some(l) => (l - v).abs() >= 0.01 || (v == 0.0 && l != 0.0) || (v == 1.0 && l != 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track() {
        let t = Track { x: 100, width: 200 };
        assert_eq!(t.value_at(50), 0.0);
        assert_eq!(t.value_at(200), 0.5);
        assert_eq!(t.value_at(400), 1.0);
        assert_eq!(t.knob_x(0.25), 150);
        assert_eq!(Track { x: 0, width: 0 }.value_at(5), 0.0);
    }

    #[test]
    fn a_track_on_a_side_bar_runs_upwards() {
        let line = Track { x: 100, width: 200 };
        let (across, up) = (BarTrack { line, up: false }, BarTrack { line, up: true });
        assert_eq!((across.value_at(150, 0), across.knob(0.25), across.filled(0.25)), (0.25, 150, (100, 50)));
        assert_eq!((up.value_at(0, 150), up.knob(0.75), up.filled(0.75)), (0.75, 150, (150, 150)));
        assert_eq!((up.value_at(0, 0), up.value_at(0, 999)), (1.0, 0.0));
        assert_eq!((across.at(50), up.at(50)), (0.25, 0.75));
    }

    #[test]
    fn temperature_runs_from_amber_to_pale_blue() {
        let (warm, mid, cool) = (temperature_color(0.0), temperature_color(0.5), temperature_color(1.0));
        assert!(warm.0 > warm.1 && warm.1 > warm.2);
        assert!(mid.0 > 240 && mid.1 > 240 && mid.2 > 240);
        assert!(cool.2 > cool.1 && cool.1 > cool.0);
        assert_eq!((temperature_color(-1.0), temperature_color(2.0)), (warm, cool));
    }

    #[test]
    fn wheel_steps() {
        assert!((wheel(0.5, 120, 0.02) - 0.52).abs() < 1e-9);
        assert!((wheel(0.5, -240, 0.02) - 0.46).abs() < 1e-9);
        assert_eq!(wheel(0.99, 120, 0.02), 1.0);
    }

    #[test]
    fn send_threshold() {
        assert!(worth_sending(None, 0.3));
        assert!(!worth_sending(Some(0.3), 0.305));
        assert!(worth_sending(Some(0.3), 0.32));
        assert!(worth_sending(Some(0.005), 0.0));
    }
}
