//! The Smart home page, and pairing a Hue bridge.

use super::*;

impl Win {
    pub(super) fn layout_ha(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        if cfg!(feature = "home-assistant") {
            l.section(t!("Home Assistant"));
            l.field_row(t!("Address"), Field::Url);
            let x = l.label(t!("Token"));
            if self.form.token_saved && !self.form.replace_token {
                let bw = l.button_w(t!("Replace"));
                l.push(rect(x, l.y, l.cw - x - bw - l.p(10), h), Draw::Text(t!("Saved").into(), Tone::Dim));
                l.push(rect(l.cw - bw, l.y, bw, h), Draw::Button(Act::ReplaceToken, t!("Replace")));
            } else {
                l.push(rect(x, l.y, l.cw - x, h), Draw::Field(Field::Token));
            }
            l.next_row();
            self.pick_row(l, t!("Phone battery"), Field::PhoneBattery);
            self.pick_row(l, t!("Phone at home"), Field::PhoneHome);
            l.note(
                t!("From the Home Assistant phone app. The second is optional: the level is greyed while it's off."),
                l.p(LABEL_W),
            );
        }
        if cfg!(feature = "hue") {
            l.section(t!("Philips Hue"));
            let x = l.label(t!("Bridge"));
            let (fw, gw, pw) = (l.p(170), l.button_w(t!("Find")), l.button_w(t!("Pair")));
            l.push(rect(x, l.y, fw, h), Draw::Field(Field::HueBridge));
            l.push(rect(x + fw + l.p(10), l.y, gw, h), Draw::Button(Act::HueFind, t!("Find")));
            l.push(rect(x + fw + gw + l.p(18), l.y, pw, h), Draw::Button(Act::HuePair, t!("Pair")));
            l.next_row();
            let paired = !self.form.e.hue_key_file.trim().is_empty();
            let state = if !self.form.hue_status.is_empty() {
                self.form.hue_status.clone()
            } else if paired {
                tf!("Paired. {n} lights, rooms and scenes to pick from below.", n = self.form.hue_list.len())
            } else {
                t!("Not paired yet.").to_string()
            };
            l.note(&state, l.p(LABEL_W));
            l.note(t!("Find looks for the bridge on your network. To pair, press Pair, then the round button on top of the bridge within 30 seconds."), l.p(LABEL_W));
        }
        l.section(t!("Main light"));
        self.pick_row(l, t!("Main light"), Field::MainLight);
        l.note(t!("Gets brightness and colour temperature sliders on the bar. Pick lists your lights."), l.p(LABEL_W));

        l.section(t!("Buttons"));
        let rh = l.p(LIST_ROW);
        let n = self.form.e.buttons.len();
        l.push(rect(0, l.y, l.cw, rh * n.max(1) as i32), Draw::Frame);
        if n == 0 {
            l.push(
                inset(rect(0, l.y, l.cw, rh), l.p(14), 0),
                Draw::Text(t!("No buttons yet. Add one.").into(), Tone::Dim),
            );
        }
        for i in 0..n {
            l.push(rect(0, l.y + rh * i as i32, l.cw, rh), Draw::Row(i));
        }
        l.y += rh * n.max(1) as i32 + l.p(10);
        let aw = l.button_w(t!("Add"));
        l.push(rect(0, l.y, aw, h), Draw::Button(Act::Add, t!("Add")));
        l.next_row();

        let Some(b) = self.form.button().cloned() else {
            l.note(t!("Select a button to change its icon, label, entity or mode. Drag the handles to reorder."), 0);
            return;
        };
        let title = if !b.label.trim().is_empty() {
            b.label.clone()
        } else if !b.entity.trim().is_empty() {
            b.entity.clone()
        } else {
            t!("new button").into()
        };
        l.section(&tf!("Edit: {title}", title = title));
        let x = l.label(t!("Icon"));
        let big = l.p(CTRL_H + 6);
        l.push(rect(x, l.y - l.p(3), big, big), Draw::BigIcon);
        let fx = x + big + l.p(10);
        l.push(rect(fx, l.y, l.cw - fx, h), Draw::Field(Field::IconSearch));
        l.y += h + l.p(12);
        let (cell, gap) = (l.p(CELL), l.p(CELL_GAP));
        let cols = ((l.cw - x + gap) / (cell + gap)).clamp(4, 14) as usize;
        self.layout_button_pictures(l, x, cols);
        let mut results = crate::mdi::search(&self.form.icon_query(), cols * 2);
        if results.is_empty() && self.form.query.trim().is_empty() {
            // Nothing typed, and no icon is like the picture's name.
            results = crate::mdi::search("light", cols * 2);
        }
        l.results = Some(results);
        for i in 0..cols * 2 {
            let (c, r) = ((i % cols) as i32, (i / cols) as i32);
            l.push(rect(x + c * (cell + gap), l.y + r * (cell + gap), cell, cell), Draw::Cell(i));
        }
        l.y += 2 * (cell + gap) + l.p(2);
        l.push(rect(x, l.y, l.cw - x, l.p(18)), Draw::IconName);
        l.y += l.p(18 + 10);
        let bw = l.button_w(t!("Open the icons folder"));
        l.push(rect(x, l.y, bw, h), Draw::Button(Act::OpenIcons, t!("Open the icons folder")));
        l.next_row();
        l.note(t!("Drop pictures of your own in that folder and they show here."), x);
        l.y += l.p(6);
        l.field_row(t!("Label"), Field::Label);
        self.pick_row(l, t!("Entity"), Field::Entity);
        let x = l.label(t!("Mode"));
        l.push(rect(x, l.y, l.p(270), h), Draw::Modes);
        l.next_row();
        self.pick_row(l, t!("Right-click"), Field::Sliders);
        l.note(t!("Brightness and colour temperature sliders for this light."), l.p(LABEL_W));
        if self.form.button().is_some_and(|b| !b.sliders.trim().is_empty()) {
            let x = l.label(t!("Left-click"));
            l.push(rect(x, l.y, l.p(320), h), Draw::Click);
            l.next_row();
            l.note(t!("Restore puts the light back to what the sliders last set."), l.p(LABEL_W));
            let x = l.label(t!("Sliders open"));
            l.push(rect(x, l.y, l.p(320), h), Draw::Open);
            l.next_row();
            l.note(t!("Right-click opens them either way."), l.p(LABEL_W));
        }
        l.field_row(t!("Extra data"), Field::Data);
        l.note(t!("JSON merged into the call to Home Assistant. Usually empty; not used for Hue."), l.p(LABEL_W));
        let rw = l.button_w(t!("Remove button"));
        l.y += l.p(4);
        l.push(rect(l.cw - rw, l.y, rw, h), Draw::Button(Act::Remove, t!("Remove button")));
        l.y += h;
    }
}

