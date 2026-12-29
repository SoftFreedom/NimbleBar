//! A remembered order for things the user arranges by dragging (app buttons
//! on the bar). Pure, so it's tested on any OS.

/// Sort `items` (by key) into the remembered `order`; keys it doesn't know
/// keep their current relative order after the known ones.
pub fn sort_by_order<T>(items: &mut [T], order: &[String], key: impl Fn(&T) -> String) {
    // Stable, which keeps unknown keys in their current order. Each key is
    // made once: this runs for every question about the row.
    items.sort_by_cached_key(|t| {
        let key = key(t);
        order.iter().position(|k| *k == key).unwrap_or(usize::MAX)
    });
}

/// Move `key` to position `index` among `current` (the keys as shown now, in
/// order, including `key`). Keys remembered from before but not shown now
/// keep their places at the end. Returns the new order to remember.
pub fn place(current: &[String], key: &str, index: usize, old: &[String]) -> Vec<String> {
    let mut v: Vec<String> = current.iter().filter(|k| k.as_str() != key).cloned().collect();
    v.insert(index.min(v.len()), key.to_string());
    v.extend(old.iter().filter(|k| !current.contains(k)).cloned());
    v
}

/// A spacer or divider between app buttons: its key in
/// the order is `divider:N` or `spacer:N`. `Some(true)`: a divider.
pub fn sep_kind(key: &str) -> Option<bool> {
    if key.starts_with("divider:") {
        Some(true)
    } else if key.starts_with("spacer:") {
        Some(false)
    } else {
        None
    }
}

/// The bar's row: the app buttons' keys (`slots`, already in order) with
/// the spacers and dividers the order holds put in among them, each where
/// the order has it.
pub fn merge(slots: &[String], order: &[String]) -> Vec<String> {
    let mut v: Vec<String> = slots.to_vec();
    v.extend(order.iter().filter(|k| sep_kind(k).is_some()).cloned());
    sort_by_order(&mut v, order, |k| k.clone());
    v
}

/// A key for a new spacer or divider, unlike any in `order`.
pub fn new_sep_key(order: &[String], divider: bool) -> String {
    let n = order
        .iter()
        .filter(|k| sep_kind(k).is_some())
        .filter_map(|k| k.split(':').nth(1)?.parse::<u32>().ok())
        .max()
        .map_or(1, |n| n + 1);
    format!("{}:{n}", if divider { "divider" } else { "spacer" })
}

/// Where app button `app` sits in `row` (keys, apps and separators): its
/// index there, or the row's end past the last app.
pub fn row_index_of_app(row: &[String], app: usize) -> usize {
    row.iter().enumerate().filter(|(_, k)| sep_kind(k).is_none()).nth(app).map_or(row.len(), |(i, _)| i)
}

pub fn parse(text: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !v.iter().any(|k| k == l) {
            v.push(l.to_string());
        }
    }
    v
}

pub fn format(order: &[String]) -> String {
    order.iter().map(|k| format!("{k}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn sorting_keeps_unknown_after_known() {
        let mut items = s(&["a", "b", "c", "d"]);
        sort_by_order(&mut items, &s(&["c", "a"]), |x| x.clone());
        assert_eq!(items, s(&["c", "a", "b", "d"]));
    }

    #[test]
    fn placing() {
        let old = s(&["gone", "a", "b"]);
        assert_eq!(place(&s(&["a", "b", "c"]), "c", 0, &old), s(&["c", "a", "b", "gone"]));
        assert_eq!(place(&s(&["a", "b", "c"]), "a", 9, &old), s(&["b", "c", "a", "gone"]));
        assert_eq!(place(&s(&["a", "b", "c"]), "a", 1, &[]), s(&["b", "a", "c"]));
    }

    #[test]
    fn separators_sit_among_the_apps() {
        let order = s(&["a", "divider:1", "b", "spacer:2", "c"]);
        assert_eq!(merge(&s(&["a", "b", "c", "d"]), &order), s(&["a", "divider:1", "b", "spacer:2", "c", "d"]));
        // An app that's gone leaves its separators where they were.
        assert_eq!(merge(&s(&["a", "c"]), &order), s(&["a", "divider:1", "spacer:2", "c"]));
        assert_eq!(new_sep_key(&order, true), "divider:3");
        assert_eq!(new_sep_key(&s(&["a"]), false), "spacer:1");
        let row = s(&["a", "divider:1", "b", "c"]);
        assert_eq!(row_index_of_app(&row, 1), 2);
        assert_eq!(row_index_of_app(&row, 5), 4);
        assert_eq!(sep_kind("app:x"), None);
    }

    #[test]
    fn file_round_trip() {
        let o = parse("x\n\ny\nx\n");
        assert_eq!(o, s(&["x", "y"]));
        assert_eq!(format(&o), "x\ny\n");
    }
}
