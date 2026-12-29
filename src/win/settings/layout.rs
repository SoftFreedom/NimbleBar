//! Laying a page out: the sections, rows and notes every page is made of, and
//! where the text boxes go.

use super::*;

impl Win {
    pub(super) fn relayout(&mut self) {
        let c = self.client();
        if self.surface.as_ref().map(|s| (s.w, s.h)) != Some((c.right.max(1), c.bottom.max(1))) {
            self.surface = Surface::new(c.right.max(1), c.bottom.max(1));
        }
        let v = self.view();
        let searching = self.searching();
        let max = if self.page == Page::Home && !searching { HOME_MAX_W } else { MAX_W };
        let cw = (v.right - v.left - self.p(PAD) * 2 - self.p(SCROLL_W)).min(self.p(max));
        self.cw = cw;
        self.pic_w = v.right - v.left - self.p(PAD) * 2 - self.p(SCROLL_W);
        if self.page == Page::Tray || searching {
            self.trows = tray::rows();
            self.tgroups = tray::groups();
        }
        if matches!(self.page, Page::Ha | Page::Chooser) || searching {
            self.read_pictures();
        }
        if self.page == Page::Clock || searching {
            self.read_batteries();
        }
        if (self.page == Page::Home || self.sticky()) && !searching {
            self.read_bar();
        }
        let query = if searching { crate::settings_search::words(&self.form.search) } else { Vec::new() };
        let mut l = L {
            items: Vec::new(),
            y: 0,
            cw,
            dpi: self.dpi,
            meter: self.meter.as_ref(),
            font: self.fonts.body,
            small: self.fonts.small,
            results: None,
            picks: None,
            card: None,
            query,
            sec: None,
            kw: String::new(),
            page_name: "",
            title_y: 0,
        };
        if !self.restart.is_empty() {
            // Only for changes that a running NimbleBar can't take on.
            let h = l.p(CTRL_H + 16);
            let bw = l.button_w(t!("Restart now")) + l.p(8);
            let text = tf!("Restart NimbleBar to use: {what}.", what = self.restart.join(", "));
            l.push(rect(0, l.y, l.cw, h), Draw::Banner(text));
            l.push(
                rect(l.cw - bw - l.p(8), l.y + l.p(8), bw, l.p(CTRL_H)),
                Draw::Accent(Act::RestartNow, t!("Restart now")),
            );
            l.y += h + l.p(12);
        }
        if searching {
            // Each page's matching sections under its name. Your bar's are
            // its parts, all of them, not only the one chosen there.
            let before = l.items.len();
            for pg in pages(self.form.e.smart_home, self.form.e.live_on) {
                let head = (l.items.len(), l.y);
                let hh = l.p(40);
                l.push(rect(0, l.y, l.cw, hh), Draw::PageHead(pg));
                l.y += hh;
                // Not "Your bar": every part would match "bar".
                l.page_name = if pg == Page::Home { "" } else { info(pg).0 };
                // What comes before the first section doesn't show.
                l.sec = Some((l.items.len(), l.y));
                if pg == Page::Home {
                    for b in Block::ALL {
                        self.layout_part(&mut l, b);
                    }
                } else {
                    self.layout_page(pg, &mut l);
                }
                l.close_card();
                l.end_section();
                if l.items.len() == head.0 + 1 {
                    l.items.truncate(head.0);
                    l.y = head.1;
                } else {
                    l.y += l.p(18);
                }
            }
            if l.items.len() == before {
                let t = tf!("No setting matches \u{201c}{words}\u{201d}.", words = self.form.search.trim());
                l.push(rect(0, l.y, l.cw, l.p(CTRL_H)), Draw::Text(t, Tone::Dim));
                l.y += l.p(CTRL_H);
            }
        } else {
            if !matches!(self.page, Page::Maker | Page::Chooser) && self.form.first != First::Choose {
                let (name, _, blurb) = info(self.page);
                let th = l.p(40);
                l.title_y = l.y;
                l.push(rect(0, l.y, l.cw, th), Draw::Title(name.into()));
                l.y += th;
                l.note(blurb, 0);
            }
            self.layout_page(self.page, &mut l);
            l.close_card();
        }
        let (items, y, results, picks) = (l.items, l.y, l.results, l.picks);
        if let Some(r) = results {
            self.form.results = r;
        }
        self.form.pick.rows = picks.unwrap_or_default();
        self.content_h = y + self.p(PAD);
        self.items = items;
        let max = (self.content_h - (v.bottom - v.top)).max(0);
        self.scroll = self.scroll.clamp(0, max);
        self.load_thumbs();
        self.place_edits();
        self.update_anim();
        self.invalidate();
    }