pub(super) fn ui_later(f: impl FnOnce() + Send + 'static) {
    let f: Box<dyn FnOnce() + Send> = Box::new(f);
    post_box(WM_APP_RUN, f);
}

pub(super) fn hue_status(msg: impl Into<String>, busy: bool) {
    let msg = msg.into();
    with_win(|w| {
        w.form.hue_status = msg;
        w.form.hue_busy = busy;
        w.relayout();
    });
}

/// Find: ask the network for Hue bridges for three seconds.
pub(super) fn hue_find() {
    if with_win(|w| w.form.hue_busy) != Some(false) {
        return;
    }
    hue_status(t!("Looking for a Hue bridge..."), true);
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(|| {
        let found = crate::hue_client::find_bridges(std::time::Duration::from_secs(3));
        ui_later(move || {
            let msg = match found.as_slice() {
                [] => t!("No bridge answered. Type its address: the Hue app shows it under Settings, My Hue system, the bridge.").to_string(),
                [one] => tf!("Found a bridge at {one}. Press Pair next.", one = one),
                [first, rest @ ..] => tf!("Found {n} bridges; using {first}. Type another's address to use it instead.", n = rest.len() + 1, first = first),
            };
            if let Some(ip) = found.first() {
                with_win(|w| w.form.e.hue_bridge = ip.to_string());
                sync_edits();
            }
            hue_status(msg, false);
        });
    });
}

