//! Which edge of the screen the bar sits on, and all the geometry that
//! follows from it.
//!
//! The bar has two axes, whichever edge it's on. **Along** it (from the left
//! on a bar at the top or bottom, from the top on one at a side) is where its
//! parts are laid out one after the other. **Across** it is its thickness.
//! Code that lays out, draws or hit-tests the bar works in those two and asks
//! this module for the rectangle; nothing else knows which edge it is.
//!
//! Three sets of coordinates:
//!
//! - **screen**: as Windows gives them;
//! - **bar window**: pixels from the bar's own top-left corner;
//! - **inner**: along the bar, and how far from the side that faces the
//!   screen, where the panels open. At the bottom edge these are the bar
//!   window's own, so anything written for a bar at the bottom works at every
//!   edge through [`Edge::to_inner`] and [`Edge::from_inner`].

/// A rectangle in whole pixels: top-left inclusive, bottom-right exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.left + dx, self.top + dy, self.right + dx, self.bottom + dy)
    }
}

/// Setting `bar_edge`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

/// How a panel lines up with the button it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Centred on it.
    Centre,
    /// Ending where it ends: its right side, or its bottom on a side bar.
    End,
}

/// A button on a bar, for what opens from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub edge: Edge,
    /// The bar and its monitor, on the screen.
    pub bar: Rect,
    pub mon: Rect,
    /// In bar window coordinates.
    pub button: Rect,
}

