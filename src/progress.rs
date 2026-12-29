//! The progress an app shows on its taskbar button (`ITaskbarList3`): what
//! its windows said, and what the one button for them all shows.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    #[default]
    None,
    /// Busy, with no telling how far along.
    Busy,
    Normal,
    Paused,
    Error,
}

/// One window's progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub state: State,
    /// In hundredths. Finer steps wouldn't show, and an app may send
    /// hundreds a second.
    pub done: u8,
}

/// What an app said about one of its windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// How far along, of 65536.
    Value(u32),
    /// `TBPFLAG`.
    State(u32),
}

impl Progress {
    /// As Windows documents it: a value starts the progress of a window that
    /// had none or was only busy, and keeps a paused or failed one so.
    pub fn on(self, said: Said) -> Progress {
        match said {
            Said::Value(v) => Progress {
                state: self.state.max(State::Normal),
                done: ((v.min(0x10000) * 100 + 0x8000) / 0x10000) as u8,
            },
            Said::State(flags) => {
                let state = match flags {
                    f if f & 4 != 0 => State::Error,
                    f if f & 8 != 0 => State::Paused,
                    f if f & 2 != 0 => State::Normal,
                    f if f & 1 != 0 => State::Busy,
                    _ => return Progress::default(),
                };
                Progress { state, ..self }
            }
        }
    }
}

/// What a button shows for all its windows: the one most in need of a look
/// (failed, then paused), and of several alike the one with most left to do.
pub fn of_button(windows: impl Iterator<Item = Progress>) -> Progress {
    windows.max_by_key(|p| (p.state, 100 - p.done)).unwrap_or_default()
}

/// The lit part of a progress line `len` long: where it starts and how long
/// it is. A busy one's is its middle third, and stands still: the bar draws
/// nothing by the clock.
pub fn lit(p: Progress, len: i32) -> (i32, i32) {
    match p.state {
        State::None => (0, 0),
        State::Busy => (len / 3, len - len / 3 * 2),
        _ => (0, len * p.done as i32 / 100),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(said: &[Said]) -> Progress {
        said.iter().fold(Progress::default(), |p, s| p.on(*s))
    }

    #[test]
    fn values_and_states() {
        use Said::Value;
        assert_eq!(after(&[Value(0x4000)]), Progress { state: State::Normal, done: 25 });
        assert_eq!(after(&[Said::State(1)]).state, State::Busy);
        assert_eq!(after(&[Said::State(1), Value(0x8000)]), Progress { state: State::Normal, done: 50 });
        assert_eq!(
            after(&[Value(0x8000), Said::State(8), Value(0xFFFF)]),
            Progress { state: State::Paused, done: 100 }
        );
        assert_eq!(after(&[Value(0x8000), Said::State(4)]), Progress { state: State::Error, done: 50 });
        assert_eq!(after(&[Value(0x8000), Said::State(0)]), Progress::default());
        assert_eq!(after(&[Value(u32::MAX)]).done, 100);
    }

    #[test]
    fn one_button_for_many_windows() {
        let p = |state, done| Progress { state, done };
        assert_eq!(
            of_button([p(State::None, 0), p(State::Normal, 80), p(State::Normal, 20)].into_iter()),
            p(State::Normal, 20)
        );
        assert_eq!(of_button([p(State::Error, 80), p(State::Normal, 20)].into_iter()).state, State::Error);
        assert_eq!(of_button([].into_iter()), Progress::default());
    }

    #[test]
    fn the_lit_part() {
        assert_eq!(lit(Progress { state: State::Normal, done: 50 }, 40), (0, 20));
        assert_eq!(lit(Progress { state: State::Busy, done: 0 }, 30), (10, 10));
        assert_eq!(lit(Progress::default(), 30), (0, 0));
    }
}
