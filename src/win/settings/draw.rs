//! Drawing the window and everything on a page.

use super::*;

impl Win {
    pub(super) fn render(&mut self) {
        let Some(s) = self.surface.take() else { return };
        let th = self.theme;
        let f = &self.fonts;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let c = self.client();
        s.fill(c, th.elev);

        // Rail: the search box, then the pages, each with its icon.
        s.rect(self.p(RAIL_W), 0, 1, c.bottom - self.p(FOOTER_H), th.border);
        if self.search_shown() {
            let r = self.search_rect();
            let focused = unsafe { GetFocus() } == self.edit(Field::Search);
            s.round_rect(r, self.p(RADIUS), Some(th.bg), Some(if focused { th.accent } else { th.border }));
            s.text_in(
                f.mdi_row,
                rect(r.left + self.p(6), r.top, self.p(24), r.bottom - r.top),
                &crate::mdi::glyph("magnify").unwrap_or_default(),
                th.fg_dim,
                DT_CENTER,
            );
        }
        let searching = self.searching();
        for (pg, r) in self.rail_items() {
            let active = pg == self.page && !searching;
            let hot = self.hover == Some(Hit::Rail(pg));
            if active || hot {
                s.round_rect(r, self.p(RADIUS), Some(tint(if active { 0.1 } else { 0.06 })), None);
            }
            if active {
                let bh = self.p(16);
                s.round_rect(
                    rect(r.left, r.top + (r.bottom - r.top - bh) / 2, self.p(3), bh),
                    self.p(2),
                    Some(th.accent),
                    None,
                );
            }
            let (name, icon, _) = info(pg);
            let fg = if active || hot { th.fg } else { th.fg_dim };
            s.text_in(
                f.mdi_row,
                rect(r.left + self.p(12), r.top, self.p(24), r.bottom - r.top),
                &crate::mdi::glyph(icon).unwrap_or_default(),
                if active { th.accent } else { fg },
                DT_CENTER,
            );
            s.text_in(if active { f.bold } else { f.body }, RECT { left: r.left + self.p(46), ..r }, name, fg, DT_LEFT);
        }

        // The picture that stays at the top.
        if self.sticky() {
            let r = self.sticky_rect();
            self.draw_preview(&s, r);
            s.rect(self.p(RAIL_W) + 1, self.sticky_h() - 1, c.right, 1, th.border);
        }

        // Page.
        let v = self.view();
        s.clip(Some(v));
        for it in &self.items {
            let r = self.to_client(it.r);
            if r.bottom < v.top || r.top > v.bottom {
                continue;
            }
            self.draw_item(&s, r, &it.d);
        }
        if let Some(t) = self.thumb() {
            let lit = self.hover == Some(Hit::Thumb) || matches!(self.drag, Some(Drag::Thumb { .. }));
            s.round_rect(t, self.p(3), Some(if lit { th.fg_dim } else { th.border }), None);
        }
        s.clip(None);

        // Footer.
        let ft = self.footer();
        s.rect(0, ft.top, c.right, 1, th.border);
        let buttons = self.footer_buttons();
        let left_end = buttons.last().map(|b| b.1.left).unwrap_or(ft.right);
        s.text_in(
            f.small,
            RECT { left: self.p(PAD), right: left_end - self.p(16), ..ft },
            &self.form.status,
            th.fg_dim,
            DT_LEFT,
        );
        for (a, r, text, accent) in buttons {
            self.draw_button(&s, r, text, Hit::Act(a), accent);
        }
        self.draw_focus(&s);
        self.surface = Some(s);
        crate::win::uia::drawn();
    }

    /// A name that is on or off, or one of a few to choose from.
    pub(super) fn draw_pill(&self, s: &Surface, r: RECT, name: &str, on: bool, hit: Hit) {
        let (th, rad) = (self.theme, self.p(RADIUS));
        if on {
            s.round_rect(r, rad, Some(th.accent), None);
            s.text_in(self.fonts.body, r, name, th.on_accent, DT_CENTER);
        } else {
            let hot = self.hover == Some(hit);
            s.round_rect(r, rad, Some(if hot { blend(th.elev, th.fg, 0.08) } else { th.elev }), Some(th.border));
            s.text_in(self.fonts.body, r, name, if hot { th.fg } else { th.fg_dim }, DT_CENTER);
        }
    }