    pub(super) fn layout_page(&self, page: Page, l: &mut L) {
        match page {
            Page::Home => self.layout_home(l),
            Page::Appearance => self.layout_appearance(l),
            Page::Apps => self.layout_apps(l),
            Page::Sound => self.layout_sound(l),
            Page::Clock => self.layout_clock(l),
            Page::Tray => self.layout_tray(l),
            Page::Live => self.layout_live(l),
            Page::Ha => self.layout_ha(l),
            Page::Behaviour => self.layout_behaviour(l),
            Page::Advanced => self.layout_advanced(l),
            Page::Maker => self.layout_maker(l),
            Page::Chooser => self.layout_chooser(l),
        }
        if self.form.first == First::Guided && self.guided_last() {
            l.section(t!("Updates"));
            self.layout_daily_check(l);
        }
    }

    /// Each text box over its drawn field, shown only while the field is on
    /// this page and wholly in view.
    pub(super) fn place_edits(&self) {
        let v = self.view();
        let text_h = self.meter.as_ref().map(|m| m.text_size(self.fonts.body, "Ag").1).unwrap_or(self.p(19));
        for (f, h) in &self.edits {
            if *f == Field::Search {
                // In the rail, after the magnifier.
                let r = self.search_rect();
                let y = r.top + (r.bottom - r.top - text_h) / 2;
                let flags =
                    SWP_NOZORDER | SWP_NOACTIVATE | if self.search_shown() { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
                unsafe {
                    let _ =
                        SetWindowPos(*h, None, r.left + self.p(34), y, r.right - r.left - self.p(44), text_h, flags);
                }
                continue;
            }
            let spot =
                self.items.iter().find(|it| matches!(it.d, Draw::Field(x) if x == *f)).map(|it| self.to_client(it.r));
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe {
                match spot {
                    Some(r) if r.top >= v.top && r.bottom <= v.bottom => {
                        let y = r.top + (r.bottom - r.top - text_h) / 2;
                        let _ = SetWindowPos(
                            *h,
                            None,
                            r.left + self.p(10),
                            y,
                            r.right - r.left - self.p(20),
                            text_h,
                            flags | SWP_SHOWWINDOW,
                        );
                    }
                    _ => {
                        if GetFocus() == *h {
                            let _ = SetFocus(Some(self.hwnd));
                        }
                        let _ = SetWindowPos(*h, None, 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW);
                    }
                }
            }
        }
    }
}

/// Layout builder: items in page coordinates.
pub(super) struct L<'a> {
    pub(super) items: Vec<Item>,
    pub(super) y: i32,
    pub(super) cw: i32,
    pub(super) dpi: u32,
    pub(super) meter: Option<&'a Surface>,
    pub(super) font: HFONT,
    pub(super) small: HFONT,
    /// The icon grid's names, when the page has one.
    pub(super) results: Option<Vec<&'static str>>,
    /// The smart home devices listed under a box, when one is open.
    pub(super) picks: Option<Vec<crate::entity_pick::Choice>>,
    /// The open section's panel: where its `Draw::Card` goes in `items`,
    /// and the top of its first row.
    pub(super) card: Option<(usize, i32)>,
    /// Searching: the words typed. A section stays only when its
    /// words, with the page's name and its `keywords`, hold them all.
    pub(super) query: Vec<String>,
    /// The open section's first item and the y before it, to take it out
    /// again when it doesn't match.
    pub(super) sec: Option<(usize, i32)>,
    /// Words a section is found by besides the ones it shows.
    pub(super) kw: String,
    pub(super) page_name: &'static str,
    /// Where the page's title is, for buttons on its row.
    pub(super) title_y: i32,
}

