//! Month grids for the clock's calendar panel. Pure date arithmetic on the
//! proleptic Gregorian calendar.

/// For a Windows that has no names to give (`win::locale`).
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if is_leap(y) => 29,
        _ => 28,
    }
}

/// Day of the week, 0 = Sunday (Sakamoto's method). `m` is 1 to 12.
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + T[m as usize - 1] + d as i32).rem_euclid(7)) as u32
}

/// `(year, month)` moved by `delta` months.
pub fn add_months(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let i = y * 12 + (m as i32 - 1) + delta;
    (i.div_euclid(12), (i.rem_euclid(12) + 1) as u32)
}

/// Six weeks of day numbers for the month; `None` outside it. Weeks start on
/// the day `first`, 0 for Sunday.
pub fn grid(y: i32, m: u32, first: u32) -> [[Option<u32>; 7]; 6] {
    let mut g = [[None; 7]; 6];
    let empty = ((weekday(y, m, 1) + 7 - first % 7) % 7) as usize;
    for d in 1..=days_in_month(y, m) {
        let i = empty + d as usize - 1;
        g[i / 7][i % 7] = Some(d);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays() {
        assert_eq!(weekday(2026, 12, 19), 6); // Saturday
        assert_eq!(weekday(2000, 1, 1), 6);
        assert_eq!(weekday(2024, 2, 29), 4);
    }

    #[test]
    fn months() {
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
        assert_eq!(add_months(2026, 6, -18), (2024, 12));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
    }

    #[test]
    fn december_2026() {
        let g = grid(2026, 12, 0);
        assert_eq!(g[0][2], Some(1)); // Tuesday the 1st
        assert_eq!(g[0][1], None);
        assert_eq!(g[4][4], Some(31));
        assert!(g[5].iter().all(|d| d.is_none()));
        let g = grid(2026, 12, 1); // from Monday
        assert_eq!((g[0][0], g[0][1], g[4][3]), (None, Some(1), Some(31)));
    }

    /// Whatever day weeks start on, each day is under its own heading and
    /// the longest month fits.
    #[test]
    fn every_first_day() {
        for first in 0..7 {
            for m in 1..=12 {
                let g = grid(2026, m, first);
                let days: Vec<u32> = g.iter().flatten().flatten().copied().collect();
                assert_eq!(days, (1..=days_in_month(2026, m)).collect::<Vec<_>>());
                for week in g {
                    for (col, d) in week.iter().enumerate() {
                        assert!(d.is_none_or(|d| weekday(2026, m, d) == (first + col as u32) % 7));
                    }
                }
            }
        }
    }
}