    /// A toggle row: its words, and an on/off switch at the row's right.
    pub(super) fn draw_toggle(&self, s: &Surface, r: RECT, t: Tog, text: &str) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |x: f64| blend(th.elev, th.fg, x);
        let on = form.toggle(t);
        let hot = self.hover == Some(Hit::Tog(t));
        // The row stretches into the panel's padding so its hover
        // tint lines up with the panel's edges.
        let pad = self.p(CARD_PAD) - self.p(4);
        let row = RECT { left: r.left - pad, right: r.right + pad, ..r };
        if hot {
            s.round_rect(row, rad, Some(tint(0.07)), None);
        }
        let (tw, th_) = (self.p(40), self.p(20));
        let track = rect(r.right - tw, r.top + (r.bottom - r.top - th_) / 2, tw, th_);
        s.text_in(f.body, RECT { right: track.left - self.p(16), ..r }, text, th.fg, DT_LEFT);
        let k = self.p(12);
        let ky = track.top + (th_ - k) / 2;
        if on {
            s.round_rect(track, th_ / 2, Some(if hot { blend(th.accent, th.fg, 0.12) } else { th.accent }), None);
            s.round_rect(rect(track.right - k - self.p(4), ky, k, k), k / 2, Some(th.on_accent), None);
        } else {
            s.round_rect(track, th_ / 2, None, Some(if hot { th.fg } else { th.fg_dim }));
            s.round_rect(
                rect(track.left + self.p(4), ky, k, k),
                k / 2,
                Some(if hot { th.fg } else { th.fg_dim }),
                None,
            );
        }
    }

    pub(super) fn draw_button(&self, s: &Surface, r: RECT, text: &str, hit: Hit, accent: bool) {
        let th = self.theme;
        let hot = self.hover == Some(hit);
        let rad = self.p(RADIUS);
        if accent {
            s.round_rect(r, rad, Some(if hot { blend(th.accent, th.fg, 0.15) } else { th.accent }), None);
            s.text_in(self.fonts.body, r, text, th.on_accent, DT_CENTER);
        } else {
            s.round_rect(r, rad, Some(if hot { blend(th.elev, th.fg, 0.08) } else { th.elev }), Some(th.border));
            s.text_in(self.fonts.body, r, text, th.fg, DT_CENTER);
        }
    }

    pub(super) fn draw_item(&self, s: &Surface, r: RECT, d: &Draw) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        if let Some(seg) = self.segments(d) {
            return self.draw_segments(s, r, &seg);
        }
        match d {
            Draw::Section(t) => s.text_in(f.section, r, t, th.fg, DT_LEFT),
            Draw::Title(t) => s.text_in(f.title, r, t, th.fg, DT_LEFT),
            Draw::PageHead(pg) => self.draw_page_head(s, r, *pg),
            Draw::Link(pg, text) => {
                let hot = self.hover == Some(Hit::GoTo(*pg));
                s.round_rect(r, rad, Some(if hot { tint(0.08) } else { th.elev }), Some(th.border));
                s.text_in(f.body, inset(r, self.p(14), 0), text, th.fg, DT_LEFT);
                s.text_in(f.body, RECT { right: r.right - self.p(12), ..r }, "\u{203a}", th.fg_dim, DT_RIGHT);
            }
            Draw::BarPreview => self.draw_preview(s, r),
            Draw::LiveRow(i) => self.draw_live_row(s, r, *i),
            Draw::LiveBig => self.draw_live_big(s, r),
            Draw::LiveChoose(k) => self.draw_button(s, r, t!("Choose"), Hit::LiveChoose(*k), false),
            Draw::LiveReading(k) => {
                let Some(li) = form.live() else { return };
                let src = [&li.inner, &li.inner_elapsed, &li.outer, &li.outer_elapsed][(*k).min(3) as usize];
                if let Some(n) = src {
                    s.text_in(f.small, r, &reading(n), th.fg_dim, DT_LEFT);
                }
            }
            Draw::SysRow(i) => self.draw_sys_row(s, r, *i),
            Draw::Brackets => self.draw_brackets(s, r),
            Draw::Card => s.round_rect(
                r,
                self.p(RADIUS + 2),
                Some(blend(th.elev, th.fg, 0.035)),
                Some(blend(th.elev, th.border, 0.6)),
            ),
            Draw::Text(t, Tone::Note) => s.text_wrapped(f.small, r, t, th.fg_dim),
            Draw::Text(t, tone) => {
                let (font, c) = match tone {
                    Tone::Normal => (f.body, th.fg),
                    Tone::Dim => (f.body, th.fg_dim),
                    Tone::Note => (f.small, th.fg_dim),
                };
                s.text_in(font, r, t, c, DT_LEFT);
            }
            Draw::Field(fl) => self.draw_field(s, r, *fl),
            Draw::Toggle(t, text) => self.draw_toggle(s, r, *t, text),
            Draw::ToggleText(t, text) => self.draw_toggle(s, r, *t, text),
            Draw::Paired(i) => {
                let Some(name) = form.paired.get(*i) else { return };
                let on = form.e.paired_devices.iter().any(|p| p.eq_ignore_ascii_case(name));
                self.draw_pill(s, r, name, on, Hit::Paired(*i));
            }
            Draw::Layer(i, name) => self.draw_pill(s, r, name, form.live_layer == *i, Hit::Layer(*i)),
            Draw::Button(a, text) => self.draw_button(s, r, text, Hit::Act(*a), false),
            Draw::Accent(a, text) => self.draw_button(s, r, text, Hit::Act(*a), true),
            Draw::Menu(a, text) => {
                self.draw_button(s, RECT { right: r.right - self.p(16), ..r }, text, Hit::Act(*a), false);
                s.round_rect(r, rad, None, Some(th.border));
                s.text_in(f.glyph, RECT { left: r.right - self.p(26), ..r }, "\u{E70D}", th.fg_dim, DT_CENTER);
            }
            Draw::Banner(text) => {
                s.round_rect(r, rad, Some(tint(0.06)), Some(th.accent));
                let inner = RECT { left: r.left + self.p(14), right: r.right - self.p(160), ..r };
                s.text_in(f.body, inner, text, th.fg, DT_LEFT);
            }
            Draw::MakerPreview => self.draw_maker_preview(s, r),
            Draw::LivePreview => self.draw_live_preview(s, r),
            Draw::MakerColour(i) => self.draw_maker_colour(s, r, *i),
            Draw::MakerEmoji(i) => self.draw_maker_emoji(s, r, *i),
            Draw::Launch => self.draw_launch_styles(s, r),
            Draw::ColourSwatch(fl) => self.draw_colour_swatch(s, r, *fl),
            Draw::ColourClear(fl) => self.draw_button(s, r, t!("Clear"), Hit::ClearColour(*fl), false),
            Draw::Place(i) => {
                let b = crate::placement::Block::ALL[*i];
                let p = form.e.places.iter().find(|(x, _)| *x == b).map(|(_, p)| *p).unwrap_or_default();
                let hot = self.hover == Some(Hit::Place(*i));
                s.round_rect(r, rad, Some(if hot { blend(th.bg, th.fg, 0.06) } else { th.bg }), Some(th.border));
                s.text_in(f.body, inset(r, self.p(10), 0), &p.label(), th.fg, DT_LEFT);
                s.text_in(f.glyph, RECT { left: r.right - self.p(28), ..r }, "\u{E70D}", th.fg_dim, DT_CENTER);
            }
            Draw::Swatch(light) => {
                let (text, theme) =
                    if *light { (&form.e.bar_color_light, "light") } else { (&form.e.bar_color, "dark") };
                let c = Rgb::parse(text).unwrap_or(crate::theme::by_id(theme).bar_fill());
                s.round_rect(r, rad, Some(c), Some(blend(th.border, th.fg, 0.15)));
            }
            Draw::Theme | Draw::Language => {
                let theme = matches!(d, Draw::Theme);
                let hot = self.hover == Some(if theme { Hit::Theme } else { Hit::Language });
                s.round_rect(r, rad, Some(if hot { blend(th.bg, th.fg, 0.06) } else { th.bg }), Some(th.border));
                let name = if theme {
                    crate::lang::tr(crate::theme::by_id(&form.e.theme).name)
                } else {
                    language_name(&form.e.language)
                };
                s.text_in(f.body, inset(r, self.p(10), 0), name, th.fg, DT_LEFT);
                s.text_in(f.glyph, RECT { left: r.right - self.p(28), ..r }, "\u{E70D}", th.fg_dim, DT_CENTER);
            }
            Draw::Slider(sl) => self.draw_slider(s, r, *sl),
            Draw::Frame => s.round_rect(r, rad, None, Some(th.border)),
            Draw::Row(i) => self.draw_button_row(s, r, *i),
            Draw::BigIcon => {
                s.round_rect(r, rad, Some(th.bg), Some(th.border));
                if let Some(b) = form.button() {
                    self.draw_button_icon(s, &b.icon, r, f.mdi_big, self.p(26));
                }
            }
            Draw::Picture(_)
            | Draw::PictureTile(_)
            | Draw::PickRow(_)
            | Draw::ItemRow(_)
            | Draw::BatteryRow(_)
            | Draw::BatteryDefault
            | Draw::Chip(..) => self.draw_picker(s, r, d),
            Draw::Cell(i) => {
                let Some(name) = form.results.get(*i) else { return };
                let current = form.button().is_some_and(|b| b.icon == *name);
                let hot = self.hover == Some(Hit::Icon(*i));
                s.round_rect(
                    r,
                    rad,
                    Some(if hot { tint(0.08) } else { th.elev }),
                    Some(if current { th.accent } else { th.border }),
                );
                let g = crate::mdi::glyph(name).unwrap_or_default();
                s.text_in(f.mdi_cell, r, &g, th.fg, DT_CENTER);
            }
            Draw::IconName => self.draw_icon_name(s, r),
            Draw::Pin(i) => self.draw_pin(s, r, *i),
            Draw::SetRow(i) => self.draw_pin_set(s, r, *i),
            Draw::TrayRow(i) => self.draw_tray_row(s, r, *i),
            Draw::GroupRow(g) => self.draw_group_row(s, r, *g),
            // Drawn above.
            Draw::AirPodsCase
            | Draw::TrayArrow
            | Draw::MakerShape
            | Draw::MakerScope
            | Draw::Modes
            | Draw::Click
            | Draw::Open
            | Draw::OutDev(_)
            | Draw::Stay
            | Draw::BarEdge
            | Draw::StartPos
            | Draw::AppWheel
            | Draw::MiddleClick => {}
        }
    }

    /// A page's name while searching: a click opens the page.
    fn draw_page_head(&self, s: &Surface, r: RECT, pg: Page) {
        let th = self.theme;
        let f = &self.fonts;
        let hot = self.hover == Some(Hit::GoTo(pg));
        let (name, icon, _) = info(pg);
        s.fill(rect(r.left, r.bottom - 1, r.right - r.left, 1), th.border);
        s.text_in(
            f.mdi_row,
            rect(r.left, r.top, self.p(26), r.bottom - r.top),
            &crate::mdi::glyph(icon).unwrap_or_default(),
            th.accent,
            DT_CENTER,
        );
        s.text_in(f.title, RECT { left: r.left + self.p(34), ..r }, name, th.fg, DT_LEFT);
        s.text_in(
            f.small,
            RECT { right: r.right - self.p(4), ..r },
            t!("Open page \u{203a}"),
            if hot { th.fg } else { th.fg_dim },
            DT_RIGHT,
        );
    }

    /// The live icon being changed, large and as it is on the bar.
    fn draw_live_big(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let Some(li) = form.live() else { return };
        let big = r.bottom - r.top;
        s.round_rect(rect(r.left, r.top, big, big), rad, Some(self.preview_fill()), None);
        self.blend_live(s, li, r.left, r.top, big);
        let small = self.p(24);
        let strip = rect(r.left + big + self.p(16), r.top + (big - self.p(40)) / 2, self.p(120), self.p(40));
        s.round_rect(strip, rad, Some(self.preview_fill()), None);
        self.blend_live(s, li, strip.left + self.p(12), strip.top + (self.p(40) - small) / 2, small);
        s.text_in(
            f.small,
            RECT { left: strip.left + self.p(12) + small + self.p(10), ..strip },
            t!("On the bar"),
            th.fg_dim,
            DT_LEFT,
        );
    }

    /// A text box.
    fn draw_field(&self, s: &Surface, r: RECT, fl: Field) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let focused = unsafe { GetFocus() } == self.edit(fl) && !self.edit(fl).is_invalid();
        s.round_rect(r, rad, Some(th.bg), Some(if focused { th.fg_dim } else { th.border }));
        // The text box covers this while it's shown; drawn here for
        // when it's hidden (partly scrolled out of view).
        let text = form.text(fl);
        let (t, c) = if text.is_empty() {
            (fl.cue().to_string(), blend(th.bg, th.fg_dim, 0.7))
        } else if fl == Field::Token {
            ("\u{2022}".repeat(text.chars().count().min(40)), th.fg)
        } else {
            (text, th.fg)
        };
        s.text_in(f.body, inset(r, self.p(10), 0), &t, c, DT_LEFT);
    }

    /// The icon being made, large and at the tray's size.
    fn draw_maker_preview(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let Some(m) = &form.maker else { return };
        let big = self.p(96);
        let mut cache = m.preview.borrow_mut();
        if cache.as_ref().map(|(sp, sz, _)| sp != &m.spec || *sz != big) != Some(false) {
            let px = crate::icon_maker::premultiply(&crate::win::icon_maker::render(&m.spec, big as usize));
            *cache = Some((m.spec.clone(), big, px));
        }
        if let Some((_, _, px)) = cache.as_ref() {
            s.blend(px, r.left, r.top, big, big);
            // At the tray's size, on the bar's colour.
            let tray = self.p(16 * 3 / 2).max(16);
            let strip = rect(r.left + big + self.p(24), r.top + big / 2 - self.p(20), self.p(120), self.p(40));
            s.round_rect(strip, rad, Some(self.original), Some(th.border));
            let small = crate::resample::resize(px, big as usize, big as usize, tray as usize, tray as usize);
            s.blend(&small, strip.left + self.p(16), strip.top + (self.p(40) - tray) / 2, tray, tray);
            s.text_in(
                f.small,
                RECT { left: strip.left + self.p(16) + tray + self.p(10), ..strip },
                t!("On the bar"),
                th.fg_dim,
                DT_LEFT,
            );
        }
    }

    /// What the looks of every live icon come to, on a made-up one.
    fn draw_live_preview(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        // A made-up account in the theme's accent: inner ring behind
        // pace (time gone shows), outer ahead of it (darker part).
        let sample = crate::live_icon::LiveIcon {
            name: "sample".into(),
            kind: crate::live_icon::Kind::Rings,
            letter: "A".into(),
            color: th.accent,
            elapsed: None,
            ahead: None,
            track: None,
            letter_color: None,
            look: None,
            inner: Some("i".into()),
            inner_elapsed: Some("ie".into()),
            outer: Some("o".into()),
            outer_elapsed: Some("oe".into()),
            bar: false,
        };
        let v = crate::live_icon::Values {
            inner: Some(0.35),
            inner_elapsed: Some(0.6),
            outer: Some(0.7),
            outer_elapsed: Some(0.45),
        };
        let style = config::live_style(&form.e.sliders, &form.e.live_colors);
        let big = r.bottom - r.top;
        let px = crate::win::live_icon::pixels(&sample, &v, big as usize, &style);
        s.round_rect(rect(r.left, r.top, big, big), rad, Some(self.original), None);
        s.blend(&px, r.left, r.top, big, big);
        let tray = self.p(24);
        let small = crate::win::live_icon::pixels(&sample, &v, tray as usize, &style);
        let strip = rect(r.left + big + self.p(16), r.top + (big - self.p(40)) / 2, self.p(120), self.p(40));
        s.round_rect(strip, rad, Some(self.original), None);
        s.blend(&small, strip.left + self.p(12), strip.top + (self.p(40) - tray) / 2, tray, tray);
        s.text_in(
            f.small,
            RECT { left: strip.left + self.p(12) + tray + self.p(10), ..strip },
            t!("On the bar"),
            th.fg_dim,
            DT_LEFT,
        );
    }

    /// A background to choose in the icon maker.
    fn draw_maker_colour(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let form = &self.form;
        let Some(m) = &form.maker else { return };
        let Some(c) = crate::icon_maker::palette().get(i).copied() else { return };
        let on = m.spec.bg == c && m.spec.shape != crate::icon_maker::Shape::None;
        let hot = self.hover == Some(Hit::MakerColour(i));
        s.round_rect(
            r,
            r.right - r.left,
            Some(c),
            Some(if on {
                th.fg
            } else if hot {
                th.fg_dim
            } else {
                th.border
            }),
        );
        if on {
            s.round_rect(inset(r, self.p(3), self.p(3)), r.right - r.left, None, Some(th.fg));
        }
    }

    /// An emoji to choose in the icon maker.
    fn draw_maker_emoji(&self, s: &Surface, r: RECT, i: usize) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let Some(m) = &form.maker else { return };
        let e = crate::icon_maker::EMOJI[i];
        let on = m.spec.text == e;
        let hot = self.hover == Some(Hit::MakerEmoji(i));
        s.round_rect(
            r,
            rad,
            Some(if on {
                tint(0.14)
            } else if hot {
                tint(0.08)
            } else {
                th.elev
            }),
            Some(if on { th.accent } else { th.border }),
        );
        s.text_in(f.emoji, r, e, th.fg, DT_CENTER);
    }

    /// Each launch animation on a small bar, with a made-up app starting.
    fn draw_launch_styles(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let f = &self.fonts;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let tint = |t: f64| blend(th.elev, th.fg, t);
        let all = config::LaunchStyle::ALL;
        let gap = self.p(8);
        let w = (r.right - r.left - gap * (all.len() as i32 - 1)) / all.len() as i32;
        let fill = self.preview_fill();
        let (run_c, _) = self.preview_lines(fill);
        let t = self.anim0.elapsed().as_secs_f64();
        let sl = &form.e.sliders;
        for (i, st) in all.iter().enumerate() {
            let tile = rect(r.left + i as i32 * (w + gap), r.top, w, r.bottom - r.top);
            let on = form.e.launch_style == *st;
            let hot = self.hover == Some(Hit::Launch(i));
            s.round_rect(
                tile,
                rad,
                Some(if hot { tint(0.06) } else { th.elev }),
                Some(if on { th.accent } else { th.border }),
            );
            if on {
                s.round_rect(inset(tile, 1, 1), rad - 1, None, Some(th.accent));
            }
            let bar = rect(tile.left + self.p(10), tile.top + self.p(10), w - self.p(20), self.p(44));
            s.round_rect(bar, self.p(4), Some(fill), None);
            let cx = (bar.left + bar.right) / 2;
            let ic = self.p(sl.get(config::APP_ICON_SIZE) as i32).min(self.p(30));
            s.text_in(
                f.mdi_cell,
                rect(cx - ic, bar.top + self.p(3), ic * 2, ic + self.p(6)),
                &crate::mdi::glyph("web").unwrap_or_default(),
                blend(fill, th.fg, 0.55),
                DT_CENTER,
            );
            let line_h = self.p(sl.get(config::LINE_HEIGHT) as i32).max(1);
            let y = bar.bottom - self.p(sl.get(config::LINE_GAP) as i32) - line_h - self.p(2);
            let half = (self.p(sl.get(config::FOCUSED_WIDTH) as i32) / 2).max(2);
            crate::win::paint::launch_frame(
                &|x, y, w, h, c| s.rect(x, y, w, h, c),
                *st,
                fill,
                th.fg,
                (cx, y, half, line_h),
                t,
                run_c,
            );
            let label = RECT { top: bar.bottom + self.p(4), bottom: tile.bottom - self.p(4), ..tile };
            s.text_in(
                if on { f.bold } else { f.body },
                label,
                st.label(),
                if on || hot { th.fg } else { th.fg_dim },
                DT_CENTER,
            );
        }
    }

    /// A colour setting's swatch, struck through when it has no colour.
    fn draw_colour_swatch(&self, s: &Surface, r: RECT, fl: Field) {
        let th = self.theme;
        let rad = self.p(RADIUS);
        let form = &self.form;
        let text = form.text(fl);
        let c = if text.trim().eq_ignore_ascii_case("accent") { Some(th.accent) } else { Rgb::parse(&text) };
        let hot = self.hover == Some(Hit::PickColour(fl));
        let edge = if hot { th.fg } else { blend(th.border, th.fg, 0.15) };
        match c {
            Some(c) => s.round_rect(r, rad, Some(c), Some(edge)),
            None => {
                // No colour of its own: an empty swatch, struck through.
                s.round_rect(r, rad, Some(th.bg), Some(edge));
                let n = (r.right - r.left - self.p(10)).max(1);
                for k in 0..n {
                    s.rect(r.left + self.p(5) + k, r.bottom - self.p(5) - k, 1, 1, th.fg_dim);
                }
            }
        }
    }

    /// A slider, with a tick at its default.
    fn draw_slider(&self, s: &Surface, r: RECT, sl: Sl) {
        let th = self.theme;
        let f = &self.fonts;
        let form = &self.form;
        let range = sl.range();
        let v = sl.get(&form.e, form.live_sel);
        let (track, value_r) = self.slider_parts(r);
        let cy = r.top + self.p(CTRL_H) / 2;
        let line = self.p(4).max(3);
        let x_of = |n: u8| {
            track.left + ((n - range.min) as i32 * (track.right - track.left)) / (range.max - range.min).max(1) as i32
        };
        // The default's tick and its word, under the track.
        let dx = x_of(range.default);
        s.rect(dx - self.p(1).max(1) / 2, cy + self.p(6), self.p(1).max(1), self.p(6), th.fg_dim);
        let dw = self.p(110);
        s.text_in(f.small, rect(dx - dw / 2, cy + self.p(12), dw, self.p(16)), t!("Default"), th.fg_dim, DT_CENTER);
        s.round_rect(rect(track.left, cy - line / 2, track.right - track.left, line), line / 2, Some(th.border), None);
        let kx = x_of(v);
        s.round_rect(rect(track.left, cy - line / 2, kx - track.left, line), line / 2, Some(th.accent), None);
        let k = self.p(16);
        let hot = self.hover == Some(Hit::Slider(sl)) || matches!(self.drag, Some(Drag::Slider(d)) if d == sl);
        s.round_rect(rect(kx - k / 2, cy - k / 2, k, k), k / 2, Some(if hot { th.fg } else { th.accent }), Some(th.bg));
        s.text_in(f.body, RECT { top: r.top, bottom: r.top + self.p(CTRL_H), ..value_r }, &sl.text(v), th.fg, DT_LEFT);
    }

    /// The name of the icon under the pointer, else of the chosen one.
    fn draw_icon_name(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let f = &self.fonts;
        let form = &self.form;
        let text = match self.hover {
            Some(Hit::Icon(i)) => form.results.get(i).map(|n| n.to_string()),
            Some(Hit::Picture(i)) => self.pictures.get(i).map(|p| crate::icon_folder::stem(p).to_string()),
            _ => None,
        }
        .or_else(|| {
            form.button().map(|b| {
                if b.icon.is_empty() {
                    t!("No icon").into()
                } else if crate::icon_folder::is_picture(&b.icon) {
                    tf!("{icon} (current)", icon = crate::icon_folder::stem(&b.icon))
                } else {
                    tf!("{icon} (current)", icon = b.icon)
                }
            })
        })
        .unwrap_or_default();
        let text = if form.results.is_empty() && !matches!(self.hover, Some(Hit::Picture(_))) {
            t!("No icons match. Try another word.").into()
        } else {
            text
        };
        s.text_in(f.small, r, &text, th.fg_dim, DT_LEFT);
    }
}
