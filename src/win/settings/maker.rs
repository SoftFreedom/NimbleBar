//! The icon maker's page.

use super::*;

impl Win {
    /// Making an icon: letters or an emoji, a background and its shape,
    /// and which copies of the app get it.
    pub(super) fn layout_maker(&self, l: &mut L) {
        let Some(m) = &self.form.maker else { return };
        let h = l.p(CTRL_H);
        l.section(&tf!(
            "An icon for {name}",
            name = if m.target.name.is_empty() { t!("this tray app") } else { &m.target.name }
        ));
        let big = l.p(96);
        let pw = l.button_w(t!("Choose a picture instead"));
        l.push(rect(0, l.y, l.cw - pw - l.p(10), big + l.p(8)), Draw::MakerPreview);
        l.push(rect(l.cw - pw, l.y, pw, h), Draw::Button(Act::ChoosePicture, t!("Choose a picture instead")));
        l.y += big + l.p(8 + ROW_GAP);
        l.field_row(t!("Letters or emoji"), Field::MakerText);
        l.note(
            t!("Up to four letters read best. Press Win+. in the box for any emoji, or pick one below."),
            l.p(LABEL_W),
        );
        let x = l.label(t!("Background"));
        l.push(rect(x, l.y, l.p(330).min(l.cw - x), h), Draw::MakerShape);
        l.next_row();
        let sw = l.p(28);
        let gap = l.p(8);
        let mut cx = l.p(LABEL_W);
        for i in 0..crate::icon_maker::palette().len() {
            if cx + sw > l.cw {
                cx = l.p(LABEL_W);
                l.y += sw + gap;
            }
            l.push(rect(cx, l.y, sw, sw), Draw::MakerColour(i));
            cx += sw + gap;
        }
        l.y += sw + l.p(ROW_GAP);
        l.colour_row(t!("Colour"), Field::MakerColour);
        l.section(t!("Emoji"));
        let cell = l.p(40);
        let mut ex = 0;
        for i in 0..crate::icon_maker::EMOJI.len() {
            if ex + cell > l.cw {
                ex = 0;
                l.y += cell + l.p(6);
            }
            l.push(rect(ex, l.y, cell, cell), Draw::MakerEmoji(i));
            ex += cell + l.p(6);
        }
        l.y += cell + l.p(ROW_GAP);
        l.section(t!("Which icons"));
        if m.app.is_some() {
            l.note(&tf!("This icon goes on {name}'s button on the bar.", name = m.target.name), 0);
        } else if m.target.which.is_some() && m.target.copies > 1 {
            l.push(rect(0, l.y, l.p(420).min(l.cw), h), Draw::MakerScope);
            l.next_row();
            let this = m
                .target
                .label
                .as_deref()
                .map(|t| tf!("This one belongs to the window \"{t}\".", t = t) + " ")
                .unwrap_or_default();
            l.note(
                &(this
                    + &tf!(
                        "It's told apart from the other {name} by {line}, which stays the same when it restarts.",
                        name = m.target.name,
                        line = if m.target.which.as_deref().is_some_and(|w| w.starts_with("aumid:")) {
                            t!("the app id its windows carry")
                        } else {
                            t!("how it was started (its command line)")
                        }
                    )),
                0,
            );
        } else if m.target.copies > 1 {
            l.note(&tf!("This icon goes on every {name} in the tray: nothing tells these copies apart (same program, same app id, same command line).", name = m.target.name), 0);
        } else {
            l.note(&tf!("This icon goes on {name} in the tray, every time it runs.", name = m.target.name), 0);
        }
        if m.target.custom.is_some() || m.target.own.is_some() {
            let bw = l.button_w(t!("Use the app's own icon"));
            l.push(rect(0, l.y, bw, h), Draw::Button(Act::MakerOwn, t!("Use the app's own icon")));
            l.next_row();
        }
    }
}

