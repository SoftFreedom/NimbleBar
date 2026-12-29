//! Bluetooth headphones and speakers dropping out: what to do when they go
//! out of range with something playing. Pause, reconnect, and carry on where the
//! sound was lost. Only AirPods and Beats broadcast something to tell a walk
//! from a disconnect by; any other device that goes is taken to be out of
//! range. This part is the judgement and the timing, with no Windows
//! in it; `win::rescue` feeds it events and carries out what it says.
//!
//! Times are milliseconds on one clock that only goes forward.

use crate::airpods::Advert;
use std::collections::VecDeque;

/// Wait this long after a drop before deciding what it was: whether the
/// AirPods are still heard nearby is what tells a walk from a disconnect.
pub const JUDGE_MS: u64 = 3_000;
/// Windows opens the stereo and hands-free sides one after the other, and
/// moves the default output; let that finish before playing.
pub const SETTLE_MS: u64 = 1_500;
/// Back within this: carry on playing. Later, stay paused, so nothing starts
/// by surprise.
pub const RESUME_WITHIN_MS: u64 = 10 * 60_000;
/// Stop trying to reconnect after this.
pub const CHASE_FOR_MS: u64 = 30 * 60_000;
/// No advert for this long counts as having lost them. They come about once
/// a second, and one or two are often missed.
pub const GAP_MS: u64 = 4_000;
/// Heard at this or better: in the same room or so.
pub const NEAR: i16 = -75;
/// Heard at this or worse: as good as not heard.
pub const WEAK: i16 = -85;
/// Heard at this or better while away: worth asking them to connect.
pub const COMING_BACK: i16 = -80;
/// Tries made without hearing them, counted from the drop.
const BLIND_MS: [u64; 9] = [JUDGE_MS, 8_000, 15_000, 30_000, 60_000, 120_000, 240_000, 420_000, 600_000];
/// The least time between tries made because they were heard: each one that
/// doesn't take makes the next wait longer.
const HEARD_MS: [u64; 5] = [4_000, 8_000, 15_000, 30_000, 60_000];
/// How far back signal trouble still explains a drop: Windows can take many
/// seconds to notice.
const LOOK_BACK_MS: u64 = 40_000;
const KEEP_MS: u64 = 90_000;

/// One advert heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub at: u64,
    pub model: u16,
    pub rssi: i16,
    /// No pod is out of the case and one is charging: put away.
    pub stowed: bool,
    /// The lower pod reads 0 %.
    pub low: bool,
}

impl Heard {
    pub fn new(at: u64, rssi: i16, a: &Advert) -> Heard {
        let out = |level: Option<u8>, charging: bool| level.is_some() && !charging;
        // AirPods Max have no case that charges them; they can charge in use.
        let max = matches!(a.model, 0x0A20 | 0x1F20);
        Heard {
            at,
            model: a.model,
            rssi,
            stowed: !max
                && (a.charging_left || a.charging_right)
                && !out(a.left, a.charging_left)
                && !out(a.right, a.charging_right),
            low: a.left.into_iter().chain(a.right).min() == Some(0),
        }
    }
}

/// The model of a device whose adverts say nothing to us: anyone's but
/// Apple's. No advert has it, so somebody's AirPods nearby aren't mistaken
/// for a dropped speaker coming back.
pub const SILENT: u16 = 0;

/// The advert's model for a Bluetooth device id holding `_pid&200f`: the
/// advert has the same number with its bytes the other way round (0x0F20).
/// None: Apple's, but which model isn't known.
pub fn model_of_device(id: &str) -> Option<u16> {
    if !is_apple(id) {
        return Some(SILENT);
    }
    let id = id.to_ascii_lowercase();
    let at = id.find("_pid&")? + 5;
    Some(u16::from_str_radix(id.get(at..at + 4)?, 16).ok()?.swap_bytes())
}

