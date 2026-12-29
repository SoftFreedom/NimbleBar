//! The rows of the lists in the window: live icons, system buttons, smart home
//! buttons, pins, pin sets and tray icons.

use super::*;

impl Win {
    /// A live icon: its picture, what it shows now, and its switch for the bar.
    pub(super) fn draw_live_row(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let Some(li) = form.e.live_icons.get(i) else { return };
        let sel = form.live_sel == Some(i);
        let hot = matches!(self.hover, Some(Hit::LiveRow(j)) if j == i);
        s.round_rect(
            r,
            rad,
            Some(if sel {
                tint(0.09)
            } else if hot {
                tint(0.06)
            } else {
                tint(0.03)
            }),
            Some(if sel { th.accent } else { th.border }),
        );
        let ip = self.p(34);
        let x = r.left + self.p(12);
        let y = (r.top + r.bottom - ip) / 2;
        s.round_rect(
            rect(x - self.p(3), y - self.p(3), ip + self.p(6), ip + self.p(6)),
            rad,
            Some(self.preview_fill()),
            None,
        );
        self.blend_live(s, li, x, y, ip);
        let tx = x + ip + self.p(16);
        let right = r.right - self.p(LIVE_SWITCH_W) - self.p(8);
        let mid = (r.top + r.bottom) / 2;
        s.text_in(
            if sel { f.bold } else { f.body },
            RECT { left: tx, right, top: r.top + self.p(4), bottom: mid + self.p(2) },
            &live_title(li),
            th.fg,
            DT_LEFT,
        );
        let now: Vec<String> = [&li.inner, &li.outer].into_iter().flatten().map(|n| reading(n)).collect();
        let sub =
            format!("{}  \u{00b7}  {}", now.join(", "), if sel { t!("click to close") } else { t!("click to change") });
        s.text_in(f.small, RECT { left: tx, right, top: mid, bottom: r.bottom - self.p(4) }, &sub, th.fg_dim, DT_LEFT);
        // On the bar: a switch of its own.
        let bhot = self.hover == Some(Hit::LiveRowBar(i));
        let (tw, th_) = (self.p(40), self.p(20));
        let track = rect(r.right - self.p(14) - tw, mid - th_ / 2, tw, th_);
        s.text_in(
            f.small,
            RECT { left: r.right - self.p(LIVE_SWITCH_W), right: track.left - self.p(8), ..r },
            t!("On the bar"),
            if bhot { th.fg } else { th.fg_dim },
            DT_RIGHT,
        );
        let k = self.p(12);
        let ky = track.top + (th_ - k) / 2;
        if li.bar {
            s.round_rect(track, th_ / 2, Some(th.accent), None);
            s.round_rect(rect(track.right - k - self.p(4), ky, k, k), k / 2, Some(th.on_accent), None);
        } else {
            s.round_rect(track, th_ / 2, None, Some(if bhot { th.fg } else { th.fg_dim }));
            s.round_rect(
                rect(track.left + self.p(4), ky, k, k),
                k / 2,
                Some(if bhot { th.fg } else { th.fg_dim }),
                None,
            );
        }
    }

    /// One of the system buttons in their order, with arrows to move it.
    pub(super) fn draw_sys_row(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let order = crate::placement::sys_order(&form.e.system_order);
        let Some(item) = order.get(i) else { return };
        if i > 0 {
            s.rect(r.left + 1, r.top, r.right - r.left - 2, 1, th.border);
        }
        s.text_in(
            f.body,
            RECT { left: r.left + self.p(14), right: r.right - self.p(90), ..r },
            item.name(),
            th.fg,
            DT_LEFT,
        );
        let (up, down) = self.sys_row_parts(r);
        for (b, g, hit, can) in
            [(up, "\u{E70E}", Hit::SysUp(i), i > 0), (down, "\u{E70D}", Hit::SysDown(i), i + 1 < order.len())]
        {
            if !can {
                continue;
            }
            let hot = self.hover == Some(hit);
            s.round_rect(b, rad, Some(if hot { tint(0.08) } else { th.elev }), Some(th.border));
            s.text_in(f.glyph, b, g, if hot { th.fg } else { th.fg_dim }, DT_CENTER);
        }
    }