/// Pair: ask the bridge for a key once a second for 30 seconds, while they
/// press its button. The key goes only into its file, never into the log.
pub(super) fn hue_pair() {
    let Some((busy, bridge)) = with_win(|w| (w.form.hue_busy, w.form.e.hue_bridge.clone())) else { return };
    if busy {
        return;
    }
    let Some(bridge) = crate::hue::clean_bridge(&bridge) else {
        hue_status(t!("Type the bridge's address first, or press Find."), false);
        return;
    };
    hue_status(t!("Press the round button on top of the bridge now (30 seconds)..."), true);
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        use crate::hue::Pair;
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let result = loop {
            match crate::hue_client::pair(&bridge) {
                Pair::PressButton if std::time::Instant::now() < end => {
                    std::thread::sleep(std::time::Duration::from_secs(1))
                }
                Pair::PressButton => {
                    break Err(t!("The bridge's button wasn't pressed in time. Press Pair to try again.").to_string())
                }
                Pair::Failed(e) => break Err(tf!("Couldn't pair: {e}.", e = e)),
                Pair::Key(k) => {
                    // As a path from the settings folder, so the whole folder can
                    // be moved.
                    let file = "..\\data\\hue-key.txt";
                    break match crate::files::write_atomic(data_dir().join("hue-key.txt"), k) {
                        Ok(()) => Ok(file),
                        Err(e) => Err(tf!("Paired, but couldn't save the key: {e}.", e = e)),
                    };
                }
            }
        };
        ui_later(move || match result {
            Ok(file) => {
                with_win(|w| {
                    w.form.e.hue_key_file = file.to_string();
                    w.form.hue_list.clear();
                });
                hue_status(t!("Paired with the bridge. Pick its lights and scenes below, then Save."), false);
                hue_load();
            }
            Err(msg) => hue_status(msg, false),
        });
    });
}

/// Read the bridge's lights, rooms and scenes for the Pick lists, once per
/// window (and again after pairing).
pub(super) fn hue_load() {
    let Some((bridge, key_file, loading, have)) = with_win(|w| {
        (w.form.e.hue_bridge.clone(), w.form.e.hue_key_file.clone(), w.form.hue_loading, !w.form.hue_list.is_empty())
    }) else {
        return;
    };
    let (Some(bridge), false, false) = (crate::hue::clean_bridge(&bridge), loading, have) else { return };
    if key_file.trim().is_empty() {
        return;
    }
    let key_path = resolve_path(&key_file);
    with_win(|w| w.form.hue_loading = true);
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
        let key = std::fs::read_to_string(&key_path).unwrap_or_default().trim().to_string();
        let mut list: Vec<(String, String, &'static str)> = Vec::new();
        if !key.is_empty() {
            for (what, kind, read) in [
                ("groups", "Room", crate::hue::groups as fn(&str) -> Vec<crate::ha::Change>),
                ("lights", "Light", crate::hue::lights),
                ("scenes", "Scene", crate::hue::scenes),
            ] {
                if let Ok((200, body)) = crate::hue_client::http(&bridge, "GET", &format!("/api/{key}/{what}"), "") {
                    let mut items: Vec<(String, String, &'static str)> = read(&body)
                        .into_iter()
                        .map(|c| {
                            let name =
                                c.attrs.get("friendly_name").and_then(|v| v.as_str()).unwrap_or(&c.entity).to_string();
                            (c.entity, name, kind)
                        })
                        .collect();
                    items.sort_by_key(|i| i.1.to_lowercase());
                    list.extend(items);
                }
            }
        }
        ui_later(move || {
            let empty = list.is_empty();
            with_win(|w| {
                w.form.hue_list = list;
                w.form.hue_loading = false;
                if empty && w.form.hue_status.is_empty() {
                    w.form.hue_status = t!("Couldn't read the bridge. Check its address, or pair again.").into();
                }
                w.relayout();
            });
        });
    });
}