impl L<'_> {
    pub(super) fn p(&self, d: i32) -> i32 {
        px(d, self.dpi)
    }

    pub(super) fn push(&mut self, r: RECT, d: Draw) {
        self.items.push(Item { r, d });
    }

    pub(super) fn width(&self, s: &str) -> i32 {
        self.meter.map(|m| m.text_size(self.font, s).0).unwrap_or(s.len() as i32 * self.p(7))
    }

    /// A heading, and a panel behind the rows that follow it, up to the
    /// next heading (Windows 11 Settings' look).
    pub(super) fn section(&mut self, t: &str) {
        self.close_card();
        self.end_section();
        self.sec = Some((self.items.len(), self.y));
        self.kw.clear();
        self.y += if self.items.is_empty() { self.p(6) } else { self.p(22) };
        let h = self.p(24);
        self.push(rect(0, self.y, self.cw, h), Draw::Section(t.into()));
        self.y += h + self.p(10) + self.p(CARD_PAD);
        self.card = Some((self.items.len(), self.y - self.p(CARD_PAD)));
    }

    /// While searching, take the section just ended back out unless it
    /// matches; what comes before a page's first section never shows.
    pub(super) fn end_section(&mut self) {
        let Some((at, y)) = self.sec.take() else { return };
        if self.query.is_empty() {
            return;
        }
        let heading = matches!(self.items.get(at).map(|i| &i.d), Some(Draw::Section(_)));
        let mut text = format!("{} {}", self.page_name, self.kw);
        for it in &self.items[at..] {
            match &it.d {
                Draw::Section(t) | Draw::Text(t, _) => text.push_str(t),
                Draw::Toggle(_, t) | Draw::Button(_, t) | Draw::Accent(_, t) | Draw::Link(_, t) => text.push_str(t),
                Draw::ToggleText(_, t) => text.push_str(t),
                Draw::Place(i) => text.push_str(Block::ALL.get(*i).map(|b| b.name()).unwrap_or("")),
                Draw::LiveChoose(_) => text.push_str(t!("choose")),
                Draw::Chip(_, _, t) => text.push_str(t),
                _ => {}
            }
            text.push(' ');
        }
        if !heading || !crate::settings_search::matches(&text, &self.query) {
            self.items.truncate(at);
            self.y = y;
        }
    }

    /// Words this section is found by, beyond the ones it shows.
    pub(super) fn keywords(&mut self, words: &str) {
        self.kw.push(' ');
        self.kw.push_str(words);
    }

    /// A button to another page.
    pub(super) fn link(&mut self, to: Page, text: &'static str) {
        let w = self.button_w(text) + self.p(20);
        self.push(rect(0, self.y, w, self.p(CTRL_H)), Draw::Link(to, text));
        self.next_row();
    }

    /// End the open section's panel at the last row.
    pub(super) fn close_card(&mut self) {
        if let Some((at, top)) = self.card.take() {
            let bottom = self.y - self.p(ROW_GAP) + self.p(CARD_PAD);
            let pad = self.p(CARD_PAD);
            let r = RECT { left: -pad, top, right: self.cw + pad, bottom: bottom.max(top + pad) };
            self.items.insert(at, Item { r, d: Draw::Card });
            self.y = bottom + self.p(ROW_GAP);
        }
    }

    pub(super) fn label(&mut self, t: &str) -> i32 {
        let h = self.p(CTRL_H);
        self.push(rect(0, self.y, self.p(LABEL_W), h), Draw::Text(t.into(), Tone::Normal));
        self.p(LABEL_W)
    }

    pub(super) fn next_row(&mut self) {
        self.y += self.p(CTRL_H + ROW_GAP);
    }

    pub(super) fn field_row(&mut self, label: &str, f: Field) {
        let x = self.label(label);
        self.push(rect(x, self.y, self.cw - x, self.p(CTRL_H)), Draw::Field(f));
        self.next_row();
    }

    /// A note, wrapped to the page's width (it used to be cut off with an
    /// ellipsis).
    pub(super) fn note(&mut self, t: &str, x: i32) {
        let w = self.cw - x;
        let h = self.meter.map(|m| m.wrapped_height(self.small, t, w)).unwrap_or(self.p(18)).max(self.p(16));
        self.push(rect(x, self.y - self.p(4), w, h), Draw::Text(t.into(), Tone::Note));
        self.y += h + self.p(8);
    }

    pub(super) fn button_w(&self, t: &str) -> i32 {
        self.width(t) + self.p(30)
    }

    /// A colour: its swatch (click to pick), the #RRGGBB box beside it, and
    /// Clear for the default.
    pub(super) fn colour_row(&mut self, label: &str, f: Field) {
        let h = self.p(CTRL_H);
        let x = self.label(label);
        self.push(rect(x, self.y, h, h), Draw::ColourSwatch(f));
        let fx = x + h + self.p(10);
        self.push(rect(fx, self.y, self.p(200), h), Draw::Field(f));
        let cw = self.button_w(t!("Clear"));
        self.push(rect(fx + self.p(210), self.y, cw, h), Draw::ColourClear(f));
        self.next_row();
    }

    /// A labelled slider, with room under it for the Default tick's word.
    pub(super) fn slider(&mut self, label: &str, sl: Sl) {
        let x = self.label(label);
        let w = (self.cw - x).min(self.p(420));
        self.push(rect(x, self.y, w, self.p(CTRL_H + 16)), Draw::Slider(sl));
        self.y += self.p(CTRL_H + 16 + ROW_GAP);
    }

    /// Toggles, one row each: the words on the left and an on/off switch
    /// at the row's right end; the whole row is the target.
    pub(super) fn toggles(&mut self, list: &[(Tog, &'static str)]) {
        let h = self.p(TOGGLE_H);
        for &(t, text) in list {
            self.push(rect(0, self.y, self.cw, h), Draw::Toggle(t, text));
            self.y += h + self.p(2);
        }
        self.y += self.p(ROW_GAP);
    }
}
