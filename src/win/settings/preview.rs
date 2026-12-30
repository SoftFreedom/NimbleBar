//! The picture of the bar in the window, with the settings as they are being
//! changed.

use super::*;

impl Win {
    /// The bar's colour as the form has it: the theme's or the chosen one,
    /// at the chosen brightness.
    pub(super) fn preview_fill(&self) -> Rgb {
        let th = self.theme;
        let e = &self.form.e;
        let base = th.fill(Rgb::parse(&e.bar_color), Rgb::parse(&e.bar_color_light));
        th.shaded(base, e.sliders.get(config::BAR_BRIGHTNESS))
    }

    /// The real bar's pixels for `dip`, at its screen's DPI and the form's
    /// icon scale (`App::bpx`). The picture lays the bar out in these, as
    /// the bar does, then shrinks the whole of it alike.
    pub(super) fn bp(&self, dip: i32) -> i32 {
        let scale = self.form.e.sliders.get(config::MAIN_ICON_SIZE) as i64;
        ((dip as i64 * self.geo.dpi as i64 * scale + 4800) / 9600) as i32
    }

    /// The real bar's height at the form's settings (`App::bar_h`).
    pub(super) fn real_bar_h(&self) -> i32 {
        self.bp(crate::win::app::BAR_H) * self.form.e.sliders.get(config::BAR_HEIGHT) as i32 / 100
    }

    /// The picture's height when it's `w` wide: the bar with room above
    /// and below for the outlines.
    pub(super) fn preview_h(&self, w: i32) -> i32 {
        let l = self.pic_layout(w);
        self.real_bar_h() * l.n / l.d + self.p(PIC_MARGIN * 2)
    }

    /// The bar inside the picture's rect, centred.
    pub(super) fn preview_bar(&self, r: RECT) -> RECT {
        self.bar_in(r, &self.pic_layout(r.right - r.left))
    }

    pub(super) fn bar_in(&self, r: RECT, l: &PicLayout) -> RECT {
        let (bw, bh) = (l.width * l.n / l.d, (self.real_bar_h() * l.n / l.d).max(1));
        let left = r.left + (r.right - r.left - bw) / 2;
        let top = r.top + (r.bottom - r.top - bh) / 2;
        RECT { left, top, right: left + bw, bottom: top + bh }
    }

    /// A cached font of `px` pixels.
    pub(super) fn pfont(&self, px: i32, family: &'static str) -> HFONT {
        let px = px.max(1);
        let mut cache = self.pfonts.borrow_mut();
        if let Some((_, _, f)) = cache.iter().find(|(p, fam, _)| *p == px && *fam == family) {
            return *f;
        }
        if cache.len() > 40 {
            for (_, _, f) in cache.drain(..) {
                delete_font(f);
            }
        }
        let f = font(px, 400, family);
        cache.push((px, family, f));
        f
    }

    /// The clock's two lines as the bar shows them now.
    pub(super) fn clock_segs(&self) -> (Vec<crate::clock::Seg>, Vec<crate::clock::Seg>) {
        crate::win::with_app(|a| a.clock_lines()).unwrap_or_else(|| {
            let seg = |t: &str| crate::clock::Seg { text: t.into(), dim: false };
            (vec![seg("12:34")], vec![seg("12/22/2026")])
        })
    }

    /// The clock's time, AM/PM and date fonts at `px(dip)` pixels per DIP.
    pub(super) fn clock_fonts_at(&self, px: &dyn Fn(i32) -> i32) -> (HFONT, HFONT, HFONT) {
        let sl = &self.form.e.sliders;
        // As `App::make_clock_fonts`: smaller on a bar too low for both.
        let bar_h = px(crate::win::app::BAR_H) * sl.get(config::BAR_HEIGHT) as i32 / 100;
        let (t, d) = crate::clock::fit_sizes(
            px(sl.get(config::CLOCK_SIZE) as i32),
            px(sl.get(config::DATE_SIZE) as i32),
            px(1),
            bar_h,
        );
        (self.pfont(t, "Segoe UI"), self.pfont(t / 2, "Segoe UI"), self.pfont(d, "Segoe UI"))
    }

    /// Every part the picture shows, left to right, with where it sits: the
    /// bar's own layout (`App::relayout`) at the screen's width, in the real
    /// bar's pixels, then shrunk into the picture.
    pub(super) fn preview_parts(&self, r: RECT) -> Vec<Part> {
        let l = self.pic_layout(r.right - r.left);
        let bar = self.bar_in(r, &l);
        let q = |x: i32| bar.left + x * l.n / l.d;
        l.pieces
            .into_iter()
            .map(|(block, tog, on, x, w, look)| Part {
                block,
                tog,
                on,
                r: RECT { left: q(x), right: q(x + w), top: bar.top, bottom: bar.bottom },
                look,
            })
            .collect()
    }