impl Anchor {
    /// Where a `w` by `h` panel opens ([`Edge::panel`]).
    pub fn panel(&self, align: Align, w: i32, h: i32) -> Rect {
        self.edge.panel(self.bar, self.mon, self.button, align, w, h)
    }
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right];

    pub fn parse(s: &str) -> Option<Edge> {
        Edge::ALL.into_iter().find(|e| e.key().eq_ignore_ascii_case(s.trim()))
    }

    pub fn key(self) -> &'static str {
        match self {
            Edge::Bottom => "bottom",
            Edge::Top => "top",
            Edge::Left => "left",
            Edge::Right => "right",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Edge::Bottom => t!("Bottom"),
            Edge::Top => t!("Top"),
            Edge::Left => t!("Left"),
            Edge::Right => t!("Right"),
        }
    }

    /// The bar stands at a side of the screen.
    pub fn vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }

    // ----------------------------------------------------------- screen

    /// The strip `thick` pixels deep along this edge of `mon`: the bar, or
    /// one pixel deep, what waits for the pointer while the bar is hidden.
    pub fn strip(self, mon: Rect, thick: i32) -> Rect {
        match self {
            Edge::Bottom => Rect { top: mon.bottom - thick, ..mon },
            Edge::Top => Rect { bottom: mon.top + thick, ..mon },
            Edge::Left => Rect { right: mon.left + thick, ..mon },
            Edge::Right => Rect { left: mon.right - thick, ..mon },
        }
    }

    /// What's left of `area` clear of `bar`. An area that already stops at
    /// the bar (Windows keeps the bar's space) is left as it is.
    pub fn clear_of(self, area: Rect, bar: Rect) -> Rect {
        match self {
            Edge::Bottom => Rect { bottom: area.bottom.min(bar.top), ..area },
            Edge::Top => Rect { top: area.top.max(bar.bottom), ..area },
            Edge::Left => Rect { left: area.left.max(bar.right), ..area },
            Edge::Right => Rect { right: area.right.min(bar.left), ..area },
        }
    }

    /// Whether the work area `work` stops exactly where `bar` starts.
    pub fn is_kept(self, work: Rect, bar: Rect) -> bool {
        match self {
            Edge::Bottom => work.bottom == bar.top,
            Edge::Top => work.top == bar.bottom,
            Edge::Left => work.left == bar.right,
            Edge::Right => work.right == bar.left,
        }
    }

    /// Whether the point has left `bar` towards the rest of the screen,
    /// rather than past the screen's edge or along the bar.
    pub fn past(self, bar: Rect, x: i32, y: i32) -> bool {
        match self {
            Edge::Bottom => y < bar.top,
            Edge::Top => y >= bar.bottom,
            Edge::Left => x >= bar.right,
            Edge::Right => x < bar.left,
        }
    }

    /// `r` moved `by` pixels away from the bar's edge of the screen.
    pub fn away(self, r: Rect, by: i32) -> Rect {
        match self {
            Edge::Bottom => r.offset(0, -by),
            Edge::Top => r.offset(0, by),
            Edge::Left => r.offset(by, 0),
            Edge::Right => r.offset(-by, 0),
        }
    }

    /// Where a `w` by `h` panel opens: against the bar's inner side, lined up
    /// with `button` (bar window coordinates), kept on the monitor.
    pub fn panel(self, bar: Rect, mon: Rect, button: Rect, align: Align, w: i32, h: i32) -> Rect {
        let (from, to) = self.span(button);
        let (origin, lo, hi, len) =
            if self.vertical() { (bar.top, mon.top, mon.bottom, h) } else { (bar.left, mon.left, mon.right, w) };
        let at = match align {
            Align::Centre => (origin + (from + to) / 2 - len / 2).clamp(lo, (hi - len).max(lo)),
            Align::End => (origin + to).max(origin + len).min(hi) - len,
        };
        match self {
            Edge::Bottom => Rect::new(at, bar.top - h, at + w, bar.top),
            Edge::Top => Rect::new(at, bar.bottom, at + w, bar.bottom + h),
            Edge::Left => Rect::new(bar.right, at, bar.right + w, at + h),
            Edge::Right => Rect::new(bar.left - w, at, bar.left, at + h),
        }
    }

    /// The size of a panel with one part against the bar and another beyond
    /// it, away from the edge.
    pub fn stacked(self, near: (i32, i32), far: (i32, i32)) -> (i32, i32) {
        if self.vertical() {
            (near.0 + far.0, near.1.max(far.1))
        } else {
            (near.0.max(far.0), near.1 + far.1)
        }
    }

    /// Where the far part of a [`stacked`](Self::stacked) panel of size
    /// `panel` sits inside it, centred along the bar.
    pub fn far_part(self, panel: (i32, i32), far: (i32, i32)) -> Rect {
        let ((pw, ph), (w, h)) = (panel, far);
        let (x, y) = match self {
            Edge::Bottom => ((pw - w) / 2, 0),
            Edge::Top => ((pw - w) / 2, ph - h),
            Edge::Left => (pw - w, (ph - h) / 2),
            Edge::Right => (0, (ph - h) / 2),
        };
        Rect::new(x, y, x + w, y + h)
    }

    // ------------------------------------------------------- bar window

    /// How long the bar is on a monitor.
    pub fn length(self, mon: Rect) -> i32 {
        if self.vertical() {
            mon.height()
        } else {
            mon.width()
        }
    }

    /// The part of the bar `len` long from `from`, between `a` and `b` across
    /// it, in bar window coordinates.
    pub fn rect(self, from: i32, len: i32, a: i32, b: i32) -> Rect {
        if self.vertical() {
            Rect::new(a, from, b, from + len)
        } else {
            Rect::new(from, a, from + len, b)
        }
    }

    /// Where a rectangle starts and ends along the bar.
    pub fn span(self, r: Rect) -> (i32, i32) {
        if self.vertical() {
            (r.top, r.bottom)
        } else {
            (r.left, r.right)
        }
    }

    /// The point's place along the bar.
    pub fn along(self, x: i32, y: i32) -> i32 {
        if self.vertical() {
            y
        } else {
            x
        }
    }

    // ------------------------------------------------------------ inner

    /// A bar window pixel in inner coordinates, on a bar `thick` deep.
    pub fn point_to_inner(self, thick: i32, x: i32, y: i32) -> (i32, i32) {
        match self {
            Edge::Bottom => (x, y),
            Edge::Top => (x, thick - 1 - y),
            Edge::Left => (y, thick - 1 - x),
            Edge::Right => (y, x),
        }
    }

    /// A bar window rectangle in inner coordinates.
    pub fn to_inner(self, thick: i32, r: Rect) -> Rect {
        match self {
            Edge::Bottom => r,
            Edge::Top => Rect::new(r.left, thick - r.bottom, r.right, thick - r.top),
            Edge::Left => Rect::new(r.top, thick - r.right, r.bottom, thick - r.left),
            Edge::Right => Rect::new(r.top, r.left, r.bottom, r.right),
        }
    }

    /// And back.
    pub fn from_inner(self, thick: i32, r: Rect) -> Rect {
        match self {
            Edge::Bottom | Edge::Top => self.to_inner(thick, r),
            Edge::Left => Rect::new(thick - r.bottom, r.left, thick - r.top, r.right),
            Edge::Right => Rect::new(r.top, r.left, r.bottom, r.right),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A second monitor, so nothing passes by starting at 0,0.
    const MON: Rect = Rect::new(100, 50, 2020, 1130);
    const H: i32 = 48;

    #[test]
    fn names_read_and_write() {
        for e in Edge::ALL {
            assert_eq!(Edge::parse(e.key()), Some(e));
        }
        assert_eq!(Edge::parse(" Top "), Some(Edge::Top));
        assert_eq!(Edge::parse("middle"), None);
        assert_eq!(Edge::default(), Edge::Bottom);
    }

    #[test]
    fn the_bar_and_its_trigger_lie_on_the_edge() {
        assert_eq!(Edge::Bottom.strip(MON, H), Rect::new(100, 1082, 2020, 1130));
        assert_eq!(Edge::Bottom.strip(MON, 1), Rect::new(100, 1129, 2020, 1130));
        assert_eq!(Edge::Top.strip(MON, H), Rect::new(100, 50, 2020, 98));
        assert_eq!(Edge::Left.strip(MON, H), Rect::new(100, 50, 148, 1130));
        assert_eq!(Edge::Right.strip(MON, 1), Rect::new(2019, 50, 2020, 1130));
    }

    #[test]
    fn space_kept_and_left() {
        for e in Edge::ALL {
            let bar = e.strip(MON, H);
            let left = e.clear_of(MON, bar);
            assert!(e.is_kept(left, bar) && !e.is_kept(MON, bar), "{e:?}");
            // Already clear of the bar: not made smaller a second time.
            assert_eq!(e.clear_of(left, bar), left);
        }
    }

    #[test]
    fn leaving_towards_the_screen() {
        for (e, inside, on_bar) in [
            (Edge::Bottom, (500, 1081), (500, 1082)),
            (Edge::Top, (500, 98), (500, 97)),
            (Edge::Left, (148, 500), (147, 500)),
            (Edge::Right, (1971, 500), (1972, 500)),
        ] {
            let bar = e.strip(MON, H);
            assert!(e.past(bar, inside.0, inside.1), "{e:?}");
            assert!(!e.past(bar, on_bar.0, on_bar.1), "{e:?}");
        }
    }

    /// The placement panels had when the bar could only be at the bottom.
    #[test]
    fn bottom_panels_are_where_they_always_were() {
        let bar = Edge::Bottom.strip(MON, H);
        for (l, r) in [(0, 44), (700, 744), (1876, 1920)] {
            let a = Rect::new(l, 0, r, H);
            for (w, h) in [(400, 300), (96, 210), (2500, 200)] {
                let left = (bar.left + (l + r) / 2 - w / 2).clamp(MON.left, (MON.right - w).max(MON.left));
                assert_eq!(
                    Edge::Bottom.panel(bar, MON, a, Align::Centre, w, h),
                    Rect::new(left, bar.top - h, left + w, bar.top)
                );
                let right = (bar.left + r).max(bar.left + w).min(MON.right);
                assert_eq!(
                    Edge::Bottom.panel(bar, MON, a, Align::End, w, h),
                    Rect::new(right - w, bar.top - h, right, bar.top)
                );
            }
        }
    }

    #[test]
    fn panels_open_away_from_the_edge_and_stay_on_the_monitor() {
        for e in Edge::ALL {
            let bar = e.strip(MON, H);
            for from in [0, 400, e.length(MON) - 44] {
                for align in [Align::Centre, Align::End] {
                    let p = e.panel(bar, MON, e.rect(from, 44, 0, H), align, 300, 200);
                    assert_eq!((p.width(), p.height()), (300, 200));
                    assert!(
                        p.left >= MON.left && p.right <= MON.right && p.top >= MON.top && p.bottom <= MON.bottom,
                        "{e:?} {p:?}"
                    );
                    // Touching the bar, not over it.
                    assert!(e.is_kept(p, bar), "{e:?} {p:?}");
                }
            }
        }
        let top = Edge::Top.panel(Edge::Top.strip(MON, H), MON, Rect::new(700, 0, 744, H), Align::End, 400, 300);
        assert_eq!(top, Rect::new(444, 98, 844, 398));
    }

    #[test]
    fn a_part_beyond_another_leaves_the_near_one_in_place() {
        let (near, far) = ((200, 60), (500, 180));
        for e in Edge::ALL {
            let bar = e.strip(MON, H);
            for from in [0, 600, e.length(MON) - 44] {
                let b = e.rect(from, 44, 0, H);
                let small = e.panel(bar, MON, b, Align::Centre, near.0, near.1);
                let size = e.stacked(near, far);
                let big = e.panel(bar, MON, b, Align::Centre, size.0, size.1);
                // The grown panel still holds the near part where it was.
                assert!(
                    small.left >= big.left
                        && small.right <= big.right
                        && small.top >= big.top
                        && small.bottom <= big.bottom,
                    "{e:?}"
                );
                let f = e.far_part(size, far).offset(big.left, big.top);
                let apart =
                    f.right <= small.left || f.left >= small.right || f.bottom <= small.top || f.top >= small.bottom;
                assert!(apart, "{e:?} {f:?} {small:?}");
            }
        }
    }

    #[test]
    fn along_and_across() {
        assert_eq!(Edge::Bottom.rect(10, 44, 0, H), Rect::new(10, 0, 54, H));
        assert_eq!(Edge::Left.rect(10, 44, 0, H), Rect::new(0, 10, H, 54));
        for e in Edge::ALL {
            assert_eq!(e.span(e.rect(10, 44, 0, H)), (10, 54));
        }
        assert_eq!((Edge::Top.along(3, 7), Edge::Right.along(3, 7)), (3, 7));
        assert_eq!((Edge::Top.length(MON), Edge::Right.length(MON)), (1920, 1080));
    }

    #[test]
    fn inner_coordinates_start_at_the_side_the_panels_are_on() {
        let r = Rect::new(10, 5, 54, 20);
        assert_eq!(Edge::Bottom.to_inner(H, r), r);
        assert_eq!(Edge::Bottom.point_to_inner(H, 10, 5), (10, 5));
        for e in Edge::ALL {
            assert_eq!(e.from_inner(H, e.to_inner(H, r)), r, "{e:?}");
            // A pixel and its rectangle agree.
            let (x, y) = e.point_to_inner(H, r.left, r.top);
            let i = e.to_inner(H, Rect::new(r.left, r.top, r.left + 1, r.top + 1));
            assert_eq!((i.left, i.top), (x, y), "{e:?}");
        }
        // The bottom row of a bar at the top is its inner side.
        assert_eq!(Edge::Top.point_to_inner(H, 10, H - 1), (10, 0));
        assert_eq!(Edge::Left.point_to_inner(H, H - 1, 10), (10, 0));
        assert_eq!(Edge::Right.point_to_inner(H, 0, 10), (10, 0));
    }
}