    /// A smart home button.
    pub(super) fn draw_button_row(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let Some(b) = form.e.buttons.get(i) else { return };
        if i > 0 {
            s.rect(r.left + 1, r.top, r.right - r.left - 2, 1, th.border);
        }
        let sel = form.sel == Some(i);
        let hot = matches!(self.hover, Some(Hit::Row(j)) | Some(Hit::Handle(j)) if j == i);
        if sel || hot {
            s.fill(inset(RECT { top: r.top + 1, ..r }, 1, 0), tint(if sel { 0.09 } else { 0.05 }));
        }
        let mut x = r.left + self.p(6);
        let handle = crate::mdi::glyph("drag-vertical").unwrap_or_default();
        s.text_in(f.mdi_row, rect(x, r.top, self.p(26), r.bottom - r.top), &handle, th.fg_dim, DT_CENTER);
        x += self.p(30);
        self.draw_button_icon(s, &b.icon, rect(x, r.top, self.p(28), r.bottom - r.top), f.mdi_row, self.p(20));
        x += self.p(40);
        let rest = r.right - self.p(12) - x;
        let mode_w = self.p(64);
        let label_w = (rest - mode_w) * 2 / 5;
        let entity_w = rest - mode_w - label_w;
        let label = if b.label.trim().is_empty() { t!("(no label)") } else { b.label.as_str() };
        s.text_in(f.body, rect(x, r.top, label_w - self.p(10), r.bottom - r.top), label, th.fg, DT_LEFT);
        s.text_in(
            f.body,
            rect(x + label_w, r.top, entity_w - self.p(10), r.bottom - r.top),
            &b.entity,
            th.fg_dim,
            DT_LEFT,
        );
        let mode = match b.mode.as_str() {
            "script" => t!("Script"),
            "scene" => t!("Scene"),
            _ => t!("Toggle"),
        };
        s.text_in(
            f.body,
            rect(r.right - self.p(12) - mode_w, r.top, mode_w, r.bottom - r.top),
            mode,
            th.fg_dim,
            DT_LEFT,
        );
    }

    /// A pinned app.
    pub(super) fn draw_pin(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let form = &self.form;
        let Some(line) = form.e.pins.get(i) else { return };
        if i > 0 {
            s.rect(r.left + 1, r.top, r.right - r.left - 2, 1, th.border);
        }
        let name = pin_name(line);
        let x = r.left + self.p(14);
        let nw = self.p(180);
        s.text_in(f.body, rect(x, r.top, nw, r.bottom - r.top), &name, th.fg, DT_LEFT);
        s.text_in(
            f.small,
            RECT { left: x + nw + self.p(8), right: r.right - self.p(52), ..r },
            line,
            th.fg_dim,
            DT_LEFT,
        );
        let x_r = RECT { left: r.right - self.p(44), ..r };
        let hot = self.hover == Some(Hit::PinRemove(i));
        s.text_in(f.body, x_r, "\u{2715}", if hot { th.bad } else { th.fg_dim }, DT_CENTER);
    }

    /// A pin set.
    pub(super) fn draw_pin_set(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let form = &self.form;
        let Some(name) = form.pin_sets.get(i) else { return };
        if i > 0 {
            s.rect(r.left + 1, r.top, r.right - r.left - 2, 1, th.border);
        }
        let on = *name == form.pin_set;
        let x = r.left + self.p(14);
        let nw = self.p(220);
        s.text_in(f.body, rect(x, r.top, nw, r.bottom - r.top), name, th.fg, DT_LEFT);
        let words = if on {
            t!("On the bar now")
        } else if self.hover == Some(Hit::SetUse(i)) {
            t!("Click to put it on the bar")
        } else {
            ""
        };
        s.text_in(
            f.small,
            RECT { left: x + nw + self.p(8), right: r.right - self.p(52), ..r },
            words,
            if on { th.accent } else { th.fg_dim },
            DT_LEFT,
        );
        if !on {
            let x_r = RECT { left: r.right - self.p(44), ..r };
            let hot = self.hover == Some(Hit::SetRemove(i));
            s.text_in(f.body, x_r, "\u{2715}", if hot { th.bad } else { th.fg_dim }, DT_CENTER);
        }
    }

