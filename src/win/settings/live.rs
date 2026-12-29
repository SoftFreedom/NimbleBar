//! The Live icons page.

use super::*;

impl Win {
    /// Live icons: how every one is drawn, and where they're set
    /// up.
    pub(super) fn layout_live(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        l.section(t!("This PC"));
        l.keywords(t!("cpu ram memory gpu graphics vram disk system monitor dial"));
        l.note(t!("Turn one on for a dial of its own on the bar. Each is a live icon in the list below, to recolour or change."), 0);
        let pc: Vec<(Tog, &'static str)> = crate::live_icon::PC_VALUES
            .iter()
            .enumerate()
            .map(|(i, v)| (Tog::Pc(i as u8), crate::lang::tr(v.label)))
            .collect();
        l.toggles(&pc);
        l.note(t!("Fan speeds and temperatures aren't here: Windows has no standard way to read them without the maker's driver or a hardware monitor program. Such a program, or a script, can write them to the live-values folder for a live icon to show."), 0);
        l.section(t!("Your live icons"));
        l.keywords(t!("list add remove edit sensor home assistant app icon tray dial"));
        let rh = l.p(LIVE_ROW);
        let n = self.form.e.live_icons.len();
        if n == 0 {
            l.note(t!("No live icons yet. Turn on one of this PC's above, or add one."), 0);
        }
        // Each icon a row; the chosen one opens its editor right under it.
        for i in 0..n {
            l.push(rect(0, l.y, l.cw, rh), Draw::LiveRow(i));
            l.y += rh + l.p(6);
            if self.form.live_sel == Some(i) {
                if let Some(li) = self.form.e.live_icons.get(i) {
                    self.layout_live_editor(l, li);
                }
            }
        }
        let aw = l.button_w(t!("Add a live icon"));
        l.push(rect(0, l.y, aw, h), Draw::Button(Act::LiveAdd, t!("Add a live icon")));
        l.next_row();
        if n > 0 && self.form.live_sel.is_none() {
            l.note(t!("Click an icon to change it. The switch on each row puts it on the bar on its own."), 0);
        }
        if !self.form.e.live_bad.is_empty() {
            l.note(
                &tf!(
                    "{n} more in nimblebar.ini didn't read, and are kept there as they are.",
                    n = self.form.e.live_bad.len()
                ),
                0,
            );
        }
        l.section(t!("How every live icon looks"));
        l.keywords(t!("rings dial usage cpu gpu ram memory disk"));
        let big = l.p(72);
        l.push(rect(0, l.y, l.cw, big), Draw::LivePreview);
        l.y += big + l.p(ROW_GAP);
        l.note(t!("A sample: the inner ring behind pace, the outer ahead of it. Choose a layer to change it; 100% brightness and saturation are the colour as given, and opacity 0 hides a layer."), 0);
        let layers = [
            (
                t!("Empty ring"),
                config::LIVE_TRACK_OPACITY,
                config::LIVE_TRACK_BRIGHTNESS,
                config::LIVE_TRACK_SATURATION,
                Field::LiveTrackColour,
            ),
            (
                t!("Time gone"),
                config::LIVE_GONE_OPACITY,
                config::LIVE_GONE_BRIGHTNESS,
                config::LIVE_GONE_SATURATION,
                Field::LiveGoneColour,
            ),
            (
                t!("Used"),
                config::LIVE_USED_OPACITY,
                config::LIVE_USED_BRIGHTNESS,
                config::LIVE_USED_SATURATION,
                Field::LiveUsedColour,
            ),
            (
                t!("Used, ahead of pace"),
                config::LIVE_AHEAD_OPACITY,
                config::LIVE_AHEAD_BRIGHTNESS,
                config::LIVE_AHEAD_SATURATION,
                Field::LiveAheadColour,
            ),
            (
                t!("Letter"),
                config::LIVE_LETTER_OPACITY,
                config::LIVE_LETTER_BRIGHTNESS,
                config::LIVE_LETTER_SATURATION,
                Field::LiveLetterColour,
            ),
        ];
        l.keywords(&layers.map(|x| x.0).join(" "));
        self.layout_layers(l, 0, &layers.map(|x| x.0));
        let (_, o, b, s, fc) = layers[self.form.live_layer.min(layers.len() - 1)];
        l.slider(t!("Opacity"), Sl::g(o));
        l.slider(t!("Brightness"), Sl::g(b));
        l.slider(t!("Saturation"), Sl::g(s));
        l.colour_row(t!("Colour"), fc);
        l.section(t!("Numbers from other programs"));
        l.keywords(t!("live-values folder ini"));
        l.note(t!("Any program or script can put numbers in the live-values folder, one name = value per line, for a live icon to show as value.name."), 0);
        let vw = l.button_w(t!("Open the live-values folder"));
        l.push(rect(0, l.y, vw, h), Draw::Button(Act::OpenValues, t!("Open the live-values folder")));
        l.next_row();
    }

    /// Which layer of a live icon the sliders under this are for.
    pub(super) fn layout_layers(&self, l: &mut L, left: i32, names: &[&'static str]) {
        let (h, gap) = (l.p(CTRL_H), l.p(8));
        let mut x = left;
        for (i, name) in names.iter().enumerate() {
            let w = l.button_w(name);
            if x > left && x + w > l.cw {
                x = left;
                l.y += h + gap;
            }
            l.push(rect(x, l.y, w, h), Draw::Layer(i, name));
            x += w + gap;
        }
        l.y += h + l.p(ROW_GAP + 4);
    }

    /// The chosen live icon's settings, under its row: where it shows, what
    /// its rings show, its letters and colours.
    pub(super) fn layout_live_editor(&self, l: &mut L, li: &crate::live_icon::LiveIcon) {
        let h = l.p(CTRL_H);
        let x0 = l.p(24);
        let big = l.p(72);
        l.push(rect(x0, l.y, l.cw - x0, big), Draw::LiveBig);
        l.y += big + l.p(ROW_GAP);
        l.push(rect(x0, l.y, l.cw - x0, l.p(22)), Draw::Text(t!("Where it shows").into(), Tone::Normal));
        l.y += l.p(26);
        l.push(
            rect(x0, l.y, l.cw - x0, l.p(TOGGLE_H)),
            Draw::Toggle(Tog::LiveBar, t!("On the bar on its own, as a dial")),
        );
        l.y += l.p(TOGGLE_H + 4);
        let users = self.live_users(&li.name);
        let uw = l.button_w(t!("Use it for an app...")) + l.p(24);
        l.push(rect(x0, l.y, uw, h), Draw::Menu(Act::LiveUseFor, t!("Use it for an app...")));
        let used = if users.is_empty() {
            t!("Not in place of any app's icon yet.").to_string()
        } else {
            tf!("In place of the icon of: {users}.", users = users.join(", "))
        };
        l.push(rect(x0 + uw + l.p(12), l.y, l.cw - x0 - uw - l.p(12), h), Draw::Text(used, Tone::Dim));
        l.next_row();
        l.note(t!("On its own it's information only: clicking it does nothing. In place of an app's icon, the app's button shows the number and still opens the app. For a tray app, Shift+right-click its icon on the bar."), x0);
        l.push(rect(x0, l.y, l.cw - x0, l.p(22)), Draw::Text(t!("What it shows").into(), Tone::Normal));
        l.y += l.p(26);
        let rows = [
            (t!("Inner ring"), 0u8, Field::LiveInner, &li.inner),
            (t!("Its time gone"), 1, Field::LiveInnerGone, &li.inner),
            (t!("Outer ring"), 2, Field::LiveOuter, &li.outer),
            (t!("Its time gone"), 3, Field::LiveOuterGone, &li.outer),
        ];
        for (label, slot, field, ring) in rows {
            // Time gone is for limits that reset, from Home Assistant or a
            // file; this PC's values have none.
            if slot % 2 == 1 && ring.as_deref().is_none_or(|r| r.starts_with(crate::live_icon::SYSTEM_PREFIX)) {
                continue;
            }
            l.push(rect(x0, l.y, l.p(LABEL_W), h), Draw::Text(label.into(), Tone::Normal));
            let x = x0 + l.p(LABEL_W);
            let cw_ = l.button_w(t!("Choose"));
            let rw = l.p(110);
            let fw = (l.cw - x - cw_ - rw - l.p(20)).clamp(l.p(120), l.p(340));
            l.push(rect(x, l.y, fw, h), Draw::Field(field));
            l.push(rect(x + fw + l.p(10), l.y, cw_, h), Draw::LiveChoose(slot));
            l.push(rect(x + fw + cw_ + l.p(20), l.y, rw, h), Draw::LiveReading(slot));
            l.next_row();
        }
        l.note(t!("Each ring fills with a percent. Time gone, when given, shows behind it how much of a limit's time has passed, so using faster than that shows as ahead of pace."), x0);
        if li.inner.is_none() && li.outer.is_none() {
            l.note(t!("Choose what at least one ring shows, or this icon isn't kept."), x0);
        }
        l.push(rect(x0, l.y, l.cw - x0, l.p(22)), Draw::Text(t!("Its letters and colours").into(), Tone::Normal));
        l.y += l.p(26);
        for (label, f) in [
            (t!("Letters"), Field::LiveLetter),
            (t!("Colour"), Field::LiveColour),
            (t!("Time gone"), Field::LiveGone),
            (t!("Ahead of pace"), Field::LiveAhead),
            (t!("Empty ring"), Field::LiveTrack),
            (t!("Letters' colour"), Field::LiveLetterCol),
        ] {
            l.push(rect(x0, l.y, l.p(LABEL_W), h), Draw::Text(label.into(), Tone::Normal));
            let x = x0 + l.p(LABEL_W);
            if f == Field::LiveLetter {
                l.push(rect(x, l.y, l.p(130), h), Draw::Field(f));
            } else {
                l.push(rect(x, l.y, h, h), Draw::ColourSwatch(f));
                let fx = x + h + l.p(10);
                l.push(rect(fx, l.y, l.p(130), h), Draw::Field(f));
                l.push(rect(fx + l.p(140), l.y, l.button_w(t!("Clear")), h), Draw::ColourClear(f));
            }
            l.next_row();
        }
        l.note(t!("This icon's own colours. Empty ones use the colours set for every live icon, further down."), x0);
        l.push(
            rect(x0, l.y, l.cw - x0, l.p(TOGGLE_H)),
            Draw::Toggle(Tog::LiveOwnLook, t!("A look of its own: each layer's opacity, brightness and saturation")),
        );
        l.y += l.p(TOGGLE_H + 4);
        if li.look.is_some() {
            let layers = [
                (
                    t!("Empty ring"),
                    config::LIVE_TRACK_OPACITY,
                    config::LIVE_TRACK_BRIGHTNESS,
                    config::LIVE_TRACK_SATURATION,
                ),
                (
                    t!("Time gone"),
                    config::LIVE_GONE_OPACITY,
                    config::LIVE_GONE_BRIGHTNESS,
                    config::LIVE_GONE_SATURATION,
                ),
                (t!("Used"), config::LIVE_USED_OPACITY, config::LIVE_USED_BRIGHTNESS, config::LIVE_USED_SATURATION),
                (
                    t!("Used, ahead of pace"),
                    config::LIVE_AHEAD_OPACITY,
                    config::LIVE_AHEAD_BRIGHTNESS,
                    config::LIVE_AHEAD_SATURATION,
                ),
                (
                    t!("Letters"),
                    config::LIVE_LETTER_OPACITY,
                    config::LIVE_LETTER_BRIGHTNESS,
                    config::LIVE_LETTER_SATURATION,
                ),
            ];
            self.layout_layers(l, x0, &layers.map(|x| x.0));
            let (_, o, b, sa) = layers[self.form.live_layer.min(layers.len() - 1)];
            for (label, r) in [(t!("Opacity"), o), (t!("Brightness"), b), (t!("Saturation"), sa)] {
                l.push(rect(x0, l.y, l.p(LABEL_W), l.p(CTRL_H)), Draw::Text(label.into(), Tone::Normal));
                let x = x0 + l.p(LABEL_W);
                l.push(rect(x, l.y, (l.cw - x).min(l.p(420)), l.p(CTRL_H + 16)), Draw::Slider(Sl::own(r)));
                l.y += l.p(CTRL_H + 16 + ROW_GAP);
            }
            l.note(t!("Only this icon. Turned off, it looks like every other live icon again."), x0);
        }
        let rw = l.button_w(t!("Remove this icon"));
        l.push(rect(x0, l.y, rw, h), Draw::Button(Act::LiveRemove, t!("Remove this icon")));
        l.y += h + l.p(18);
    }

    /// The apps on the bar now that show an icon of the user's own, in
    /// words: "chrome: live icon pc_cpu (CPU)".
    pub(super) fn custom_app_icons(&self) -> Vec<String> {
        let lives = &self.form.e.live_icons;
        crate::win::with_app(|a| {
            let mut v: Vec<String> = Vec::new();
            for i in 0..a.tasks.len() {
                let what = match a.app_icon(i) {
                    Some(config::AppIcon::Live(n)) => {
                        tf!("live icon {n}", n = lives.iter().find(|l| l.name == n).map(live_title).unwrap_or(n))
                    }
                    Some(config::AppIcon::Image(p)) => tf!(
                        "the picture {p}",
                        p = Path::new(&p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or(p)
                    ),
                    Some(config::AppIcon::Tray) => t!("its tray icon").to_string(),
                    Some(config::AppIcon::Own) | None => continue,
                };
                let line = format!("{}: {what}", app_name(&a.tasks.exes(i)));
                if !v.contains(&line) {
                    v.push(line);
                }
            }
            v
        })
        .unwrap_or_default()
    }

    /// The apps on the bar now whose icon is live icon `name`, by name.
    pub(super) fn live_users(&self, name: &str) -> Vec<String> {
        crate::win::with_app(|a| {
            let mut v: Vec<String> = Vec::new();
            for i in 0..a.tasks.len() {
                if a.app_icon(i) == Some(config::AppIcon::Live(name.to_string())) {
                    let n = app_name(&a.tasks.exes(i));
                    if !v.contains(&n) {
                        v.push(n);
                    }
                }
            }
            v
        })
        .unwrap_or_default()
    }
}

/// What a live icon's value name is, in words: one of this PC's, a name in
/// the live-values folder, or a Home Assistant entity as it's named.
pub(super) fn describe_source(n: &str) -> String {
    if let Some(k) = n.strip_prefix(crate::live_icon::SYSTEM_PREFIX) {
        crate::live_icon::PC_VALUES
            .iter()
            .find(|v| v.key == k)
            .map(|v| crate::lang::tr(v.label).to_string())
            .unwrap_or_else(|| n.to_string())
    } else if let Some(k) = n.strip_prefix(crate::live_icon::VALUE_PREFIX) {
        tf!("{k} (live-values folder)", k = k)
    } else {
        n.to_string()
    }
}

/// A live icon's name in the list: what its rings show.
pub(super) fn live_title(l: &crate::live_icon::LiveIcon) -> String {
    match (&l.inner, &l.outer) {
        (Some(i), Some(o)) => tf!("{i} and {o}", i = describe_source(i), o = describe_source(o)),
        (Some(x), None) | (None, Some(x)) => describe_source(x),
        (None, None) => t!("Nothing chosen yet").into(),
    }
}

/// A value name's reading now, as a percent, or why there's none.
pub(super) fn reading(n: &str) -> String {
    match crate::win::with_app(|a| a.live_reading(n)).flatten() {
        Some(v) => match crate::live_icon::share(&v) {
            Some(x) => format!("{:.0}%", x * 100.0),
            None => v,
        },
        None => t!("no value yet").into(),
    }
}

/// An app's name from its exe, for the settings window's lists.
pub(super) fn app_name(exes: &[String]) -> String {
    exes.first()
        .and_then(|e| Path::new(e).file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| t!("an app").into())
}

/// Use the chosen live icon in place of an app button's icon, or stop: a
/// menu of the apps on the bar. It changes the bar at once, as Change icon
/// on the app does.
pub(super) fn live_use_for() {
    let Some((hwnd, r, fg, bg, dpi, name)) = with_win(|w| {
        let r = w
            .items
            .iter()
            .find(|it| matches!(it.d, Draw::Menu(Act::LiveUseFor, _)))
            .map(|it| w.to_client(it.r))
            .unwrap_or_default();
        (w.hwnd, r, w.theme.fg, w.theme.elev, w.dpi, w.form.live().map(|l| l.name.clone()))
    }) else {
        return;
    };
    let Some(name) = name else { return };
    // Each with its id: the buttons can move along while the menu is open.
    let apps: Vec<(String, bool, Option<String>)> = crate::win::with_app(|a| {
        (0..a.tasks.len())
            .map(|i| {
                (
                    app_name(&a.tasks.exes(i)),
                    a.app_icon(i) == Some(config::AppIcon::Live(name.clone())),
                    a.tasks.look_key(i),
                )
            })
            .collect()
    })
    .unwrap_or_default();
    if apps.is_empty() {
        status(t!("No apps on the bar right now."));
        return;
    }
    use crate::win::menu::Entry;
    let entries: Vec<Entry> = apps
        .iter()
        .enumerate()
        .map(|(i, (n, on, _))| {
            Entry::Item(i + 1, if *on { tf!("{n}  \u{2713}  (click to stop)", n = n) } else { n.clone() })
        })
        .collect();
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    let pick = crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y));
    let Some((_, on, Some(id))) = pick.checked_sub(1).and_then(|i| apps.get(i)) else { return };
    let on = *on;
    crate::win::with_app(|a| a.set_app_icon_id(id, if on { None } else { Some(config::AppIcon::Live(name.clone())) }));
    status(if on {
        t!("That app shows its own icon again.")
    } else {
        t!("Done. Save keeps this live icon itself, if it's new.")
    });
    relayout();
}

/// The menu of what a live icon's ring shows: this PC's values, the
/// live-values folder's names, the Home Assistant entities NimbleBar reads.
pub(super) fn live_choose(slot: u8) {
    let field = [Field::LiveInner, Field::LiveInnerGone, Field::LiveOuter, Field::LiveOuterGone][slot.min(3) as usize];
    let Some((hwnd, r, fg, bg, dpi, edit)) = with_win(|w| {
        let r = w
            .items
            .iter()
            .find(|it| matches!(it.d, Draw::LiveChoose(k) if k == slot))
            .map(|it| w.to_client(it.r))
            .unwrap_or_default();
        (w.hwnd, r, w.theme.fg, w.theme.elev, w.dpi, w.edit(field))
    }) else {
        return;
    };
    use crate::win::menu::Entry;
    let mut names: Vec<String> = Vec::new();
    let mut entries = vec![Entry::Item(1, t!("Nothing").into())];
    if slot.is_multiple_of(2) {
        entries.push(Entry::Separator);
        for v in crate::live_icon::PC_VALUES.iter() {
            names.push(format!("{}{}", crate::live_icon::SYSTEM_PREFIX, v.key));
            entries.push(Entry::Item(names.len() + 10, tf!("This PC: {label}", label = crate::lang::tr(v.label))));
        }
    }
    let values = crate::win::with_app(|a| a.value_names()).unwrap_or_default();
    if !values.is_empty() {
        entries.push(Entry::Separator);
        for v in values.into_iter().take(20) {
            entries.push(Entry::Item(names.len() + 11, tf!("Live-values folder: {v}", v = v)));
            names.push(format!("{}{v}", crate::live_icon::VALUE_PREFIX));
        }
    }
    let mut ha: Vec<String> =
        crate::win::with_app(|a| a.entities.keys().filter(|k| k.starts_with("sensor.")).cloned().collect())
            .unwrap_or_default();
    ha.sort();
    entries.push(Entry::Separator);
    for e in ha.into_iter().take(20) {
        entries.push(Entry::Item(names.len() + 11, tf!("Home Assistant: {e}", e = e)));
        names.push(e);
    }
    entries.push(Entry::Item(2, t!("Another Home Assistant sensor: type its name in the box").into()));
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    let pick = crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y));
    match pick {
        0 => {}
        1 => set_text(edit, ""),
        2 => focus(field),
        n => {
            if let Some(name) = names.get(n - 11) {
                set_text(edit, name);
            }
        }
    }
    relayout();
}
