//! The corner dead zone for hover panels.
//!
//! Moving from a button whose panel is open up to that panel, the pointer
//! can clip the top corner of the next button along. Hover panels switch at
//! once, so that clip would swap the panel away under the pointer. With the
//! dead zone on, the top corner of the button right beside the open panel's
//! own button, on the side facing it, is rounded off: while the pointer is
//! in that rounded-off piece the open panel stays, and as soon as it moves
//! further in, the new button's panel opens.
//!
//! The shape is a round-over: the part of the button's corner square that
//! lies outside a quarter circle of radius `r` touching the button's top and
//! side edges. The radius is clamped to the button's width and height, so
//! the button's centre is never dead.
//!
//! Everything here is in the bar's inner coordinates (`crate::edge`): "top"
//! is the side of the bar its panels open from, whichever edge it's on.

use crate::edge::Rect;

/// Which top corner faces the open panel's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
}

/// The radius actually used: the setting in pixels, no larger than the
/// button.
pub fn radius(r: i32, b: Rect) -> i32 {
    r.min(b.right - b.left).min(b.bottom - b.top).max(0)
}

/// Whether `(x, y)` is in the rounded-off corner of `b`.
pub fn contains(b: Rect, corner: Corner, r: i32, x: i32, y: i32) -> bool {
    let r = radius(r, b);
    if r == 0 || x < b.left || x >= b.right || y < b.top || y >= b.bottom {
        return false;
    }
    // Distance into the corner square, measured from the corner, using the
    // pixel's centre.
    let dx = match corner {
        Corner::TopLeft => (x - b.left) as f32 + 0.5,
        Corner::TopRight => (b.right - x) as f32 - 0.5,
    };
    let dy = (y - b.top) as f32 + 0.5;
    let r = r as f32;
    if dx >= r || dy >= r {
        return false;
    }
    let (cx, cy) = (r - dx, r - dy);
    cx * cx + cy * cy > r * r
}

/// The dead zone's outline, for the developer overlay: the arc from the
/// top edge to the side edge, as points in bar pixels.
pub fn arc(b: Rect, corner: Corner, r: i32, steps: usize) -> Vec<(f32, f32)> {
    let r = radius(r, b) as f32;
    let steps = steps.max(2);
    (0..=steps)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
            // From the top edge (a = 0) round to the side edge (a = π/2).
            let along = r - r * a.sin();
            let down = r - r * a.cos();
            let x = match corner {
                Corner::TopLeft => b.left as f32 + along,
                Corner::TopRight => b.right as f32 - along,
            };
            (x, b.top as f32 + down)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Rect = Rect { left: 100, top: 0, right: 144, bottom: 48 };

    #[test]
    fn the_very_corner_is_dead_and_the_centre_never_is() {
        assert!(contains(B, Corner::TopLeft, 40, 100, 0));
        assert!(contains(B, Corner::TopRight, 40, 143, 0));
        assert!(!contains(B, Corner::TopLeft, 40, 122, 24));
        // Even a radius far larger than the button leaves the centre live.
        assert!(!contains(B, Corner::TopLeft, 500, 122, 24));
    }

    #[test]
    fn a_climb_at_thirty_degrees_stays_dead_until_it_leaves_the_bar() {
        // Leaving the button on the right 22 px from its centre, rising one
        // pixel for every two along: it enters this button at y = 11.
        for step in 0..22 {
            let x = 143 - step;
            let y = 11 - step / 2;
            if y < 0 {
                break;
            }
            assert!(contains(B, Corner::TopRight, 40, x, y), "{x},{y}");
        }
    }

    #[test]
    fn only_the_facing_corner_and_nothing_below_the_round_over() {
        assert!(!contains(B, Corner::TopLeft, 40, 143, 0));
        assert!(!contains(B, Corner::TopLeft, 40, 100, 47));
        assert!(!contains(B, Corner::TopLeft, 0, 100, 0));
        assert!(!contains(B, Corner::TopLeft, 40, 99, 0));
    }

    #[test]
    fn the_arc_runs_from_the_top_edge_to_the_side() {
        let a = arc(B, Corner::TopLeft, 40, 8);
        assert_eq!(a.first().copied(), Some((140.0, 0.0)));
        let (x, y) = *a.last().unwrap();
        assert!((x - 100.0).abs() < 0.01 && (y - 40.0).abs() < 0.01);
    }
}
