//! Which app buttons are on the bar, and which are behind the "more" button,
//! when there are too many for it.
//!
//! The row is given at its narrowest (`placement::app_width`). While it all
//! fits, all of it is shown. When it doesn't, the last buttons go behind the
//! "more" button at the end of the row, and one place is kept for the app
//! that was used last among those: it's shown last, before the "more" button.
//! It stays there until another app from behind the button is used, so the
//! bar doesn't change each time the focus moves between apps already on it.

/// One thing in the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub len: i32,
    /// An app button; otherwise a spacer or divider.
    pub app: bool,
}

/// The row, split. Every number is a place in the row given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Split {
    /// In the order they're shown.
    pub shown: Vec<usize>,
    /// The last of `shown`, when it's there out of turn.
    pub pulled: Option<usize>,
    /// The apps behind the "more" button, in row order. Empty: no button.
    pub hidden: Vec<usize>,
}

/// Split `row` for `room` pixels, with a "more" button `more` long if one is
/// needed. `focused` is the app in front and `last` the one pulled forward
/// until now.
pub fn split(row: &[Cell], room: i32, more: i32, focused: Option<usize>, last: Option<usize>) -> Split {
    let room = room.max(0);
    let whole = prefix(row, room);
    let hidden = hidden_from(row, whole);
    if hidden.is_empty() {
        // Only spacers at the end can be missing.
        return Split { shown: (0..whole).collect(), ..Split::default() };
    }
    let room = (room - more).max(0);
    let kept = with(row, room, last);
    match focused {
        Some(f) if kept.hidden.contains(&f) => with(row, room, Some(f)),
        _ => kept,
    }
}

/// How many from the start fit in `room`.
fn prefix(row: &[Cell], room: i32) -> usize {
    let mut used = 0;
    row.iter()
        .take_while(|c| {
            used += c.len;
            used <= room
        })
        .count()
}

fn hidden_from(row: &[Cell], n: usize) -> Vec<usize> {
    (n..row.len()).filter(|&i| row[i].app).collect()
}

fn with(row: &[Cell], room: i32, keep: Option<usize>) -> Split {
    let mut n = prefix(row, room);
    let keep = keep.filter(|&k| k >= n && k < row.len() && row[k].app && row[k].len <= room);
    if let Some(k) = keep {
        n = prefix(row, room - row[k].len);
    }
    // A spacer or divider with nothing after it divides nothing.
    while n > 0 && !row[n - 1].app {
        n -= 1;
    }
    let mut hidden = hidden_from(row, n);
    hidden.retain(|&i| Some(i) != keep);
    Split { shown: (0..n).chain(keep).collect(), pulled: keep, hidden }
}

/// The panel's list of `n` apps: how many columns, and how many rows in the
/// longest, filled a column at a time. `most` is how many rows there is room
/// for.
pub fn list_shape(n: usize, most: usize) -> (usize, usize) {
    let cols = n.max(1).div_ceil(most.max(1));
    (cols, n.max(1).div_ceil(cols))
}

/// Where a button dropped on the bar goes in the row, counted without it.
/// `slot` counts the shown ones before it, also without it. Dropped at the
/// end, it goes after the last one shown in turn, so it stays on the bar.
pub fn drop_index(s: &Split, dragged: usize, slot: usize) -> usize {
    let turn: Vec<usize> = s.shown.iter().copied().filter(|&i| i != dragged && Some(i) != s.pulled).collect();
    let at = match turn.get(slot) {
        Some(&i) => i,
        None => turn.last().map_or(0, |i| i + 1),
    };
    at - (dragged < at) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: Cell = Cell { len: 30, app: true };
    const DIV: Cell = Cell { len: 16, app: false };

    #[test]
    fn everything_that_fits_is_shown() {
        let s = split(&[APP; 5], 150, 24, Some(4), Some(2));
        assert_eq!(s, Split { shown: vec![0, 1, 2, 3, 4], pulled: None, hidden: vec![] });
        assert_eq!(split(&[], 100, 24, None, None), Split::default());
        // One pixel short, and the "more" button needs its room too.
        let s = split(&[APP; 5], 149, 24, None, None);
        assert_eq!((s.shown, s.hidden), (vec![0, 1, 2, 3], vec![4]));
    }

    #[test]
    fn the_list_fills_its_columns_evenly() {
        assert_eq!(list_shape(5, 12), (1, 5));
        assert_eq!(list_shape(12, 12), (1, 12));
        assert_eq!(list_shape(13, 12), (2, 7));
        assert_eq!(list_shape(30, 12), (3, 10));
        assert_eq!(list_shape(0, 0), (1, 1));
    }

    #[test]
    fn the_focused_app_takes_the_last_place() {
        let s = split(&[APP; 10], 150, 24, Some(8), None);
        assert_eq!(s.shown, [0, 1, 2, 8]);
        assert_eq!(s.pulled, Some(8));
        assert_eq!(s.hidden, [3, 4, 5, 6, 7, 9]);
    }

    #[test]
    fn it_stays_until_another_hidden_one_is_used() {
        // Focus on one that's shown, or on nothing: no change.
        for f in [Some(1), Some(8), None] {
            assert_eq!(split(&[APP; 10], 150, 24, f, Some(8)).shown, [0, 1, 2, 8]);
        }
        assert_eq!(split(&[APP; 10], 150, 24, Some(5), Some(8)).shown, [0, 1, 2, 5]);
        // The one it pushed out counts as hidden.
        assert_eq!(split(&[APP; 10], 150, 24, Some(3), Some(8)).shown, [0, 1, 2, 3]);
        // Gone from the row altogether.
        assert_eq!(split(&[APP; 10], 150, 24, None, Some(12)).shown, [0, 1, 2, 3]);
    }

    #[test]
    fn dividers_never_end_the_row_or_cause_a_button() {
        let row = [APP, APP, DIV, APP, APP];
        // The two apps and the divider fit; the divider would end the row.
        let s = split(&row, 100, 24, None, None);
        assert_eq!((s.shown, s.hidden), (vec![0, 1], vec![3, 4]));
        // Only a spacer is left over: nothing to list, so no button.
        let s = split(&[APP, APP, DIV], 60, 24, None, None);
        assert_eq!((s.shown, s.hidden), (vec![0, 1], vec![]));
    }

    #[test]
    fn no_room_at_all() {
        for room in [-50, 0, 20] {
            let s = split(&[APP; 3], room, 24, Some(1), None);
            assert_eq!((s.shown, s.pulled, s.hidden), (vec![], None, vec![0, 1, 2]));
        }
    }

    #[test]
    fn dropping_without_overflow_is_the_slot_itself() {
        let s = split(&[APP, DIV, APP, APP], 500, 24, None, None);
        for dragged in 0..4 {
            for slot in 0..4 {
                assert_eq!(drop_index(&s, dragged, slot), slot, "{dragged} {slot}");
            }
        }
    }

    #[test]
    fn dropped_at_the_end_it_stays_on_the_bar() {
        // Shown: 0 1 2 8.
        let s = split(&[APP; 10], 150, 24, Some(8), None);
        // Button 0, before and after the one out of turn: after 2 both times.
        assert_eq!((drop_index(&s, 0, 2), drop_index(&s, 0, 3)), (2, 2));
        // The one out of turn, dropped last: after 2, so in its turn now.
        assert_eq!(drop_index(&s, 8, 3), 3);
        assert_eq!(drop_index(&s, 8, 0), 0);
    }
}