/// Whether a Bluetooth device id is Apple's (AirPods and Beats, whatever
/// they've been renamed to).
pub fn is_apple(id: &str) -> bool {
    id.to_ascii_lowercase().contains("_vid&0001004c")
}

/// What was heard over the last minute and a half.
#[derive(Clone, Debug, Default)]
pub struct Signal {
    ring: VecDeque<Heard>,
}

impl Signal {
    pub const fn new() -> Signal {
        Signal { ring: VecDeque::new() }
    }

    /// Take one in. Returns how long that model hadn't been heard, if long
    /// enough to be a gap and short enough to be a walk.
    pub fn push(&mut self, h: Heard) -> Option<u64> {
        while self.ring.front().is_some_and(|f| f.at + KEEP_MS < h.at) || self.ring.len() >= 512 {
            self.ring.pop_front();
        }
        let gap = self.ring.iter().rev().find(|p| p.model == h.model).map(|p| h.at.saturating_sub(p.at));
        self.ring.push_back(h);
        gap.filter(|g| *g >= GAP_MS)
    }

    fn of(&self, model: Option<u16>, from: u64, to: u64) -> impl DoubleEndedIterator<Item = &Heard> {
        self.ring.iter().filter(move |h| h.at >= from && h.at <= to && model.is_none_or(|m| m == h.model))
    }

    /// When the sound was probably lost before a drop at `dropped`: the last
    /// advert before the latest gap. None if nothing was heard to go by.
    fn lost_at(&self, model: Option<u16>, dropped: u64) -> Option<(u64, bool)> {
        let from = dropped.saturating_sub(LOOK_BACK_MS);
        self.of(model, from, dropped).next()?;
        let good: Vec<u64> = self.of(model, from, dropped).filter(|h| h.rssi > WEAK).map(|h| h.at).collect();
        let Some(&last) = good.last() else { return Some((from, true)) };
        let next = good.iter().skip(1).copied().chain(Some(dropped));
        let gap = good.iter().copied().zip(next).filter(|(a, b)| b - a >= GAP_MS).last();
        Some(gap.map_or((last, false), |(a, _)| (a, true)))
    }

    /// How far to go back, so nothing is missed.
    pub fn rewind_ms(&self, model: Option<u16>, dropped: u64) -> u64 {
        match self.lost_at(model, dropped) {
            Some((at, _)) => (dropped - at + 1_000).clamp(2_000, 30_000),
            None => 5_000,
        }
    }

    /// The last half minute before `dropped` in one line, for the log.
    pub fn summary(&self, model: Option<u16>, dropped: u64) -> String {
        let v: Vec<String> = self
            .of(model, dropped.saturating_sub(30_000), dropped)
            .map(|h| format!("-{:.0}s {}", (dropped - h.at) as f64 / 1000.0, h.rssi))
            .collect();
        if v.is_empty() {
            "no broadcasts heard in the 30 s before".into()
        } else {
            format!("signal before: {} dBm", v.join(", "))
        }
    }
}

/// Why they dropped out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    OutOfRange,
    /// Back in their case.
    PutAway,
    /// Still close by: disconnected on purpose, or another device has them.
    LeftOnPurpose,
}

fn judge(s: &Signal, model: Option<u16>, dropped: u64, now: u64, asked: Option<u64>, rescued: Option<u64>) -> Why {
    if s.of(model, dropped.saturating_sub(10_000), now).last().is_some_and(|h| h.stowed) {
        return Why::PutAway;
    }
    if asked.is_some_and(|a| a + 15_000 >= dropped) {
        return Why::LeftOnPurpose;
    }
    let near = s.of(model, dropped + 1, now).any(|h| h.rssi >= NEAR);
    let trouble = s.lost_at(model, dropped).is_none_or(|(_, gap)| gap);
    let again = rescued.is_some_and(|r| r + 60_000 >= dropped);
    if near && (!trouble || again) {
        Why::LeftOnPurpose
    } else {
        Why::OutOfRange
    }
}