/// Run `f` on the UI thread once a worker is done (through the bar's queue,
/// which this window shares).
/// Open the icon maker for a tray icon: from the bar's Shift+right-
/// click menu (`from_bar`, the window opened for it and closes after) or the
/// Tray icons page.
pub fn open_icon_maker(target: tray::Target, from_bar: bool, for_one: Option<bool>) {
    use crate::icon_maker::{Shape, Spec};
    // Start from the icon made before, if it was made here.
    let existing =
        target.own.clone().or_else(|| target.custom.clone()).and_then(|p| crate::win::icon_maker::spec_of(&p));
    let spec = existing.unwrap_or_else(|| {
        let bg = crate::icon_maker::palette().first().copied().unwrap_or(crate::theme::by_id("dark").accent);
        let text: String =
            target.name.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
        Spec { text, bg, shape: Shape::Circle }
    });
    let can = target.which.is_some() && target.copies > 1;
    let for_one = can && for_one.unwrap_or(true);
    with_win(|w| {
        let back = if from_bar { None } else { Some(w.page) };
        w.form.maker = Some(Maker {
            colour: format!("#{:02X}{:02X}{:02X}", spec.bg.0, spec.bg.1, spec.bg.2),
            target,
            for_one,
            spec,
            back,
            app: None,
            preview: RefCell::new(None),
        });
        w.form.pick.opened_alone();
        w.page = Page::Maker;
        w.scroll = 0;
        w.relayout();
    });
    sync_edits();
}

/// The icon maker for an app button, by its app id and name.
pub fn open_app_icon_maker(id: &str, name: &str, current: Option<String>, from_bar: bool) {
    let t = tray::Target {
        key: id.to_string(),
        name: name.to_string(),
        which: None,
        label: None,
        copies: 1,
        custom: current,
        own: None,
    };
    open_icon_maker(t, from_bar, None);
    with_win(|w| {
        if let Some(m) = &mut w.form.maker {
            m.app = Some(id.to_string());
        }
        w.relayout();
    });
}

/// Leave the icon maker: back to the page it came from, or close the window
/// when it was opened just for this.
pub(super) fn maker_back(status: &str) {
    let close_it = with_win(|w| {
        let back = w.form.maker.take().and_then(|m| m.back);
        match back {
            Some(p) => {
                w.page = p;
                w.scroll = 0;
                w.form.status = status.to_string();
                w.relayout();
                false
            }
            None => true,
        }
    })
    .unwrap_or(false);
    if close_it {
        close();
    } else {
        sync_edits();
    }
}

/// Draw the icon, save it, and give it to the tray app. Drawing and
/// writing happen on a worker; the tray takes it on the UI thread.
pub(super) fn maker_use() {
    let Some((spec, name, key, which, app)) = with_win(|w| {
        w.form.maker.as_ref().map(|m| {
            (
                m.spec.clone(),
                m.target.name.clone(),
                m.target.key.clone(),
                m.for_one.then(|| m.target.which.clone()).flatten(),
                m.app.clone(),
            )
        })
    })
    .flatten() else {
        return;
    };
    if spec.text.trim().is_empty() && spec.shape == crate::icon_maker::Shape::None {
        with_win(|w| {
            w.form.status = t!("Type some letters, pick an emoji, or choose a background.").into();
            w.invalidate();
        });
        return;
    }
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
        let r = crate::win::icon_maker::save(&spec, &name);
        ui_later(move || match r {
            Ok(file) => {
                match &app {
                    Some(id) => {
                        crate::win::with_app(|a| a.set_app_icon_id(id, Some(config::AppIcon::Image(file))));
                    }
                    None => tray::set_icon(&key, which.as_deref(), Some(file)),
                }
                maker_back(t!("Icon saved. It's in settings\\tray-icons, next to nimblebar.exe."));
            }
            Err(e) => {
                with_win(|w| {
                    w.form.status = tf!("Couldn't save the icon: {e}", e = e);
                    w.invalidate();
                });
            }
        });
    });
}