    /// The bar laid out for a picture `w` wide: `App::relayout`'s layout in
    /// the real bar's pixels, then fitted. The pieces keep the bar's sizes;
    /// the two empty spaces (before the middle and after it) give way
    /// first, down to a short gap each, and only if it still doesn't fit
    /// does the whole of it shrink (as big as the real
    /// bar, with some but not all of its empty space cut).
    pub(super) fn pic_layout(&self, pic_w: i32) -> PicLayout {
        use crate::win::app::{ITEM_W, PAD as BAR_PAD, TRAY_W};
        use crate::win::paint::CHEVRON_W;
        let e = &self.form.e;
        let sl = &e.sliders;
        let bp = |d: i32| self.bp(d);
        let unit = bp(ITEM_W);
        let smart_built = cfg!(feature = "home-assistant") || cfg!(feature = "hue");
        let show_off = self.page == Page::Home && self.form.show_off;
        let mut blocks: Vec<(Block, Vec<Piece>)> = Vec::new();
        for b in Block::ALL {
            let mut v = Vec::new();
            match b {
                Block::Start => {
                    v.push((Some(Tog::OwnStart), e.start_button != config::StartButton::Hidden, unit, Look::Start))
                }
                Block::Smart => {
                    let on = e.smart_home && smart_built;
                    if e.buttons.is_empty() {
                        for g in ["lightbulb-outline", "fan", "power-plug"] {
                            v.push((Some(Tog::SmartHome), false, unit, Look::Glyph(g)));
                        }
                    } else {
                        for i in 0..e.buttons.len() {
                            v.push((Some(Tog::SmartHome), on, unit, Look::Smart(i)));
                        }
                    }
                }
                Block::TaskView => v.push((None, true, unit, Look::Fluent("\u{E7C4}", 16, true))),
                Block::Apps => {
                    let w = bp(sl.get(config::APP_WIDTH) as i32).max(1);
                    if self.bar_apps.is_empty() {
                        for (i, g) in ["folder-outline", "web", "email-outline", "music-note", "console-line"]
                            .into_iter()
                            .enumerate()
                        {
                            v.push((
                                if i == 1 { Some(Tog::Playing) } else { None },
                                true,
                                w,
                                Look::SampleApp(g, i < 4, i == 1),
                            ));
                        }
                    } else {
                        let playing = self.bar_app_playing.iter().position(|p| *p).unwrap_or(0);
                        for it in &self.bar_row {
                            match it {
                                crate::win::tasks::RowItem::App(i) if *i < self.bar_apps.len() => v.push((
                                    if *i == playing { Some(Tog::Playing) } else { None },
                                    true,
                                    w,
                                    Look::App(*i),
                                )),
                                crate::win::tasks::RowItem::App(_) => {}
                                crate::win::tasks::RowItem::Sep(_, divider) => v.push((
                                    None,
                                    true,
                                    bp(if *divider {
                                        crate::win::paint::DIVIDER_W
                                    } else {
                                        crate::win::paint::SPACER_W
                                    }),
                                    Look::Sep(*divider),
                                )),
                            }
                        }
                    }
                }
                Block::Live => {
                    let on_bar: Vec<usize> = if e.live_on {
                        e.live_icons.iter().enumerate().filter(|(_, l)| l.bar).map(|(i, _)| i).collect()
                    } else {
                        Vec::new()
                    };
                    if on_bar.is_empty() {
                        v.push((Some(Tog::LiveOn), false, unit, Look::SampleLive));
                    }
                    for i in on_bar {
                        v.push((None, true, unit, Look::Live(i)));
                    }
                }
                Block::Tray => {
                    let w = bp(TRAY_W.max(sl.get(config::TRAY_ICON_SIZE) as i32 + 14));
                    if self.bar_tray.is_empty() {
                        for g in ["cloud-outline", "shield-check-outline", "message-outline"] {
                            v.push((None, false, w, Look::Glyph(g)));
                        }
                    }
                    for i in 0..self.bar_tray.len() {
                        v.push((None, true, w, Look::Tray(i)));
                    }
                    let at = if e.tray_arrow_left { 0 } else { v.len() };
                    // As on the bar, only with an icon behind it.
                    let on = tray::count(tray::Area::Overflow) > 0;
                    v.insert(at, (None, on, bp(CHEVRON_W), Look::Fluent("\u{E70E}", 12, false)));
                }
                Block::System => {
                    // In the order set (`system_order`), as the bar has it,
                    // each piece as wide as the bar makes it.
                    for item in crate::placement::sys_order(&e.system_order) {
                        use crate::placement::SysItem as S;
                        match item {
                            S::Batteries => {
                                // The ones the bar shows now; a faint AirPods
                                // stands for them while none is low.
                                for i in 0..self.geo.batteries.len() {
                                    v.push((Some(Tog::AirPods), true, unit, Look::Battery(i)));
                                }
                                if self.geo.batteries.is_empty() {
                                    v.push((Some(Tog::AirPods), false, unit, Look::Glyph("earbuds-outline")));
                                }
                            }
                            S::Keyboard => v.push((
                                Some(Tog::Keyboard),
                                e.keyboard_button,
                                unit,
                                Look::Fluent("\u{E765}", 18, false),
                            )),
                            // These three show only once turned on, even
                            // faint.
                            S::Language if e.language_button => v.push((Some(Tog::Language), true, bp(36), Look::Lang)),
                            S::Camera if e.camera_indicator => {
                                v.push((Some(Tog::Camera), true, unit, Look::Fluent("\u{E722}", 16, false)))
                            }
                            S::Mic if e.mic_indicator => {
                                v.push((Some(Tog::Mic), true, unit, Look::Fluent("\u{E720}", 16, false)))
                            }
                            S::Language | S::Camera | S::Mic => {}
                            S::Airplane => {
                                v.push((Some(Tog::Airplane), e.airplane_button, unit, Look::Glyph("airplane")))
                            }
                            S::NightLight => v.push((
                                Some(Tog::NightLight),
                                e.night_light_button,
                                unit,
                                Look::Glyph("weather-night"),
                            )),
                            S::Focus => {
                                v.push((Some(Tog::Focus), e.focus_button, unit, Look::Glyph("minus-circle-outline")))
                            }
                            S::Quick => {
                                v.push((Some(Tog::Quick), e.quick_settings, unit, Look::Fluent("\u{E712}", 16, false)))
                            }
                            S::Wifi if self.geo.wifi => v.push((None, true, unit, Look::Fluent("\u{E701}", 18, false))),
                            S::Bluetooth if self.geo.bt => {
                                v.push((None, true, unit, Look::Fluent("\u{E702}", 15, false)))
                            }
                            S::Wifi | S::Bluetooth => {}
                            S::Outputs => {
                                for o in ["headphones", "speaker"] {
                                    v.push((Some(Tog::BarOutputs), e.bar_outputs, unit, Look::Glyph(o)));
                                }
                            }
                            S::VolumeSlider => v.push((
                                Some(Tog::BarVolume),
                                e.bar_volume,
                                bp(sl.get(config::VOL_BAR_WIDTH) as i32),
                                Look::Slider,
                            )),
                            S::Volume => v.push((None, true, unit, Look::Fluent("\u{E767}", 18, false))),
                            S::PcBattery if has_battery() => {
                                v.push((Some(Tog::PcBattery), e.pc_battery, unit, Look::Glyph("battery-70")))
                            }
                            S::PcBattery => {}
                        }
                    }
                }
                Block::Clock => {
                    // As wide as the bar makes it (`App::clock_width`).
                    let (t, d) = self.clock_segs();
                    let (tf, sf, df) = self.clock_fonts_at(&bp);
                    let tw = |f: HFONT, s: &str| self.meter.as_ref().map(|m| m.text_size(f, s).0).unwrap_or(0);
                    let digits = t.first().map(|g| tw(tf, &g.text)).unwrap_or(0);
                    let ampm = t.get(1).map(|g| tw(sf, &g.text) + bp(2)).unwrap_or(0);
                    let date: i32 = d.iter().map(|g| tw(df, &g.text)).sum();
                    v.push((None, true, (digits + ampm * 2).max(date).max(bp(56)) + bp(16), Look::Clock));
                }
                Block::Notifications => v.push((
                    Some(Tog::Notifications),
                    e.notifications_button,
                    unit,
                    Look::Fluent("\u{E91C}", 16, false),
                )),
                Block::Media => {
                    for g in ["\u{E892}", "\u{E768}", "\u{E893}"] {
                        v.push((Some(Tog::BarMedia), e.bar_media, bp(30), Look::Fluent(g, 14, false)));
                    }
                }
            }
            // What's off shows, faint, only on Your bar with "Show parts
            // that are off" on (as it starts, so a first look shows what
            // there is); otherwise it's gone, and a part with nothing on is
            // gone with its bracket.
            if !show_off {
                v.retain(|p| p.1);
            }
            if v.is_empty() {
                continue;
            }
            blocks.push((b, v));
        }
        let zones = crate::placement::arrange(&e.places, e.start_button.first(e.bar_edge));
        let width = self.geo.mon_w;
        let sd = bp(10);
        let pad = bp(BAR_PAD);
        let sum = |v: &[Piece]| v.iter().map(|p| p.2).sum::<i32>();
        // The apps fill what's left: as many buttons as fit.
        let fixed: i32 = blocks.iter().filter(|(b, _)| *b != Block::Apps).map(|(_, v)| sum(v)).sum();
        let room = width - sd - fixed - pad * 2 - bp(BAR_PAD / 2);
        let mut app_icon = bp(sl.get(config::APP_ICON_SIZE) as i32);
        if let Some((_, v)) = blocks.iter_mut().find(|(b, _)| *b == Block::Apps) {
            // As `App::relayout`: they get smaller before any is left out.
            let is_sep = |p: &Piece| matches!(p.3, Look::Sep(_));
            let seps: i32 = v.iter().filter(|p| is_sep(p)).map(|p| p.2).sum();
            let n = v.iter().filter(|p| !is_sep(p)).count();
            let size = crate::placement::AppSize {
                width: bp(sl.get(config::APP_WIDTH) as i32),
                icon: app_icon,
                least_icon: bp(crate::win::app::LEAST_ICON),
                air: bp(8),
                least_air: bp(4),
            };
            let (aw, ic) = crate::placement::app_fit(size, n, room - seps);
            app_icon = ic;
            let mut used = 0;
            let mut fit = 0;
            for p in v.iter_mut() {
                if !is_sep(p) {
                    p.2 = aw;
                }
                used += p.2;
                if used > room {
                    break;
                }
                fit += 1;
            }
            v.truncate(fit.max(1));
        }
        let width_of = |b: &Block| blocks.iter().find(|(x, _)| x == b).map(|(_, v)| sum(v)).unwrap_or(0);
        // Where each zone starts, as `App::relayout` puts them.
        let left0 = bp(BAR_PAD / 2);
        let left_end = if zones[0].is_empty() { 0 } else { left0 + zones[0].iter().map(width_of).sum::<i32>() };
        let right_start = width - sd - zones[2].iter().map(width_of).sum::<i32>();
        let mid = &zones[1];
        let core_from = mid.iter().position(|b| matches!(b, Block::TaskView | Block::Apps));
        let core_to = mid.iter().rposition(|b| matches!(b, Block::TaskView | Block::Apps));
        let (before, core): (i32, i32) = match (core_from, core_to) {
            (Some(a), Some(z)) => (mid[..a].iter().map(width_of).sum(), mid[a..=z].iter().map(width_of).sum()),
            _ => (0, mid.iter().map(width_of).sum()),
        };
        let total: i32 = mid.iter().map(width_of).sum();
        let mut mx = width / 2 - core / 2 - before;
        if mx + total > right_start - pad {
            mx = right_start - pad - total;
        }
        mx = mx.max(left_end + pad);
        // Fitted to the picture: the empty spaces give way first.
        let pic_w = pic_w.max(1);
        let (g1, g2) = ((mx - left_end).max(0), (right_start - mx - total).max(0));
        let content = width - g1 - g2;
        let min_gap = bp(64);
        let (g1n, g2n, n, d) = if width <= pic_w {
            (g1, g2, 1, 1)
        } else if content + g1.min(min_gap) + g2.min(min_gap) <= pic_w {
            let free = pic_w - content;
            let a = if g1 + g2 > 0 { (g1 as i64 * free as i64 / (g1 + g2) as i64) as i32 } else { 0 };
            (a, free - a, 1, 1)
        } else {
            let (a, z) = (g1.min(min_gap), g2.min(min_gap));
            (a, z, pic_w, content + a + z)
        };
        let shift = [0, g1n - g1, g1n - g1 + g2n - g2];
        let mut pieces = Vec::new();
        for (zi, z) in zones.iter().enumerate() {
            let mut x = [left0, mx, right_start][zi] + shift[zi];
            for b in z {
                if let Some((_, v)) = blocks.iter().find(|(x, _)| x == b) {
                    for (tog, on, w, look) in v {
                        pieces.push((*b, *tog, *on, x, *w, *look));
                        x += w;
                    }
                }
            }
        }
        PicLayout { n, d, width: content + g1n + g2n, app_icon, pieces }
    }