/// What `win::rescue` should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Pause what was playing.
    Pause,
    /// It's been judged, for the log; the fallback output has settled.
    Judged(Why),
    /// Ask them to connect.
    Connect,
    /// Go back `rewind_ms` and play what was paused.
    Resume { rewind_ms: u64, away_ms: u64 },
    /// They're back, but too late or after being put away: stay paused.
    StayPaused { away_ms: u64 },
    /// Stop waiting for them.
    GiveUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Here,
    Judging {
        dropped: u64,
    },
    Away {
        dropped: u64,
        blind: usize,
        heard: usize,
        last_try: u64,
        low: bool,
    },
    /// Not chasing; `resume` if they turn up in time anyway.
    Left {
        dropped: u64,
        resume: bool,
    },
    Settling {
        dropped: u64,
        back: u64,
        resume: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Rescue {
    phase: Phase,
    /// The dropped device's advert model, when its id says.
    model: Option<u16>,
    /// When the user last asked NimbleBar to disconnect something.
    asked: Option<u64>,
    /// When a drop last ended with them back.
    rescued: Option<u64>,
}

impl Default for Rescue {
    fn default() -> Self {
        Rescue { phase: Phase::Here, model: None, asked: None, rescued: None }
    }
}

impl Rescue {
    /// Whether a drop is being dealt with.
    pub fn busy(&self) -> bool {
        self.phase != Phase::Here
    }

    /// Whether adverts matter right now (else they're only remembered).
    pub fn listening(&self) -> bool {
        matches!(self.phase, Phase::Away { .. })
    }

    /// The user disconnected something from NimbleBar: don't undo it.
    pub fn user_disconnected(&mut self, now: u64) {
        self.asked = Some(now);
        if let Phase::Away { dropped, .. } = self.phase {
            self.phase = Phase::Left { dropped, resume: true };
        }
    }

    pub fn dropped(&mut self, now: u64, model: Option<u16>) -> Vec<Do> {
        match self.phase {
            Phase::Here => {
                self.model = model;
                self.phase = Phase::Judging { dropped: now };
                vec![Do::Pause]
            }
            // Gone again before anything played: the same outage goes on.
            Phase::Settling { dropped, resume: true, .. } => {
                self.phase =
                    Phase::Away { dropped, blind: blind_after(now - dropped), heard: 0, last_try: now, low: false };
                Vec::new()
            }
            Phase::Settling { dropped, resume: false, .. } => {
                self.phase = Phase::Left { dropped, resume: false };
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn back(&mut self, now: u64) {
        self.phase = match self.phase {
            Phase::Judging { dropped } | Phase::Away { dropped, .. } => {
                Phase::Settling { dropped, back: now, resume: true }
            }
            Phase::Left { dropped, resume } => Phase::Settling { dropped, back: now, resume },
            p => p,
        };
    }

    /// An advert while [`listening`](Self::listening).
    pub fn heard(&mut self, h: Heard) -> Vec<Do> {
        let Phase::Away { dropped, blind, heard, last_try, .. } = self.phase else { return Vec::new() };
        if self.model.is_some_and(|m| m != h.model) {
            return Vec::new();
        }
        if h.stowed {
            self.phase = Phase::Left { dropped, resume: false };
            return vec![Do::Judged(Why::PutAway)];
        }
        let wait = HEARD_MS[heard.min(HEARD_MS.len() - 1)];
        if h.rssi < COMING_BACK || h.at < last_try + wait {
            return Vec::new();
        }
        self.phase = Phase::Away { dropped, blind, heard: heard + 1, last_try: h.at, low: h.low };
        vec![Do::Connect]
    }

    /// When [`tick`](Self::tick) is next needed; None while nothing's going on.
    pub fn deadline(&self) -> Option<u64> {
        match self.phase {
            Phase::Here => None,
            Phase::Judging { dropped } => Some(dropped + JUDGE_MS),
            Phase::Away { dropped, blind, low, .. } => {
                let next = BLIND_MS.get(blind).filter(|_| !low).copied().unwrap_or(CHASE_FOR_MS);
                Some(dropped + next)
            }
            Phase::Left { dropped, .. } => Some(dropped + RESUME_WITHIN_MS),
            Phase::Settling { back, .. } => Some(back + SETTLE_MS),
        }
    }

    pub fn tick(&mut self, now: u64, s: &Signal) -> Vec<Do> {
        if self.deadline().is_none_or(|d| now < d) {
            return Vec::new();
        }
        match self.phase {
            Phase::Here => Vec::new(),
            Phase::Judging { dropped } => {
                let why = judge(s, self.model, dropped, now, self.asked, self.rescued);
                let low = s.of(self.model, dropped.saturating_sub(LOOK_BACK_MS), now).last().is_some_and(|h| h.low);
                match why {
                    Why::OutOfRange => {
                        self.phase = Phase::Away { dropped, blind: 1, heard: 0, last_try: now, low };
                        // Flat pods can't answer: wait to hear them instead.
                        if low {
                            vec![Do::Judged(why)]
                        } else {
                            vec![Do::Judged(why), Do::Connect]
                        }
                    }
                    _ => {
                        self.phase = Phase::Left { dropped, resume: why != Why::PutAway };
                        vec![Do::Judged(why)]
                    }
                }
            }
            Phase::Away { dropped, heard, low, .. } => {
                if now >= dropped + CHASE_FOR_MS {
                    self.phase = Phase::Here;
                    return vec![Do::GiveUp];
                }
                self.phase = Phase::Away { dropped, blind: blind_after(now - dropped), heard, last_try: now, low };
                vec![Do::Connect]
            }
            Phase::Left { .. } => {
                self.phase = Phase::Here;
                vec![Do::GiveUp]
            }
            Phase::Settling { dropped, back, resume } => {
                self.phase = Phase::Here;
                self.rescued = Some(back);
                let away_ms = back - dropped;
                if resume && away_ms <= RESUME_WITHIN_MS {
                    vec![Do::Resume { rewind_ms: s.rewind_ms(self.model, dropped), away_ms }]
                } else {
                    vec![Do::StayPaused { away_ms }]
                }
            }
        }
    }
}

/// The next blind try after `since` ms away.
fn blind_after(since: u64) -> usize {
    BLIND_MS.iter().position(|t| *t > since).unwrap_or(BLIND_MS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PODS: u16 = 0x0F20;

    fn h(at: u64, rssi: i16) -> Heard {
        Heard { at, model: PODS, rssi, stowed: false, low: false }
    }

    /// Adverts once a second at `rssi` from `from` to `to`.
    fn hear(s: &mut Signal, from: u64, to: u64, rssi: i16) {
        for t in (from..=to).step_by(1000) {
            s.push(h(t, rssi));
        }
    }

    /// Headphones that broadcast nothing: paused, asked back at growing
    /// intervals, and somebody's AirPods nearby change none of it.
    #[test]
    fn any_other_headphones() {
        let mut s = Signal::new();
        let mut r = Rescue::default();
        for t in 0..20 {
            s.push(h(t * 1_000, -50));
        }
        assert_eq!(r.dropped(20_000, Some(SILENT)), vec![Do::Pause]);
        assert_eq!(r.tick(20_000 + JUDGE_MS, &s), vec![Do::Judged(Why::OutOfRange), Do::Connect]);
        assert_eq!(r.heard(h(27_000, -40)), vec![]);
        assert_eq!(r.tick(28_000, &s), vec![Do::Connect]);
        r.back(60_000);
        assert_eq!(r.tick(60_000 + SETTLE_MS, &s), vec![Do::Resume { rewind_ms: 5_000, away_ms: 40_000 }]);
    }

    #[test]
    fn a_walk_with_the_trash() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        hear(&mut s, 0, 60_000, -60);
        // Out of earshot at 60 s; Windows notices at 70 s.
        assert_eq!(r.dropped(70_000, Some(PODS)), vec![Do::Pause]);
        assert_eq!(r.deadline(), Some(73_000));
        assert_eq!(r.tick(73_000, &s), vec![Do::Judged(Why::OutOfRange), Do::Connect]);
        assert!(r.listening());
        assert_eq!(r.tick(78_000, &s), vec![Do::Connect]);
        // Heard faintly, then properly.
        assert_eq!(r.heard(h(83_000, -88)), vec![]);
        assert_eq!(r.heard(h(84_000, -78)), vec![Do::Connect]);
        assert_eq!(r.heard(h(85_000, -70)), vec![], "one try at a time");
        r.back(88_000);
        assert_eq!(r.tick(89_000, &s), vec![], "still settling");
        // From the last advert before the gap, and a second more.
        assert_eq!(r.tick(89_500, &s), vec![Do::Resume { rewind_ms: 11_000, away_ms: 18_000 }]);
        assert_eq!(r.deadline(), None, "idle again: no wakeups");
    }

    #[test]
    fn back_in_the_room_before_windows_notices() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        hear(&mut s, 0, 30_000, -60);
        hear(&mut s, 42_000, 50_000, -62);
        r.dropped(50_000, Some(PODS));
        hear(&mut s, 51_000, 53_000, -60);
        // Near again, but the gap says it was a walk.
        assert_eq!(r.tick(53_000, &s), vec![Do::Judged(Why::OutOfRange), Do::Connect]);
        r.back(56_000);
        assert_eq!(r.tick(57_500, &s), vec![Do::Resume { rewind_ms: 21_000, away_ms: 6_000 }]);
    }

    #[test]
    fn disconnected_on_purpose_stays_disconnected() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        hear(&mut s, 0, 30_000, -60);
        r.dropped(30_500, Some(PODS));
        hear(&mut s, 31_000, 33_000, -60);
        assert_eq!(r.tick(33_500, &s), vec![Do::Judged(Why::LeftOnPurpose)]);
        assert!(!r.listening());
        assert_eq!(r.heard(h(40_000, -50)), vec![]);
        // Connected again by hand a little later: carries on.
        r.back(60_000);
        assert!(matches!(r.tick(61_500, &s)[..], [Do::Resume { .. }]));
    }

    #[test]
    fn the_users_own_disconnect_wins_over_a_bad_signal() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        hear(&mut s, 0, 20_000, -60);
        r.user_disconnected(29_000);
        r.dropped(30_000, Some(PODS));
        assert_eq!(r.tick(33_000, &s), vec![Do::Judged(Why::LeftOnPurpose)]);
    }

    #[test]
    fn disconnecting_again_after_a_rescue_is_respected() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        hear(&mut s, 0, 10_000, -60);
        r.dropped(20_000, Some(PODS));
        r.tick(23_000, &s);
        r.back(25_000);
        r.tick(26_500, &s);
        hear(&mut s, 25_000, 40_000, -60);
        r.dropped(40_000, Some(PODS));
        hear(&mut s, 41_000, 43_000, -60);
        assert_eq!(r.tick(43_000, &s), vec![Do::Judged(Why::LeftOnPurpose)]);
    }

    #[test]
    fn put_away_isnt_chased_or_resumed() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        hear(&mut s, 0, 10_000, -60);
        s.push(Heard { stowed: true, ..h(10_500, -58) });
        r.dropped(11_000, Some(PODS));
        assert_eq!(r.tick(14_000, &s), vec![Do::Judged(Why::PutAway)]);
        r.back(100_000);
        assert_eq!(r.tick(101_500, &s), vec![Do::StayPaused { away_ms: 89_000 }]);
        // Put away while being looked for.
        r.dropped(200_000, Some(PODS));
        r.tick(203_000, &s);
        assert_eq!(r.heard(Heard { stowed: true, ..h(210_000, -60) }), vec![Do::Judged(Why::PutAway)]);
    }

    #[test]
    fn flat_pods_get_no_blind_tries() {
        let mut s = Signal::default();
        let mut r = Rescue::default();
        s.push(Heard { low: true, ..h(1_000, -60) });
        r.dropped(2_000, Some(PODS));
        assert_eq!(r.tick(5_000, &s), vec![Do::Judged(Why::OutOfRange)]);
        assert_eq!(r.deadline(), Some(2_000 + CHASE_FOR_MS));
        assert_eq!(r.heard(h(60_000, -60)), vec![Do::Connect]);
    }

    #[test]
    fn too_long_away_stays_paused_then_gives_up() {
        let s = Signal::default();
        let mut r = Rescue::default();
        r.dropped(0, None);
        let mut tries = 0;
        while let Some(d) = r.deadline().filter(|d| *d <= RESUME_WITHIN_MS) {
            tries += r.tick(d, &s).iter().filter(|a| **a == Do::Connect).count();
        }
        assert_eq!(tries, BLIND_MS.len());
        let mut late = r.clone();
        late.back(RESUME_WITHIN_MS + 1);
        assert_eq!(
            late.tick(RESUME_WITHIN_MS + 1 + SETTLE_MS, &s),
            vec![Do::StayPaused { away_ms: RESUME_WITHIN_MS + 1 }]
        );
        assert_eq!(r.tick(CHASE_FOR_MS, &s), vec![Do::GiveUp]);
        assert!(!r.busy());
    }

    #[test]
    fn a_second_drop_while_settling_is_the_same_outage() {
        let s = Signal::default();
        let mut r = Rescue::default();
        r.dropped(0, None);
        r.back(1_000);
        assert_eq!(r.dropped(1_500, None), vec![]);
        assert_eq!(r.tick(BLIND_MS[0], &s), vec![Do::Connect]);
        r.back(9_000);
        assert_eq!(r.tick(10_500, &s), vec![Do::Resume { rewind_ms: 5_000, away_ms: 9_000 }]);
    }

    #[test]
    fn adverts_read() {
        let a = |left, right, cl, cr| Advert {
            model: PODS,
            left,
            right,
            case: None,
            charging_left: cl,
            charging_right: cr,
            charging_case: false,
        };
        assert!(Heard::new(0, -60, &a(Some(80), Some(80), true, true)).stowed);
        assert!(Heard::new(0, -60, &a(Some(80), None, true, false)).stowed);
        assert!(!Heard::new(0, -60, &a(Some(80), Some(70), true, false)).stowed, "one pod still in an ear");
        assert!(!Heard::new(0, -60, &a(Some(80), Some(70), false, false)).stowed);
        assert!(Heard::new(0, -60, &a(Some(20), Some(0), false, false)).low);
        assert!(!Heard::new(0, -60, &a(None, None, false, false)).low);
    }

    #[test]
    fn device_ids() {
        let id = r"{2}.\\?\bthenum#{0000110b-0000-1000-8000-00805f9b34fb}_vid&0001004c_pid&200f#8&1b2c3d4e&0&aabbccddeeff_c00000000";
        assert_eq!(model_of_device(id), Some(PODS));
        assert!(is_apple(id));
        assert!(!is_apple(r"{2}.\\?\bthenum#{0000110b-0000-1000-8000-00805f9b34fb}_vid&00010057_pid&0023#7"));
        assert_eq!(model_of_device("nothing"), Some(SILENT));
        assert_eq!(model_of_device(r"{2}.\\?\bthenum#{0000110b-0000-1000-8000-00805f9b34fb}_vid&0001004c#7"), None);
    }

    #[test]
    fn gaps_are_noticed_once_they_end() {
        let mut s = Signal::default();
        assert_eq!(s.push(h(1_000, -60)), None);
        assert_eq!(s.push(h(3_000, -60)), None);
        assert_eq!(s.push(Heard { model: 0x0A20, ..h(9_000, -60) }), None, "another device's");
        assert_eq!(s.push(h(10_000, -60)), Some(7_000));
    }
}
