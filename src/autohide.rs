//! The instant auto-hide state machine.
//!
//! Pure logic: the Windows layer feeds it events and shows or hides the bar
//! and the trigger window to match [`visibility`]. No timers, no animation:
//! every transition happens in the handler of the event that caused it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Bar hidden; the 1 px trigger window waits at the bar's edge.
    Hidden,
    /// Bar shown; mouse-leave tracking armed on it.
    Shown,
    /// Bar shown with a flyout or menu open; mouse-leave doesn't hide it.
    Held,
    /// An exclusive-fullscreen app (or, with the setting off, a borderless
    /// one) owns the monitor: no bar, no trigger window.
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The cursor touched the trigger window.
    TriggerMouseMove,
    /// `WM_MOUSELEAVE` on the bar. `above_or_off` is true when the cursor has
    /// left the bar towards the rest of the screen (above a bar at the
    /// bottom) or is off the bar's monitor.
    MouseLeave {
        above_or_off: bool,
    },
    FlyoutOpened,
    FlyoutClosed {
        cursor_over_bar: bool,
    },
    /// `ABN_FULLSCREENAPP(TRUE)`. `exclusive` comes from
    /// `SHQueryUserNotificationState == QUNS_RUNNING_D3D_FULL_SCREEN`.
    FullscreenEntered {
        exclusive: bool,
    },
    /// `ABN_FULLSCREENAPP(FALSE)`.
    FullscreenLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Setting `reveal_over_borderless`, default on.
    pub reveal_over_borderless: bool,
    /// The settings window or the Start menu is in front: the bar stays up.
    /// Fullscreen still wins.
    pub pinned: bool,
    /// Setting `stay_on_screen`: the bar is up unless something covers it.
    pub stay: bool,
    /// A program fills this monitor. Kept up to date only with `stay`; the
    /// bar then hides and reveals as it does without `stay`.
    pub covered: bool,
}

impl Policy {
    /// Whether the bar is up without being asked for.
    pub fn stays(&self) -> bool {
        self.stay && !self.covered
    }
}

impl Default for Policy {
    fn default() -> Self {
        Policy { reveal_over_borderless: true, pinned: false, stay: false, covered: false }
    }
}

/// The state after `event` arrives in `state`. While pinned, anything that
/// would hide the bar, or leave it to the mouse, holds it instead.
pub fn next(state: State, event: Event, policy: Policy) -> State {
    match step(state, event, policy) {
        State::Hidden | State::Shown if policy.pinned => State::Held,
        State::Hidden if policy.stays() => State::Shown,
        s => s,
    }
}

fn step(state: State, event: Event, policy: Policy) -> State {
    use Event::*;
    use State::*;
    match (state, event) {
        (Fullscreen, FullscreenLeft) => Hidden,
        (Fullscreen, _) => Fullscreen,

        (_, FullscreenEntered { exclusive }) => {
            if exclusive || !policy.reveal_over_borderless {
                Fullscreen
            } else if policy.stay && state == Shown {
                // It was up by itself, not because the mouse asked.
                Hidden
            } else {
                state
            }
        }
        (_, FullscreenLeft) => state,

        (Hidden, TriggerMouseMove) => Shown,
        (Hidden, _) => Hidden,

        (Shown, MouseLeave { above_or_off: true }) => Hidden,
        (Shown, FlyoutOpened) => Held,
        (Shown, _) => Shown,

        (Held, FlyoutClosed { cursor_over_bar: false }) => Hidden,
        (Held, FlyoutClosed { cursor_over_bar: true }) => Shown,
        (Held, _) => Held,
    }
}