    /// Where a dragged part can land: (zone, index among the others there,
    /// client x).
    pub(super) fn preview_slots(&self, r: RECT, dragged: Block) -> Vec<(usize, usize, i32)> {
        let e = &self.form.e;
        let parts = self.preview_parts(r);
        let zones = crate::placement::arrange(&e.places, e.start_button.first(e.bar_edge));
        let bar = self.preview_bar(r);
        let mut out = Vec::new();
        for (zi, z) in zones.iter().enumerate() {
            let rest: Vec<Block> = z.iter().copied().filter(|b| *b != dragged).collect();
            if rest.is_empty() {
                let x = [bar.left + self.p(8), (bar.left + bar.right) / 2, bar.right - self.p(14)][zi];
                out.push((zi, 0, x));
                continue;
            }
            for (i, b) in rest.iter().enumerate() {
                if let Some(br) = block_rect(&parts, *b) {
                    out.push((zi, i, br.left - self.p(3)));
                    if i + 1 == rest.len() {
                        out.push((zi, i + 1, br.right + self.p(3)));
                    }
                }
            }
        }
        out
    }

    /// The running and focused line colours, as `App::line_colours` makes
    /// them from the form.
    pub(super) fn preview_lines(&self, fill: Rgb) -> (Rgb, Rgb) {
        let th = self.theme;
        let t = self.form.e.sliders.get(config::ACTIVE_INDICATOR) as f64 / 100.0;
        let chosen = match self.form.e.line_color.as_str() {
            "" => None,
            "accent" => Some(th.accent),
            c => Rgb::parse(c),
        };
        match chosen {
            None => (th.fg_dim, blend(th.fg_dim, th.fg, t)),
            Some(c) => {
                let dim = blend(fill, c, 0.6);
                (dim, blend(dim, c, t.max(0.3)))
            }
        }
    }

