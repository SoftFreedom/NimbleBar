//! Groundwork for the settings window's Tray tab: every
//! tray app NimbleBar has seen is remembered, with where it goes (taskbar,
//! overflow, or hidden even while running), an optional group that keeps
//! icons side by side (or behind their own arrow), and when it was last seen.
//!
//! File format, one tab-separated line each, in display order:
//! `group\t<name>\t<collapsed 0|1>` and
//! `icon\t<bar|overflow|hidden>\t<group or ->\t<last seen, unix s>\t<key>\t<name>`,
//! then for icons with a custom look `look\t<key>\t<dim %>\t<image file or ->`,
//! and for one copy of an app's icon among several
//! `only\t<key>\t<which>\t<image file>`, where `<which>` is
//! what tells that copy apart (`tray::instance_of`).
//! The older `show <key>` / `hide <key>` lines still read.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Bar,
    Overflow,
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub key: String,
    pub name: String,
    pub place: Place,
    pub group: Option<String>,
    pub last_seen: u64,
    /// An .ico or .png drawn instead of the app's own icon (a dimmer
    /// version of a bright one, say).
    pub custom: Option<String>,
    /// Percent to darken the icon by (0 = as it is).
    pub dim: u8,
}

/// The most an icon can be dimmed, so it never disappears.
pub const MAX_DIM: u8 = 80;
/// A per-icon dim of this means "never dim", even when all tray icons are
/// dimmed; 0 means "as all tray icons".
pub const NEVER_DIM: u8 = 255;

fn clamp_dim(d: u8) -> u8 {
    if d == NEVER_DIM {
        d
    } else {
        d.min(MAX_DIM)
    }
}

/// An icon's dim once the setting for all tray icons is applied.
pub fn effective_dim(own: u8, all: u8) -> u8 {
    match own {
        0 => all,
        NEVER_DIM => 0,
        d => d,
    }
}