    /// A tray icon: its look, its place, its group and its arrows.
    pub(super) fn draw_tray_row(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let Some(t) = self.trows.get(i) else { return };
        if i > 0 {
            s.rect(r.left + 1, r.top, r.right - r.left - 2, 1, th.border);
        }
        let (place, group, up, down, forget, look) = self.tray_parts(r);
        // Icon and name; a tray app that isn't running says when it was last seen.
        let ip = self.p(20);
        let mut x = r.left + self.p(12);
        // As the bar draws it: its own image, dimmed by its own amount
        // or the one for every tray icon.
        let dim = crate::tray_layout::effective_dim(t.dim, form.e.sliders.get(config::TRAY_DIM));
        crate::win::icons::draw_tray(s, t.icon, t.custom.as_deref(), dim, x, (r.top + r.bottom - ip) / 2, ip);
        x += ip + self.p(10);
        let text_r = RECT { left: x, right: look.left - self.p(8), ..r };
        // Its own image or a dim amount, from a menu.
        let hot = self.hover == Some(Hit::TrayLook(i));
        s.round_rect(look, rad, Some(if hot { tint(0.08) } else { th.bg }), Some(th.border));
        let label = match (&t.custom, t.dim) {
            (Some(_), 0) => t!("Own icon").to_string(),
            (Some(_), crate::tray_layout::NEVER_DIM) => t!("Own, bright").to_string(),
            (Some(_), d) => tf!("Own, -{d}%", d = d),
            (None, 0) => t!("Icon").to_string(),
            (None, crate::tray_layout::NEVER_DIM) => t!("Never dim").to_string(),
            (None, d) => tf!("Dim {d}%", d = d),
        };
        let set = t.custom.is_some() || t.dim > 0;
        s.text_in(
            f.body,
            inset(RECT { right: look.right - self.p(20), ..look }, self.p(8), 0),
            &label,
            if set { th.fg } else { th.fg_dim },
            DT_LEFT,
        );
        s.text_in(f.glyph, RECT { left: look.right - self.p(22), ..look }, "\u{E70D}", th.fg_dim, DT_CENTER);
        if t.running {
            s.text_in(f.body, text_r, &t.name, th.fg, DT_LEFT);
        } else {
            let half = (r.top + r.bottom) / 2;
            s.text_in(f.body, RECT { bottom: half + self.p(2), ..text_r }, &t.name, th.fg_dim, DT_LEFT);
            s.text_in(f.small, RECT { top: half, ..text_r }, &last_seen_text(t.last_seen), th.fg_dim, DT_LEFT);
        }
        // Taskbar | Overflow | Hidden.
        s.round_rect(place, rad, Some(th.bg), Some(th.border));
        let w = (place.right - place.left - self.p(4)) / 3;
        for (k, (pl, label)) in [
            (tray::Place::Bar, t!("Taskbar")),
            (tray::Place::Overflow, t!("Overflow")),
            (tray::Place::Hidden, t!("Hidden")),
        ]
        .iter()
        .enumerate()
        {
            let seg = rect(
                place.left + self.p(2) + k as i32 * w,
                place.top + self.p(2),
                w,
                place.bottom - place.top - self.p(4),
            );
            if t.place == *pl {
                s.round_rect(seg, self.p(RADIUS - 1), Some(th.accent), None);
                s.text_in(f.body, seg, label, th.on_accent, DT_CENTER);
            } else {
                let hot = self.hover == Some(Hit::TrayPlace(i, k));
                s.text_in(f.body, seg, label, if hot { th.fg } else { th.fg_dim }, DT_CENTER);
            }
        }
        // Group dropdown.
        let hot = self.hover == Some(Hit::TrayGroup(i));
        s.round_rect(group, rad, Some(if hot { tint(0.08) } else { th.bg }), Some(th.border));
        let gname = t.group.clone().unwrap_or_else(|| t!("No group").into());
        s.text_in(
            f.body,
            inset(RECT { right: group.right - self.p(22), ..group }, self.p(10), 0),
            &gname,
            if t.group.is_some() { th.fg } else { th.fg_dim },
            DT_LEFT,
        );
        s.text_in(f.glyph, RECT { left: group.right - self.p(24), ..group }, "\u{E70D}", th.fg_dim, DT_CENTER);
        for (rr, glyph, hit) in [(up, "\u{E70E}", Hit::TrayUp(i)), (down, "\u{E70D}", Hit::TrayDown(i))] {
            let hot = self.hover == Some(hit);
            s.round_rect(rr, rad, Some(if hot { tint(0.08) } else { th.elev }), Some(th.border));
            s.text_in(f.glyph, rr, glyph, if hot { th.fg } else { th.fg_dim }, DT_CENTER);
        }
        if !t.running {
            let hot = self.hover == Some(Hit::TrayForget(i));
            s.text_in(f.small, forget, t!("Forget"), if hot { th.bad } else { th.fg_dim }, DT_CENTER);
        }
    }

    /// A group of tray icons.
    pub(super) fn draw_group_row(&self, s: &Surface, r: RECT, g: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let Some((name, arrow)) = self.tgroups.get(g) else { return };
        s.text_in(f.body, RECT { right: r.left + self.p(LABEL_W) - self.p(8), ..r }, name, th.fg, DT_LEFT);
        let t = RECT { left: r.left + self.p(LABEL_W), right: r.left + self.p(LABEL_W) + self.p(220), ..r };
        let hot = self.hover == Some(Hit::GroupArrow(g));
        if *arrow {
            s.round_rect(t, rad, Some(th.accent), None);
            s.text_in(f.body, t, t!("Behind its own arrow"), th.on_accent, DT_CENTER);
        } else {
            s.round_rect(t, rad, Some(if hot { tint(0.08) } else { th.elev }), Some(th.border));
            s.text_in(f.body, t, t!("Behind its own arrow"), if hot { th.fg } else { th.fg_dim }, DT_CENTER);
        }
    }
}