    /// A live icon at `size`, with its values now and the form's look.
    pub(super) fn blend_live(&self, s: &Surface, li: &crate::live_icon::LiveIcon, x: i32, y: i32, size: i32) {
        let v = crate::win::with_app(|a| a.live_values(li)).unwrap_or_default();
        let style = config::live_style_for(li, &self.form.e.sliders, &self.form.e.live_colors);
        let px = crate::win::live_icon::pixels(li, &v, size.max(1) as usize, &style);
        unsafe {
            let _ = GdiFlush();
        }
        s.blend(&px, x, y, size, size);
    }

    /// The bar, drawn as `App::draw` draws it at the form's settings, shrunk
    /// into the picture.
    pub(super) fn draw_preview(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let e = &self.form.e;
        let sl = &e.sliders;
        let fill = self.preview_fill();
        let bar = self.preview_bar(r);
        let (n, d, app_icon) = {
            let l = self.pic_layout(r.right - r.left);
            (l.n, l.d, l.app_icon)
        };
        // A bar DIP, in the picture.
        let b = |dip: i32| (self.bp(dip) * n / d).max(1);
        let show_off = self.page == Page::Home && self.form.show_off;
        // The bar: one flat fill, edged so it shows on the window.
        s.fill(inset(bar, -1, -1), th.border);
        s.fill(bar, fill);
        let text = blend(fill, th.fg, sl.get(config::TEXT_BRIGHTNESS) as f64 / 100.0);
        let text_dim = blend(fill, th.fg_dim, sl.get(config::TEXT_BRIGHTNESS) as f64 / 100.0);
        let sys = blend(fill, text, sl.get(config::SYSTEM_ICON_BRIGHTNESS) as f64 / 100.0);
        let sys_dim = blend(fill, text_dim, sl.get(config::SYSTEM_ICON_BRIGHTNESS) as f64 / 100.0);
        let faint = blend(fill, th.fg, 0.2);
        let (run_c, focus_c) = self.preview_lines(fill);
        let (run_w, focus_w, line_h, line_gap) = (
            b(sl.get(config::RUNNING_WIDTH) as i32),
            b(sl.get(config::FOCUSED_WIDTH) as i32),
            b(sl.get(config::LINE_HEIGHT) as i32),
            self.bp(sl.get(config::LINE_GAP) as i32) * n / d,
        );
        let style = config::live_style(&e.sliders, &e.live_colors);
        let sample = crate::live_icon::Values {
            inner: Some(0.35),
            inner_elapsed: Some(0.6),
            outer: Some(0.7),
            outer_elapsed: Some(0.45),
        };
        let glyphs = crate::win::surface::glyph_family();
        let mdi = self.pfont(b(crate::win::app::MDI_DIP), crate::mdi::FAMILY);
        let parts = self.preview_parts(r);
        let dragging = match self.drag {
            Some(Drag::Part { b, from, x }) => Some((b, x - from)),
            _ => None,
        };
        unsafe {
            let _ = GdiFlush();
        }
        for p in &parts {
            let media = blend(fill, sys, sl.get(config::MEDIA_BRIGHTNESS) as f64 / 100.0);
            let c = if !p.on {
                faint
            } else if p.block == Block::System || p.block == Block::Notifications {
                sys
            } else if p.block == Block::Media {
                media
            } else {
                text
            };
            let (cx, cy) = ((p.r.left + p.r.right) / 2, (p.r.top + p.r.bottom) / 2);
            match p.look {
                Look::Start => {
                    let (sq, gap) = (b(7), b(2));
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        s.rect(
                            cx - sq - gap / 2 + dx * (sq + gap),
                            cy - sq - gap / 2 + dy * (sq + gap),
                            sq,
                            sq,
                            if p.on { text } else { faint },
                        );
                    }
                }
                Look::Fluent(g, dip, dim) => {
                    let c = if dim && p.on { text_dim } else { c };
                    s.text_in(self.pfont(b(dip), glyphs), p.r, g, c, DT_CENTER);
                }
                Look::Glyph(g) => s.text_in(mdi, p.r, &crate::mdi::glyph(g).unwrap_or_default(), c, DT_CENTER),
                Look::Smart(i) => {
                    let icon = e.buttons.get(i).map(|b| b.icon.as_str()).unwrap_or("");
                    if crate::icon_folder::is_picture(icon) {
                        let side = (p.r.right - p.r.left).min(p.r.bottom - p.r.top) * 2 / 3;
                        crate::win::icons::draw_picture(
                            s,
                            icon,
                            if p.on { 0 } else { 55 },
                            (p.r.left + p.r.right - side) / 2,
                            (p.r.top + p.r.bottom - side) / 2,
                            side,
                        );
                    } else {
                        s.text_in(
                            mdi,
                            p.r,
                            &crate::mdi::glyph(icon).unwrap_or_default(),
                            if p.on { text_dim } else { faint },
                            DT_CENTER,
                        );
                    }
                }
                Look::Lang => {
                    let (a, z) = self.geo.lang.clone().unwrap_or_else(|| ("ENG".into(), "US".into()));
                    let df = self.pfont(b(sl.get(config::DATE_SIZE) as i32), "Segoe UI");
                    s.text_in(df, RECT { bottom: cy, ..p.r }, &a, c, DT_CENTER);
                    s.text_in(df, RECT { top: cy, ..p.r }, &z, if p.on { text_dim } else { faint }, DT_CENTER);
                }
                Look::Battery(i) => {
                    if let Some(bt) = self.geo.batteries.get(i) {
                        let mut icon = crate::mdi::glyph(bt.kind.mdi()).unwrap_or_default();
                        if bt.charging {
                            icon.push_str(&crate::mdi::glyph(crate::battery::CHARGING_MDI).unwrap_or_default());
                        }
                        let pct = format!("{}%", bt.level);
                        let (mf, tf) = (self.pfont(b(15), crate::mdi::FAMILY), self.pfont(b(11), crate::lang::font()));
                        let (iw, ih) = s.text_size(mf, &icon);
                        let (tw, tth) = s.text_size(tf, &pct);
                        let trim = ih / 5;
                        let top = cy - (ih - trim + tth) / 2 - trim / 2;
                        s.text(mf, cx - iw / 2, top, &icon, text_dim);
                        let base = if bt.stale { text_dim } else { text };
                        s.text(
                            tf,
                            cx - tw / 2,
                            top + ih - trim,
                            &pct,
                            if bt.level < 20 { blend(base, th.bad, 0.45) } else { base },
                        );
                    }
                }
                Look::App(_) | Look::SampleApp(..) => {
                    let ic = (app_icon * n / d).max(1);
                    let (ix, iy) = (cx - ic / 2, cy - ic / 2 - b(1));
                    let (running, active, playing) = match p.look {
                        Look::App(i) => {
                            let bt = &self.bar_apps[i];
                            let dim = crate::tray_layout::effective_dim(
                                self.bar_app_dims.get(i).copied().unwrap_or(0),
                                sl.get(config::APP_DIM),
                            );
                            let live = match self.bar_app_icons.get(i) {
                                Some(Some(config::AppIcon::Live(name))) => {
                                    crate::win::with_app(|a| a.live_pixels(name, ic)).flatten()
                                }
                                _ => None,
                            };
                            match (live, self.bar_app_icons.get(i)) {
                                (Some(px), _) => s.blend(&px, ix, iy, ic, ic),
                                (None, Some(Some(config::AppIcon::Image(path)))) => {
                                    crate::win::icons::draw_tray(s, bt.icon, Some(path), dim, ix, iy, ic)
                                }
                                _ if !bt.icon.is_invalid() => {
                                    crate::win::icons::draw_tray(s, bt.icon, None, dim, ix, iy, ic)
                                }
                                _ => s.text_in(self.pfont(b(16), glyphs), p.r, "\u{E9CE}", text_dim, DT_CENTER),
                            }
                            let playing = self.bar_app_playing.get(i).copied().unwrap_or(false)
                                || (show_off && p.tog == Some(Tog::Playing));
                            (bt.running, bt.active, playing)
                        }
                        Look::SampleApp(g, running, active) => {
                            s.text_in(
                                mdi,
                                RECT { top: iy, bottom: iy + ic, ..p.r },
                                &crate::mdi::glyph(g).unwrap_or_default(),
                                text,
                                DT_CENTER,
                            );
                            (running, active, active)
                        }
                        _ => (false, false, false),
                    };
                    if running {
                        let w = if active { focus_w } else { run_w };
                        s.rect(
                            cx - w / 2,
                            bar.bottom - line_gap - line_h,
                            w,
                            line_h,
                            if active { focus_c } else { run_c },
                        );
                    }
                    if playing && e.playing_indicator {
                        let g = b(12);
                        let sp = RECT {
                            left: ix + ic - g + b(4),
                            top: iy - b(3),
                            right: ix + ic + b(4),
                            bottom: iy - b(3) + g,
                        };
                        s.round_rect(sp, g / 2, Some(fill), None);
                        s.text_in(self.pfont(b(12), glyphs), sp, "\u{E767}", text, DT_CENTER);
                    }
                }
                Look::Live(_) | Look::SampleLive => {
                    let size = b(crate::win::app::ICON);
                    if let Look::Live(i) = p.look {
                        if let Some(li) = e.live_icons.get(i) {
                            self.blend_live(s, li, cx - size / 2, cy - size / 2, size);
                            continue;
                        }
                    }
                    let icon = crate::live_icon::LiveIcon {
                        name: "pc-sample".into(),
                        kind: crate::live_icon::Kind::Rings,
                        letter: "PC".into(),
                        color: th.accent,
                        elapsed: None,
                        ahead: None,
                        track: None,
                        letter_color: None,
                        look: None,
                        inner: Some("i".into()),
                        inner_elapsed: None,
                        outer: Some("o".into()),
                        outer_elapsed: None,
                        bar: true,
                    };
                    let px = crate::win::live_icon::pixels(&icon, &sample, size as usize, &style);
                    if p.on {
                        s.blend(&px, cx - size / 2, cy - size / 2, size, size);
                    } else {
                        s.round_rect(rect(cx - size / 2, cy - size / 2, size, size), size / 2, None, Some(faint));
                    }
                }
                Look::Sep(divider) => {
                    if divider {
                        let h = (bar.bottom - bar.top) * 3 / 4;
                        let lw = b(1);
                        s.fill(rect(cx - lw / 2, cy - h / 2, lw, h), blend(fill, th.fg_dim, 0.7));
                    }
                }
                Look::Tray(i) => {
                    let ic = b(sl.get(config::TRAY_ICON_SIZE) as i32);
                    if let Some((h, custom, own)) = self.bar_tray.get(i) {
                        let dim = crate::tray_layout::effective_dim(*own, sl.get(config::TRAY_DIM));
                        crate::win::icons::draw_tray(s, *h, custom.as_deref(), dim, cx - ic / 2, cy - ic / 2, ic);
                    }
                }
                Look::Slider => {
                    // As `Kind::VolBar`: a thin track, filled to the volume,
                    // and a square knob.
                    let inset_x = b(6);
                    let (tx, tw) = (p.r.left + inset_x, (p.r.right - p.r.left - inset_x * 2).max(1));
                    let line = b(2).max(1);
                    let ty = cy - line / 2;
                    s.rect(tx, ty, tw, line, if p.on { sys_dim } else { faint });
                    if p.on {
                        let kx = tx + (tw as f64 * self.geo.volume.clamp(0.0, 1.0)).round() as i32;
                        s.rect(tx, ty, kx - tx, line, sys);
                        let k = b(8);
                        s.rect(kx - k / 2, cy - k / 2, k, k, sys);
                    }
                }
                Look::Clock => {
                    // As `Kind::Clock`: the time's digits centred, AM/PM at
                    // half size after them on the same baseline, the date
                    // under them.
                    let (t, dl) = self.clock_segs();
                    let (tf, sf, df) = self.clock_fonts_at(&b);
                    let th_ = s.text_size(tf, "0").1;
                    let dh = s.text_size(df, "0").1;
                    let gap = self.bp(1) * n / d;
                    let top = cy - (th_ + gap + dh) / 2;
                    if let Some(g) = t.first() {
                        let w = s.text_size(tf, &g.text).0;
                        let x = cx - w / 2;
                        let end = x + s.text(tf, x, top, &g.text, text);
                        if let Some(am) = t.get(1) {
                            let y = top + s.ascent(tf) - s.ascent(sf);
                            s.text(sf, end + b(2), y, &am.text, text_dim);
                        }
                    }
                    let pct = sl.get(config::DATE_BRIGHTNESS) as f64 / 100.0;
                    let (fg, dim) = (blend(fill, text, pct), blend(fill, text_dim, pct));
                    let w: i32 = dl.iter().map(|g| s.text_size(df, &g.text).0).sum();
                    let mut x = cx - w / 2;
                    for g in &dl {
                        x += s.text(df, x, top + th_ + gap, &g.text, if g.dim { dim } else { fg });
                    }
                }
            }
        }
        // The corner strip that peeks at the desktop, while what's off shows.
        if show_off {
            s.fill(
                rect(bar.right - b(5), bar.top + (bar.bottom - bar.top) / 4, 1, (bar.bottom - bar.top) / 2),
                if e.desktop_peek { blend(fill, th.fg, 0.35) } else { faint },
            );
        }
        // What's chosen, what's under the pointer, and the part a hovered
        // switch is about: drawn around the bar, since it's thin.
        let around = |br: RECT| RECT {
            left: br.left - self.p(2),
            right: br.right + self.p(2),
            top: bar.top - self.p(PIC_MARGIN - 3),
            bottom: bar.bottom + self.p(PIC_MARGIN - 3),
        };
        let hover_block = match self.hover {
            Some(Hit::Part(Some(b))) => Some(b),
            _ => None,
        };
        for blk in Block::ALL {
            let Some(br) = block_rect(&parts, blk) else { continue };
            if self.home_sel == Some(blk) && self.page == Page::Home {
                s.round_rect(around(br), self.p(5), None, Some(th.accent));
                s.round_rect(inset(around(br), 1, 1), self.p(4), None, Some(th.accent));
            } else if hover_block == Some(blk) && dragging.is_none() {
                s.round_rect(around(br), self.p(5), None, Some(blend(th.bg, th.fg, 0.5)));
            }
        }
        if self.home_sel.is_none() && self.page == Page::Home {
            s.round_rect(inset(bar, -self.p(4), -self.p(PIC_MARGIN - 3)), self.p(6), None, Some(th.accent));
        }
        if let Some(Hit::Tog(t)) = self.hover {
            for p in parts.iter().filter(|p| p.tog == Some(t)) {
                s.round_rect(
                    RECT { left: p.r.left, right: p.r.right, top: bar.top - self.p(2), bottom: bar.bottom + self.p(2) },
                    self.p(3),
                    None,
                    Some(th.accent),
                );
            }
        }
        if let Some((blk, dx)) = dragging {
            if let Some(br) = block_rect(&parts, blk) {
                s.round_rect(offset(around(br), dx, 0), self.p(5), Some(blend(fill, th.accent, 0.25)), Some(th.accent));
                let cursor = (br.left + br.right) / 2 + dx;
                if let Some((_, _, sx)) =
                    self.preview_slots(r, blk).into_iter().min_by_key(|(_, _, sx)| (sx - cursor).abs())
                {
                    s.round_rect(
                        rect(sx - self.p(2), bar.top - self.p(4), self.p(4), bar.bottom - bar.top + self.p(8)),
                        self.p(2),
                        Some(th.accent),
                        None,
                    );
                }
            }
        }
    }

    /// Under the picture: a bracket under each part, with its name.
    pub(super) fn draw_brackets(&self, s: &Surface, r: RECT) {
        let th = self.theme;
        let pr = RECT { top: r.top - self.preview_h(r.right - r.left), bottom: r.top, ..r };
        let parts = self.preview_parts(pr);
        let mut spans: Vec<(Block, RECT)> =
            Block::ALL.into_iter().filter_map(|b| block_rect(&parts, b).map(|br| (b, br))).collect();
        spans.sort_by_key(|(_, br)| br.left);
        let y0 = r.top + self.p(6);
        let tick = self.p(5);
        let mut ends = [r.left - self.p(8); 3];
        let mut names = Vec::new();
        for (b, br) in spans {
            let chosen = self.home_sel == Some(b);
            let hot = self.hover == Some(Hit::Part(Some(b)));
            let off = parts.iter().filter(|p| p.block == b).all(|p| !p.on);
            let c = if chosen {
                th.accent
            } else if hot {
                th.fg
            } else if off {
                blend(th.elev, th.fg_dim, 0.55)
            } else {
                th.fg_dim
            };
            let (l, rr) = (br.left + self.p(2), br.right - self.p(2));
            s.fill(rect(l, y0, rr - l, 1), c);
            s.fill(rect(l, y0 - tick, 1, tick), c);
            s.fill(rect(rr - 1, y0 - tick, 1, tick), c);
            let name = b.name();
            let font = if chosen { self.fonts.bold } else { self.fonts.small };
            let tw = self.meter.as_ref().map(|m| m.text_size(font, name).0).unwrap_or(self.p(60));
            let cx = (l + rr) / 2;
            let lx = (cx - tw / 2).min(r.right - tw).max(r.left);
            // The first row with room; if none has, the one where it moves
            // aside the least.
            let free = |i: &usize| lx.max(ends[*i] + self.p(8));
            let level = (0..3).find(|i| free(i) == lx).or_else(|| (0..3).min_by_key(free)).unwrap_or(2);
            let lx = free(&level).min(r.right - tw);
            ends[level] = lx + tw;
            let ly = y0 + self.p(4) + level as i32 * self.p(13);
            if level > 0 {
                s.fill(rect(cx, y0, 1, ly - y0 + self.p(2)), c);
            }
            names.push((font, rect(lx, ly, tw + self.p(8), self.p(18)), tw, name, c));
        }
        // After all the lines, which pass behind the words.
        for (_, at, tw, ..) in &names {
            s.fill(rect(at.left - self.p(1), at.top + self.p(3), tw + self.p(2), self.p(12)), th.elev);
        }
        for (font, at, _, name, c) in names {
            s.text_in(font, at, name, c, DT_LEFT);
        }
    }
}