impl Known {
    fn new(key: &str, name: &str, place: Place) -> Known {
        Known { key: key.into(), name: name.into(), place, group: None, last_seen: 0, custom: None, dim: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// Shown on the bar as one arrow that opens its icons.
    pub collapsed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub icons: Vec<Known>,
    pub groups: Vec<Group>,
    /// `(key, which, image)`: an image for one copy of an app's icon.
    pub only: Vec<(String, String, String)>,
}

impl Layout {
    pub fn parse(text: &str) -> Layout {
        let mut l = Layout::default();
        let mut looks: Vec<(String, u8, Option<String>)> = Vec::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let place = |s: &str| match s {
                "overflow" | "hide" => Place::Overflow,
                "hidden" => Place::Hidden,
                _ => Place::Bar,
            };
            match f.as_slice() {
                ["group", name, collapsed] if !name.is_empty() => {
                    l.groups.push(Group { name: name.to_string(), collapsed: *collapsed == "1" })
                }
                ["icon", p, g, seen, key, name] if !key.is_empty() => l.push(Known {
                    group: (*g != "-" && !g.is_empty()).then(|| g.to_string()),
                    last_seen: seen.parse().unwrap_or(0),
                    ..Known::new(key, name, place(p))
                }),
                ["only", key, which, file] if !key.is_empty() && !which.is_empty() && !file.is_empty() => {
                    l.only.push((key.to_string(), which.to_string(), file.to_string()))
                }
                ["look", key, dim, file] => looks.push((
                    key.to_string(),
                    clamp_dim(dim.parse::<u8>().unwrap_or(0)),
                    (*file != "-" && !file.is_empty()).then(|| file.to_string()),
                )),
                [old] => {
                    if let Some((kind, key)) = old.trim().split_once(' ') {
                        if kind == "show" || kind == "hide" {
                            l.push(Known::new(key.trim(), "", place(kind)));
                        }
                    }
                }
                _ => {}
            }
        }
        for (key, dim, file) in looks {
            if let Some(i) = l.icons.iter_mut().find(|i| i.key == key) {
                i.dim = dim;
                i.custom = file;
            }
        }
        l
    }

    fn push(&mut self, k: Known) {
        if !k.key.is_empty() && !self.icons.iter().any(|i| i.key == k.key) {
            self.icons.push(k);
        }
    }

    pub fn format(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let mut out = String::new();
        for g in &self.groups {
            out += &format!("group\t{}\t{}\n", clean(&g.name), if g.collapsed { 1 } else { 0 });
        }
        for i in &self.icons {
            let p = match i.place {
                Place::Bar => "bar",
                Place::Overflow => "overflow",
                Place::Hidden => "hidden",
            };
            out += &format!(
                "icon\t{p}\t{}\t{}\t{}\t{}\n",
                i.group.as_deref().map(clean).unwrap_or("-".into()),
                i.last_seen,
                clean(&i.key),
                clean(&i.name)
            );
        }
        for i in self.icons.iter().filter(|i| i.dim > 0 || i.custom.is_some()) {
            out += &format!(
                "look\t{}\t{}\t{}\n",
                clean(&i.key),
                clamp_dim(i.dim),
                i.custom.as_deref().map(clean).unwrap_or("-".into())
            );
        }
        for (key, which, file) in &self.only {
            out += &format!("only\t{}\t{}\t{}\n", clean(key), clean(which), clean(file));
        }
        out
    }

    /// Note that `key` is running now, adding it on the bar if it's new.
    pub fn seen(&mut self, key: &str, name: &str, now: u64) {
        match self.icons.iter_mut().find(|i| i.key == key) {
            Some(i) => {
                i.last_seen = now;
                if !name.is_empty() {
                    i.name = name.to_string();
                }
            }
            None => self.icons.push(Known { last_seen: now, ..Known::new(key, name, Place::Bar) }),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Known> {
        self.icons.iter().find(|i| i.key == key)
    }

    /// An icon's custom image (`None`: the app's own) and dim percent.
    pub fn set_look(&mut self, key: &str, custom: Option<String>, dim: u8) {
        if let Some(i) = self.icons.iter_mut().find(|i| i.key == key) {
            i.custom = custom.filter(|c| !c.trim().is_empty());
            i.dim = clamp_dim(dim);
        }
    }

    /// The image for the copy of `key` told apart by `which`, if one is set.
    pub fn only_for(&self, key: &str, which: &str) -> Option<&str> {
        self.only.iter().find(|(k, w, _)| k == key && w == which).map(|(_, _, f)| f.as_str())
    }

    /// Whether any copy of `key` has an image of its own.
    pub fn has_only(&self, key: &str) -> bool {
        self.only.iter().any(|(k, _, _)| k == key)
    }

    /// Set (or with `None` clear) the image for one copy of `key`.
    pub fn set_only(&mut self, key: &str, which: &str, file: Option<String>) {
        self.only.retain(|(k, w, _)| !(k == key && w == which));
        if let Some(f) = file.filter(|f| !f.trim().is_empty()) {
            self.only.push((key.to_string(), which.to_string(), f));
        }
    }

    pub fn set_place(&mut self, key: &str, place: Place) {
        if let Some(i) = self.icons.iter_mut().find(|i| i.key == key) {
            i.place = place;
        }
    }

    /// Put every icon on the bar or behind the arrow, as `shown` says for its
    /// key. Hidden ones stay hidden, and nothing else about any changes.
    pub fn match_places(&mut self, shown: impl Fn(&str) -> bool) {
        for i in self.icons.iter_mut().filter(|i| i.place != Place::Hidden) {
            i.place = if shown(&i.key) { Place::Bar } else { Place::Overflow };
        }
    }

    /// Put `key` in group `group` (`None`: no group), creating the group if
    /// it's new and dropping groups left empty.
    pub fn set_group(&mut self, key: &str, group: Option<&str>) {
        if let Some(i) = self.icons.iter_mut().find(|i| i.key == key) {
            i.group = group.map(str::to_string);
        }
        if let Some(g) = group {
            if !self.groups.iter().any(|x| x.name == g) {
                self.groups.push(Group { name: g.to_string(), collapsed: false });
            }
        }
        let used: Vec<String> = self.icons.iter().filter_map(|i| i.group.clone()).collect();
        self.groups.retain(|g| used.contains(&g.name));
    }

    /// The first unused "Group N" name.
    pub fn new_group_name(&self) -> String {
        (1..).map(|n| tf!("Group {n}", n = n)).find(|n| !self.groups.iter().any(|g| &g.name == n)).unwrap_or_default()
    }

    pub fn set_collapsed(&mut self, group: &str, collapsed: bool) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.name == group) {
            g.collapsed = collapsed;
        }
    }

    /// Forget an icon that isn't running (the settings window's Forget).
    pub fn forget(&mut self, key: &str) {
        self.icons.retain(|i| i.key != key);
        self.set_group("", None);
    }

    /// Keep the stored order the same as the display order.
    fn normalise(&mut self) {
        let keys: Vec<String> = self.order().iter().map(|k| k.key.clone()).collect();
        self.icons.sort_by_key(|i| keys.iter().position(|k| *k == i.key).unwrap_or(usize::MAX));
    }

    /// Move `key` one step earlier (`-1`) or later (`1`) in the display
    /// order. A group counts as one step for icons outside it; an icon in a
    /// group moves among the group's own icons.
    pub fn move_step(&mut self, key: &str, delta: i32) {
        self.normalise();
        let Some(me) = self.get(key).cloned() else { return };
        let keys: Vec<String> = self.icons.iter().map(|i| i.key.clone()).collect();
        if let Some(g) = &me.group {
            let members: Vec<&String> =
                keys.iter().filter(|k| self.get(k).and_then(|i| i.group.as_ref()) == Some(g)).collect();
            let Some(p) = members.iter().position(|k| **k == key) else { return };
            let q = p as i64 + delta as i64;
            if q < 0 || q as usize >= members.len() {
                return;
            }
            let (a, b) = (members[p].clone(), members[q as usize].clone());
            let ia = self.icons.iter().position(|i| i.key == a).unwrap_or(0);
            let ib = self.icons.iter().position(|i| i.key == b).unwrap_or(0);
            self.icons.swap(ia, ib);
            return;
        }
        // Units: a lone icon, or a whole group.
        let mut units: Vec<Vec<String>> = Vec::new();
        for k in &keys {
            let g = self.get(k).and_then(|i| i.group.clone());
            match units.last_mut() {
                Some(u) if g.is_some() && self.get(&u[0]).and_then(|i| i.group.clone()) == g => u.push(k.clone()),
                _ => units.push(vec![k.clone()]),
            }
        }
        let Some(u) = units.iter().position(|u| u.len() == 1 && u[0] == key) else { return };
        let t = u as i64 + delta as i64;
        if t < 0 || t as usize >= units.len() {
            return;
        }
        units.swap(u, t as usize);
        let order: Vec<String> = units.into_iter().flatten().collect();
        self.icons.sort_by_key(|i| order.iter().position(|k| *k == i.key).unwrap_or(usize::MAX));
    }

    /// Give `key` `place` and put it just before `before`, or just after
    /// `after`, or at the end (dragging on the bar).
    pub fn place_at(&mut self, key: &str, place: Place, before: Option<&str>, after: Option<&str>) {
        let Some(from) = self.icons.iter().position(|i| i.key == key) else { return };
        let mut item = self.icons.remove(from);
        item.place = place;
        let at = match (before, after) {
            (Some(b), _) => self.icons.iter().position(|i| i.key == b),
            (_, Some(a)) => self.icons.iter().position(|i| i.key == a).map(|p| p + 1),
            _ => None,
        };
        let at = at.unwrap_or(self.icons.len());
        self.icons.insert(at, item);
    }

    /// Display order: file order, except that a group's icons follow its
    /// first member so they always sit together.
    pub fn order(&self) -> Vec<&Known> {
        let mut out: Vec<&Known> = Vec::new();
        for i in &self.icons {
            if out.iter().any(|o| o.key == i.key) {
                continue;
            }
            match &i.group {
                Some(g) => out.extend(self.icons.iter().filter(|j| j.group.as_deref() == Some(g))),
                None => out.push(i),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_windows_moves_icons_and_nothing_else() {
        let mut l = Layout::default();
        for k in ["a", "b", "c"] {
            l.seen(k, k, 1);
        }
        l.set_place("b", Place::Overflow);
        l.set_place("c", Place::Hidden);
        l.set_look("a", Some("a.png".into()), 40);
        l.match_places(|k| k != "a");
        let places: Vec<Place> = l.icons.iter().map(|i| i.place).collect();
        assert_eq!(places, [Place::Overflow, Place::Bar, Place::Hidden]);
        let a = l.get("a").unwrap();
        assert_eq!((a.custom.as_deref(), a.dim), (Some("a.png"), 40));
    }

    #[test]
    fn reads_old_and_new() {
        let l = Layout::parse("show a|1\nhide b|2\n");
        assert_eq!(l.icons.len(), 2);
        assert_eq!(l.icons[1].place, Place::Overflow);
        let mut l = l;
        l.groups.push(Group { name: "Games".into(), collapsed: true });
        l.seen("steam|1", "Steam", 100);
        l.icons[0].group = Some("Games".into());
        l.icons[2].group = Some("Games".into());
        l.icons[1].place = Place::Hidden;
        let again = Layout::parse(&l.format());
        assert_eq!(again, l);
        let order: Vec<&str> = again.order().iter().map(|k| k.key.as_str()).collect();
        assert_eq!(order, ["a|1", "steam|1", "b|2"]);
    }

    fn three() -> Layout {
        let mut l = Layout::default();
        for k in ["a", "b", "c", "d"] {
            l.seen(k, k, 1);
        }
        l
    }

    fn keys(l: &Layout) -> Vec<String> {
        l.order().iter().map(|k| k.key.clone()).collect()
    }

    #[test]
    fn groups_and_steps() {
        let mut l = three();
        l.set_group("d", Some("G"));
        l.set_group("b", Some("G"));
        assert_eq!(keys(&l), ["a", "b", "d", "c"]);
        l.move_step("a", 1);
        assert_eq!(keys(&l), ["b", "d", "a", "c"], "a jumps the whole group");
        l.move_step("c", -1);
        assert_eq!(keys(&l), ["b", "d", "c", "a"]);
        l.move_step("b", -1);
        assert_eq!(keys(&l), ["b", "d", "c", "a"], "already first");
        assert_eq!(l.new_group_name(), "Group 1");
        l.set_collapsed("G", true);
        assert!(l.groups[0].collapsed);
        l.set_group("b", None);
        l.set_group("d", None);
        assert!(l.groups.is_empty(), "empty groups go");
        l.forget("a");
        assert_eq!(keys(&l), ["b", "d", "c"]);
    }

    #[test]
    fn place_at_moves_and_sets_place() {
        let mut l = three();
        l.place_at("d", Place::Overflow, Some("b"), None);
        assert_eq!(keys(&l), ["a", "d", "b", "c"]);
        assert_eq!(l.get("d").unwrap().place, Place::Overflow);
        l.place_at("a", Place::Bar, None, Some("c"));
        assert_eq!(keys(&l), ["d", "b", "c", "a"]);
        l.set_place("b", Place::Hidden);
        assert_eq!(l.get("b").unwrap().place, Place::Hidden);
    }

    #[test]
    fn looks_round_trip() {
        let mut l = Layout::default();
        l.seen("discord", "Discord", 5);
        l.seen("steam", "Steam", 5);
        l.set_look("discord", Some(r"C:\icons\discord grey.png".into()), 30);
        l.set_look("steam", None, NEVER_DIM);
        let back = Layout::parse(&l.format());
        assert_eq!(back, l);
        assert_eq!(back.get("discord").unwrap().dim, 30);
        assert_eq!(back.get("steam").unwrap().dim, NEVER_DIM);
        assert_eq!((effective_dim(0, 30), effective_dim(NEVER_DIM, 30), effective_dim(20, 30)), (30, 0, 20));
        // A look line for an icon not listed is ignored; old files have none.
        assert!(Layout::parse("look\tx\t10\t-\n").icons.is_empty());
        l.set_look("discord", None, 0);
        assert!(!l.format().contains("look\tdiscord"));
    }

    #[test]
    fn one_copy_of_an_app_can_have_its_own_icon() {
        let mut l = Layout::default();
        l.seen("app.exe|1", "App", 5);
        l.set_only("app.exe|1", "aumid:App.Work", Some(r"C:\icons\work.png".into()));
        l.set_only("app.exe|1", "aumid:App.Home", Some(r"C:\icons\home.png".into()));
        let back = Layout::parse(&l.format());
        assert_eq!(back, l);
        assert_eq!(back.only_for("app.exe|1", "aumid:App.Home"), Some(r"C:\icons\home.png"));
        assert_eq!(back.only_for("app.exe|1", "aumid:other"), None);
        l.set_only("app.exe|1", "aumid:App.Work", None);
        assert!(l.has_only("app.exe|1") && l.only.len() == 1);
    }
}