/// What should be on screen in `state`: `(bar visible, trigger visible)`.
///
/// The trigger is hidden while the bar is up. It sits on the screen's last pixel
/// row, above the bar, and with both showing the cursor on that row was over the
/// trigger instead of the bar: the bar's mouse-leave tracking then fired at
/// once, was re-armed, fired again, and that endless stream of posted
/// messages starved every click (Windows serves posted messages before mouse
/// input).
pub fn visibility(state: State) -> (bool, bool) {
    match state {
        State::Hidden => (false, true),
        State::Shown | State::Held => (true, false),
        State::Fullscreen => (false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::Event::*;
    use super::State::*;
    use super::*;

    const ON: Policy = Policy { reveal_over_borderless: true, pinned: false, stay: false, covered: false };
    const OFF: Policy = Policy { reveal_over_borderless: false, ..ON };
    const PINNED: Policy = Policy { pinned: true, ..ON };
    const STAY: Policy = Policy { stay: true, ..ON };
    const COVERED: Policy = Policy { covered: true, ..STAY };

    #[test]
    fn staying_on_screen() {
        // Nothing the mouse or a panel does takes it down.
        assert_eq!(next(Shown, MouseLeave { above_or_off: true }, STAY), Shown);
        assert_eq!(next(Shown, FlyoutOpened, STAY), Held);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: false }, STAY), Shown);
        // Turning the setting on brings a hidden bar up.
        assert_eq!(next(Hidden, FullscreenLeft, STAY), Shown);
    }

    #[test]
    fn staying_gives_way_to_full_screen() {
        assert_eq!(next(Shown, FullscreenEntered { exclusive: true }, COVERED), Fullscreen);
        assert_eq!(
            next(Shown, FullscreenEntered { exclusive: false }, Policy { reveal_over_borderless: false, ..COVERED }),
            Fullscreen
        );
        // Over a borderless one it can still be called up, and goes again.
        assert_eq!(next(Shown, FullscreenEntered { exclusive: false }, COVERED), Hidden);
        assert_eq!(next(Hidden, TriggerMouseMove, COVERED), Shown);
        assert_eq!(next(Shown, MouseLeave { above_or_off: true }, COVERED), Hidden);
        // An open panel keeps it until it closes.
        assert_eq!(next(Held, FullscreenEntered { exclusive: false }, COVERED), Held);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: false }, COVERED), Hidden);
        // And it's back by itself afterwards.
        assert_eq!(next(Hidden, FullscreenLeft, STAY), Shown);
        assert_eq!(next(Fullscreen, FullscreenLeft, STAY), Shown);
    }

    #[test]
    fn reveal_and_hide() {
        assert_eq!(next(Hidden, TriggerMouseMove, ON), Shown);
        assert_eq!(next(Shown, MouseLeave { above_or_off: true }, ON), Hidden);
        // Leaving sideways but still level with the bar (e.g. a capture
        // ended) keeps it shown; the Windows layer re-arms tracking.
        assert_eq!(next(Shown, MouseLeave { above_or_off: false }, ON), Shown);
        // A stray trigger move while shown changes nothing.
        assert_eq!(next(Shown, TriggerMouseMove, ON), Shown);
    }

    #[test]
    fn held_by_flyout() {
        assert_eq!(next(Shown, FlyoutOpened, ON), Held);
        assert_eq!(next(Held, MouseLeave { above_or_off: true }, ON), Held);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: false }, ON), Hidden);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: true }, ON), Shown);
    }

    #[test]
    fn pinned_by_settings_or_start() {
        // Pinning raises a hidden bar, and nothing the mouse or a panel does
        // hides it.
        assert_eq!(next(Hidden, FlyoutOpened, PINNED), Held);
        assert_eq!(next(Shown, MouseLeave { above_or_off: true }, PINNED), Held);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: false }, PINNED), Held);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: true }, PINNED), Held);
        // Unpinned, it goes back to the mouse.
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: false }, ON), Hidden);
        assert_eq!(next(Held, FlyoutClosed { cursor_over_bar: true }, ON), Shown);
        // Exclusive fullscreen still clears it; it returns afterwards.
        assert_eq!(next(Held, FullscreenEntered { exclusive: true }, PINNED), Fullscreen);
        assert_eq!(next(Fullscreen, FlyoutOpened, PINNED), Fullscreen);
        assert_eq!(next(Fullscreen, FullscreenLeft, PINNED), Held);
    }

    #[test]
    fn exclusive_fullscreen_always_drops_out() {
        for p in [ON, OFF] {
            for s in [Hidden, Shown, Held] {
                assert_eq!(next(s, FullscreenEntered { exclusive: true }, p), Fullscreen);
            }
        }
        assert_eq!(next(Fullscreen, TriggerMouseMove, ON), Fullscreen);
        assert_eq!(next(Fullscreen, FullscreenLeft, ON), Hidden);
    }

    #[test]
    fn borderless_follows_setting() {
        assert_eq!(next(Hidden, FullscreenEntered { exclusive: false }, ON), Hidden);
        assert_eq!(next(Shown, FullscreenEntered { exclusive: false }, ON), Shown);
        assert_eq!(next(Hidden, FullscreenEntered { exclusive: false }, OFF), Fullscreen);
        // Leaving a borderless game we never dropped out for changes nothing.
        assert_eq!(next(Shown, FullscreenLeft, ON), Shown);
    }

    #[test]
    fn visibility_table() {
        assert_eq!(visibility(Hidden), (false, true));
        assert_eq!(visibility(Shown), (true, false));
        assert_eq!(visibility(Held), (true, false));
        assert_eq!(visibility(Fullscreen), (false, false));
    }
}
