//! The one description of what is on a bar, a panel or the settings window:
//! each part's place, name, kind and value. The keyboard moves among these,
//! the focus mark is drawn around one, and a screen reader is told them.
//! Their rectangles are the ones the drawing and the mouse go by, so the
//! three can't come apart. A list is made when it's asked for and not kept.

use crate::edge::Rect;

/// Names a part for as long as it's there, wherever it moves. Never 0.
pub type Id = u32;

/// The id of the part of `kind` that `key` tells from the others.
pub fn id(kind: &str, key: impl std::fmt::Display) -> Id {
    // FNV-1a, kept positive: the number goes into a signed runtime id.
    let text = format!("{kind}\u{1}{key}");
    let h = text.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    (h & 0x7FFF_FFFF).max(1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Button,
    Slider,
    /// Something to read. Nothing happens on a press.
    Text,
    /// A box for a secret. It says that, and never what is in it.
    Password,
    /// A text box that is a window of its own.
    Edit,
    /// One of a few choices.
    Radio,
    /// One of the pages.
    Tab,
    /// A row or cell of a list.
    Row,
    Separator,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    None,
    /// A switch.
    On(bool),
    /// A slider: from, to and now, one step of an arrow key, and in words.
    Range { min: f64, max: f64, now: f64, step: f64, text: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub id: Id,
    /// In the window's own pixels.
    pub rect: Rect,
    pub role: Role,
    pub name: String,
    pub value: Value,
    /// Opens something: whether that is open now.
    pub expanded: Option<bool>,
    /// One of several: whether it's the one.
    pub chosen: Option<bool>,
    pub off: bool,
    /// Parts next to each other with the same number, other than 0, belong
    /// together: Tab goes past them all, arrows go through them.
    pub group: u32,
}

impl Part {
    pub fn new(id: Id, rect: impl Into<Rect>, role: Role, name: impl Into<String>) -> Part {
        Part { id, rect: rect.into(), role, name: name.into(), ..Part::default() }
    }
    pub fn value(self, value: Value) -> Part {
        Part { value, ..self }
    }
    pub fn on(self, on: bool) -> Part {
        self.value(Value::On(on))
    }
    pub fn percent(self, v: Option<f64>, step: f64) -> Part {
        let now = (v.unwrap_or(0.0) * 100.0).round();
        let text = if v.is_some() { format!("{now}%") } else { t!("Unknown").into() };
        self.value(Value::Range { min: 0.0, max: 100.0, now, step, text })
    }
    pub fn expanded(self, open: Option<bool>) -> Part {
        Part { expanded: open, ..self }
    }
    pub fn chosen(self, yes: bool) -> Part {
        Part { chosen: Some(yes), ..self }
    }
    pub fn off(self, off: bool) -> Part {
        Part { off, ..self }
    }
    pub fn group(self, group: u32) -> Part {
        Part { group, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

pub fn find(parts: &[Part], id: Id) -> Option<usize> {
    parts.iter().position(|p| p.id == id)
}

/// The next in the list from `at`, forwards or back, round the end if
/// `round`.
pub fn step(parts: &[Part], at: usize, back: bool, round: bool) -> Option<usize> {
    let n = parts.len();
    let (to, inside) = if back { (at + n - 1, at > 0) } else { (at + 1, at + 1 < n) };
    (n > 1 && (round || inside)).then(|| to % n)
}

/// Where Tab goes from `at`: past the rest of its group, to the chosen part
/// of the next one, or its first.
pub fn tab(parts: &[Part], at: Option<usize>, back: bool) -> Option<usize> {
    let mut stops: Vec<Vec<usize>> = Vec::new();
    for (n, p) in parts.iter().enumerate() {
        match stops.last_mut() {
            Some(s) if p.group != 0 && parts[s[0]].group == p.group => s.push(n),
            _ => stops.push(vec![n]),
        }
    }
    let n = stops.len();
    let to = match at.and_then(|at| stops.iter().position(|s| s.contains(&at))) {
        Some(k) => (k + if back { n - 1 } else { 1 }) % n,
        None if back => n.checked_sub(1)?,
        None => 0,
    };
    let s = stops.get(to)?;
    s.iter().copied().find(|&k| parts[k].chosen == Some(true)).or(s.first().copied())
}

/// The nearest part that way from `from`: one level with it before one that
/// is closer but off to the side.
pub fn beside(parts: &[Part], from: Rect, way: Way) -> Option<usize> {
    // How far apart two spans are, and how far apart their middles, doubled.
    let gap = |a: (i32, i32), b: (i32, i32)| (b.0 - a.1).max(a.0 - b.1).max(0) as i64;
    let skew = |a: (i32, i32), b: (i32, i32)| (b.0 + b.1 - a.0 - a.1) as i64;
    let far = |r: &Rect| {
        let (h, v) = (((from.left, from.right), (r.left, r.right)), ((from.top, from.bottom), (r.top, r.bottom)));
        let ((a, b), (c, d), back) = match way {
            Way::Left => (h, v, true),
            Way::Right => (h, v, false),
            Way::Up => (v, h, true),
            Way::Down => (v, h, false),
        };
        // Its middle has to be past this one's edge.
        let mid = b.0 + b.1;
        let there = if back { mid < a.0 * 2 } else { mid > a.1 * 2 };
        there.then(|| (gap(c, d) * 8 + gap(a, b), skew(c, d).abs()))
    };
    parts.iter().enumerate().filter_map(|(n, p)| Some((far(&p.rect)?, n))).min().map(|(_, n)| n)
}

/// The part nearest to where a part was that has gone.
pub fn nearest(parts: &[Part], to: Rect) -> Option<usize> {
    let mid = |r: &Rect| ((r.left + r.right) as i64, (r.top + r.bottom) as i64);
    let (x, y) = mid(&to);
    let far = |p: &Part| {
        let (a, b) = mid(&p.rect);
        (a - x).abs() + (b - y).abs()
    };
    parts.iter().enumerate().min_by_key(|(_, p)| far(p)).map(|(n, _)| n)
}

/// Which one a part is of its group, and of how many.
pub fn place(parts: &[Part], at: usize) -> Option<(i32, i32)> {
    let g = parts.get(at)?.group;
    if g == 0 {
        return None;
    }
    let of = |p: &[Part]| p.iter().filter(|p| p.group == g).count() as i32;
    Some((of(&parts[..=at]), of(parts)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(n: u32, x: i32, y: i32, group: u32) -> Part {
        Part::new(n, Rect::new(x, y, x + 10, y + 10), Role::Button, n.to_string()).group(group)
    }

    #[test]
    fn ids_differ_and_last() {
        assert_eq!(id("app", "a.exe"), id("app", "a.exe"));
        assert_ne!(id("app", 1), id("tray", 1));
        assert_ne!(id("a", "bc"), id("ab", "c"));
        assert!((0..2000).all(|n| (1..=0x7FFF_FFFF).contains(&id("x", n))));
    }

    #[test]
    fn steps_stop_at_the_end_or_go_round() {
        let p = vec![at(1, 0, 0, 0), at(2, 10, 0, 0), at(3, 20, 0, 0)];
        assert_eq!(
            (step(&p, 0, false, false), step(&p, 2, false, false), step(&p, 2, false, true)),
            (Some(1), None, Some(0))
        );
        assert_eq!(
            (step(&p, 2, true, false), step(&p, 0, true, false), step(&p, 0, true, true)),
            (Some(1), None, Some(2))
        );
        assert_eq!(step(&p[..1], 0, false, true), None);
    }

    #[test]
    fn tab_goes_from_group_to_group() {
        let mut p =
            vec![at(1, 0, 0, 1), at(2, 10, 0, 1), at(3, 20, 0, 0), at(4, 30, 0, 0), at(5, 40, 0, 2), at(6, 50, 0, 2)];
        p[5].chosen = Some(true);
        assert_eq!(tab(&p, None, false), Some(0));
        assert_eq!(tab(&p, Some(1), false), Some(2));
        assert_eq!(tab(&p, Some(2), false), Some(3));
        assert_eq!(tab(&p, Some(3), false), Some(5));
        assert_eq!(tab(&p, Some(4), false), Some(0));
        assert_eq!(tab(&p, Some(0), true), Some(5));
        assert_eq!(tab(&p, None, true), Some(5));
        assert_eq!(tab(&[], None, true), None);
    }

    #[test]
    fn arrows_go_to_what_is_beside() {
        // Two rows of three, the second a little to the right.
        let p: Vec<Part> =
            (0..6).map(|n| at(n + 1, (n as i32 % 3) * 12 + (n as i32 / 3) * 3, (n as i32 / 3) * 12, 0)).collect();
        assert_eq!(beside(&p, p[0].rect, Way::Right), Some(1));
        assert_eq!(beside(&p, p[1].rect, Way::Down), Some(4));
        assert_eq!(beside(&p, p[4].rect, Way::Up), Some(1));
        assert_eq!(beside(&p, p[2].rect, Way::Right), None);
        assert_eq!(beside(&p, p[0].rect, Way::Up), None);
        assert_eq!(nearest(&p, Rect::new(25, 13, 35, 23)), Some(5));
    }

    #[test]
    fn places_count_within_a_group() {
        let p = vec![at(1, 0, 0, 0), at(2, 10, 0, 7), at(3, 20, 0, 7)];
        assert_eq!((place(&p, 0), place(&p, 1), place(&p, 2)), (None, Some((1, 2)), Some((2, 2))));
    }
}
