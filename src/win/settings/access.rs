//! The settings window from the keyboard and for screen readers: its parts
//! (`crate::parts`), made from what the page's layout made to draw, what
//! the keys do with them, and the focus mark. A part does what a click on it
//! does (`activate`). The text boxes are Windows' own and bring their own
//! answers for screen readers; here they only get their names.

use super::*;
use crate::parts::{self, id, Id, Part as Access, Role, Way};
use crate::win::keys::mark;
use crate::win::uia;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What a part does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Do {
    Read,
    Hit(Hit),
    Edit(Field),
    Slide(Sl),
}

/// Where the keys are, when that isn't a text box.
#[derive(Clone, Copy, Default)]
pub(super) struct Focus {
    id: Id,
    rect: crate::edge::Rect,
    /// Shown once a key is used, and hidden by the mouse.
    pub mark: bool,
}

/// Choices side by side, one of them chosen.
pub(super) struct Segments {
    pub labels: Vec<&'static str>,
    pub chosen: Option<usize>,
    pub hit: Box<dyn Fn(usize) -> Hit>,
}

/// Groups that Tab passes as one. The rest are numbered from `ROWS` on.
const RAIL: u32 = 1;
const PICTURE: u32 = 2;
const GRID: u32 = 3;
const ROWS: u32 = 100;

/// A button's mode, as its row says it.
fn mode_name(mode: &str) -> &str {
    match mode {
        "toggle" => t!("toggle"),
        "script" => t!("script"),
        "scene" => t!("scene"),
        m => m,
    }
}

impl Win {
    /// The choices of a control that has them side by side.
    pub(super) fn segments(&self, d: &Draw) -> Option<Segments> {
        use crate::icon_maker::Shape;
        let form = &self.form;
        let some = |labels: &[&'static str], chosen: Option<usize>, hit: fn(usize) -> Hit| {
            Some(Segments { labels: labels.to_vec(), chosen, hit: Box::new(hit) })
        };
        match d {
            Draw::Modes => {
                let mode = form.button().map_or("toggle", |b| b.mode.as_str());
                some(
                    &[t!("Toggle"), t!("Script"), t!("Scene")],
                    ["toggle", "script", "scene"].iter().position(|m| *m == mode),
                    Hit::Mode,
                )
            }
            Draw::Click => some(
                &[t!("Run it"), t!("Restore sliders")],
                Some(form.button().is_none_or(|b| b.click.trim() != "run") as usize),
                Hit::Click,
            ),
            Draw::Open => some(
                &[t!("On hover"), t!("On right-click")],
                Some(form.button().is_some_and(|b| b.sliders_open.trim().starts_with("right")) as usize),
                Hit::Open,
            ),
            Draw::OutDev(i) => {
                let (i, (name, guess)) = (*i, form.outs.get(*i)?);
                let now = crate::outputs::icon_for(name, *guess, &form.e.output_devices);
                let chosen = crate::outputs::KINDS.iter().position(|k| *k == now);
                Some(Segments {
                    labels: vec![t!("Speaker"), t!("Headphones"), t!("Wireless"), t!("Hidden")],
                    chosen,
                    hit: Box::new(move |k| Hit::OutDev(i, k)),
                })
            }
            Draw::Stay => some(
                &[t!("Stays on screen"), t!("Hides until needed")],
                Some(!form.e.stay_on_screen as usize),
                Hit::Stay,
            ),
            Draw::BarEdge => {
                some(&Edge::ALL.map(|e| e.name()), Edge::ALL.iter().position(|e| *e == form.e.bar_edge), Hit::BarEdge)
            }
            Draw::StartPos => {
                use config::StartButton::{Centre, Hidden, Left};
                some(
                    &[t!("Centred"), t!("Far left"), t!("Hidden")],
                    [Centre, Left, Hidden].iter().position(|s| *s == form.e.start_button),
                    Hit::StartPos,
                )
            }
            Draw::AppWheel => {
                use config::AppWheel::{Shift, Volume, Windows};
                some(
                    &[t!("Volume"), t!("Switch windows"), t!("Shift switches")],
                    [Volume, Windows, Shift].iter().position(|w| *w == form.e.app_wheel),
                    Hit::AppWheel,
                )
            }
            Draw::MiddleClick => some(
                &[t!("New window"), t!("Close window")],
                Some((form.e.app_middle_click == config::MiddleClick::Close) as usize),
                Hit::MiddleClick,
            ),
            Draw::AirPodsCase => some(
                &[t!("In the pop-up"), t!("Its own icon"), t!("If it's lowest")],
                crate::airpods::ShowCase::ALL.iter().position(|c| *c == form.e.airpods_case),
                Hit::AirPodsCase,
            ),
            Draw::TrayArrow => some(&[t!("Left"), t!("Right")], Some(!form.e.tray_arrow_left as usize), Hit::TrayArrow),
            Draw::MakerShape => {
                let shape = form.maker.as_ref()?.spec.shape;
                some(
                    &[t!("Circle"), t!("Rounded square"), t!("None")],
                    [Shape::Circle, Shape::Square, Shape::None].iter().position(|s| *s == shape),
                    Hit::MakerShape,
                )
            }
            Draw::MakerScope => some(
                &[t!("Only this one"), t!("Every copy")],
                Some(!form.maker.as_ref()?.for_one as usize),
                Hit::MakerScope,
            ),
            _ => None,
        }
    }

    pub(super) fn draw_segments(&self, s: &Surface, r: RECT, seg: &Segments) {
        let (th, f) = (self.theme, &self.fonts);
        s.round_rect(r, self.p(RADIUS), Some(th.bg), Some(th.border));
        let w = (r.right - r.left - self.p(4)) / seg.labels.len() as i32;
        for (i, label) in seg.labels.iter().enumerate() {
            let at = rect(r.left + self.p(2) + i as i32 * w, r.top + self.p(2), w, r.bottom - r.top - self.p(4));
            if seg.chosen == Some(i) {
                s.round_rect(at, self.p(RADIUS - 1), Some(th.accent), None);
                s.text_in(f.body, at, label, th.on_accent, DT_CENTER);
            } else {
                let hot = self.hover == Some((seg.hit)(i));
                s.text_in(f.body, at, label, if hot { th.fg } else { th.fg_dim }, DT_CENTER);
            }
        }
    }

    /// Everything in the window, in the order Tab goes: the search box, the
    /// pages, the page itself, the buttons at the bottom.
    fn parts(&self) -> Vec<(Do, Access)> {
        let mut v = Vec::new();
        if self.search_shown() {
            v.push(self.field(Field::Search, self.search_rect(), t!("Find a setting")));
        }
        for (pg, r) in self.rail_items() {
            let on = pg == self.page && !self.searching();
            v.push(press(Hit::Rail(pg), r, Role::Tab, info(pg).0).chosen(on).group(RAIL));
        }
        // The words on the left of a row name what's on it.
        let mut label: Option<(RECT, String)> = None;
        for (n, it) in self.items.iter().enumerate() {
            let r = self.to_client(it.r);
            if let Draw::Text(t, Tone::Normal) = &it.d {
                label = Some((r, t.clone()));
            }
            let mid = r.top + self.p(CTRL_H) / 2;
            let near = label
                .as_ref()
                .filter(|(l, _)| (l.top..l.bottom).contains(&mid) && l.left < r.left)
                .map_or("", |(_, t)| t);
            self.item_parts(n, r, &it.d, near, &mut v);
        }
        for (a, r, text, _) in self.footer_buttons().into_iter().rev() {
            v.push(press(Hit::Act(a), r, Role::Button, text));
        }
        let mut v: Vec<(Do, Access)> = v.into_iter().map(|p| (p.what, p.part)).collect();
        crate::win::flyout::parts::apart(v.iter_mut().map(|(_, p)| p));
        v
    }

    fn field(&self, f: Field, r: RECT, label: &str) -> P {
        // What's in the token's box is no one's to read.
        let role = if f == Field::Token { Role::Password } else { Role::Edit };
        let name = if label.is_empty() { f.cue() } else { label };
        P { what: Do::Edit(f), part: Access::new(id("field", format!("{f:?}")), r, role, name) }
    }

    /// The parts of one thing the page draws. `near` is its label.
    fn item_parts(&self, n: usize, r: RECT, d: &Draw, near: &str, v: &mut Vec<P>) {
        use crate::win::flyout::parts::joined;
        let form = &self.form;
        let named = |text: &str| joined(near, text);
        let read = |t: &str| P { what: Do::Read, part: Access::new(id("text", t), r, Role::Text, t) };
        let row = |hit: Hit, name: String| press(hit, r, Role::Row, name).group(ROWS + 1);
        if let Some(seg) = self.segments(d) {
            let w = (r.right - r.left) / seg.labels.len() as i32;
            for (i, l) in seg.labels.iter().enumerate() {
                let at = RECT { left: r.left + i as i32 * w, right: r.left + (i as i32 + 1) * w, ..r };
                v.push(
                    press((seg.hit)(i), at, Role::Radio, named(l))
                        .chosen(seg.chosen == Some(i))
                        .group(ROWS + 10 + n as u32),
                );
            }
            return;
        }
        match d {
            Draw::Section(t) | Draw::Title(t) | Draw::Banner(t) => v.push(read(t)),
            // A label is said with what it names.
            Draw::Text(t, Tone::Normal) => {
                let alone = !self.items[n + 1..]
                    .iter()
                    .take_while(|it| it.r.top < self.items[n].r.bottom)
                    .any(|it| !matches!(it.d, Draw::Text(..) | Draw::Card));
                if alone {
                    v.push(read(t));
                }
            }
            Draw::Text(t, _) => v.push(read(t)),
            Draw::Field(f) => v.push(self.field(*f, r, near)),
            Draw::Toggle(t, text) => v.push(press(Hit::Tog(*t), r, Role::Button, *text).on(form.toggle(*t))),
            Draw::ToggleText(t, text) => v.push(press(Hit::Tog(*t), r, Role::Button, &text[..]).on(form.toggle(*t))),
            Draw::Button(a, t) | Draw::Accent(a, t) | Draw::Menu(a, t) => {
                v.push(press(Hit::Act(*a), r, Role::Button, named(t)))
            }
            Draw::Link(p, t) => v.push(press(Hit::GoTo(*p), r, Role::Button, *t)),
            Draw::PageHead(p) => v.push(press(Hit::GoTo(*p), r, Role::Button, tf!("{p}, open page", p = info(*p).0))),
            Draw::ColourSwatch(f) => v.push(press(
                Hit::PickColour(*f),
                r,
                Role::Button,
                named(&joined(t!("choose a colour"), &form.text(*f))),
            )),
            Draw::ColourClear(f) => v.push(press(Hit::ClearColour(*f), r, Role::Button, named(t!("clear")))),
            Draw::Language => {
                v.push(press(Hit::Language, r, Role::Button, named(super::language_name(&form.e.language))))
            }
            Draw::Theme => v.push(press(
                Hit::Theme,
                r,
                Role::Button,
                named(crate::lang::tr(crate::theme::by_id(&form.e.theme).name)),
            )),
            Draw::Place(i) => {
                let b = Block::ALL[*i];
                let p = form.e.places.iter().find(|(x, _)| *x == b).map(|(_, p)| *p).unwrap_or_default();
                let of = if near.is_empty() { b.name() } else { near };
                v.push(press(Hit::Place(*i), r, Role::Button, joined(of, &p.label())));
            }
            Draw::Slider(sl) => {
                let (range, now) = (sl.range(), sl.get(&form.e, form.live_sel));
                let mut part = Access::new(id("slider", format!("{:?}", sl)), r, Role::Slider, near);
                part.value = parts::Value::Range {
                    min: range.min as f64,
                    max: range.max as f64,
                    now: now as f64,
                    step: 1.0,
                    text: sl.text(now),
                };
                v.push(P { what: Do::Slide(*sl), part });
            }
            Draw::Paired(i) => {
                let Some(name) = form.paired.get(*i) else { return };
                let on = form.e.paired_devices.iter().any(|p| p.eq_ignore_ascii_case(name));
                v.push(press(Hit::Paired(*i), r, Role::Button, &name[..]).on(on));
            }
            Draw::Layer(i, name) => {
                v.push(press(Hit::Layer(*i), r, Role::Radio, *name).chosen(form.live_layer == *i).group(ROWS + 30))
            }
            Draw::Launch => {
                let all = config::LaunchStyle::ALL;
                let w = (r.right - r.left) / all.len() as i32;
                for (i, st) in all.iter().enumerate() {
                    let at = RECT { left: r.left + i as i32 * w, right: r.left + (i as i32 + 1) * w - self.p(8), ..r };
                    v.push(
                        press(Hit::Launch(i), at, Role::Radio, named(st.label()))
                            .chosen(form.e.launch_style == *st)
                            .group(ROWS + 10 + n as u32),
                    );
                }
            }
            Draw::BarPreview => {
                let pieces = self.preview_parts(r);
                v.push(
                    press(Hit::Part(None), r, Role::Radio, t!("The whole bar"))
                        .chosen(self.home_sel.is_none())
                        .group(PICTURE),
                );
                let mut blocks: Vec<(RECT, Block)> =
                    Block::ALL.into_iter().filter_map(|b| Some((block_rect(&pieces, b)?, b))).collect();
                blocks.sort_by_key(|(r, _)| r.left);
                for (at, b) in blocks {
                    v.push(
                        press(Hit::Part(Some(b)), at, Role::Radio, b.name())
                            .chosen(self.home_sel == Some(b))
                            .group(PICTURE),
                    );
                }
            }
            Draw::LiveRow(i) => {
                let Some(li) = form.e.live_icons.get(*i) else { return };
                let split = r.right - self.p(LIVE_SWITCH_W);
                let now: Vec<String> = [&li.inner, &li.outer].into_iter().flatten().map(|n| reading(n)).collect();
                let name = live_title(li);
                v.push(
                    press(Hit::LiveRow(*i), RECT { right: split, ..r }, Role::Button, joined(&name, &now.join(", ")))
                        .expanded(form.live_sel == Some(*i)),
                );
                v.push(
                    press(
                        Hit::LiveRowBar(*i),
                        RECT { left: split, ..r },
                        Role::Button,
                        joined(&name, t!("on the bar")),
                    )
                    .on(li.bar),
                );
            }
            Draw::LiveChoose(k) => v.push(press(Hit::LiveChoose(*k), r, Role::Button, named(t!("choose")))),
            Draw::LiveReading(k) => {
                let source = form.live().and_then(|li| {
                    [&li.inner, &li.inner_elapsed, &li.outer, &li.outer_elapsed][(*k).min(3) as usize].clone()
                });
                if let Some(s) = source {
                    v.push(read(&reading(&s)));
                }
            }
            Draw::SysRow(i) => {
                let order = crate::placement::sys_order(&form.e.system_order);
                let Some(item) = order.get(*i) else { return };
                let (up, down) = self.sys_row_parts(r);
                for (at, hit, way, can) in [
                    (up, Hit::SysUp(*i), t!("move up"), *i > 0),
                    (down, Hit::SysDown(*i), t!("move down"), *i + 1 < order.len()),
                ] {
                    if can {
                        // Named by the piece, so the keys stay with it as it moves.
                        let mut p = press(hit, at, Role::Button, joined(item.name(), way));
                        p.part.id = id(way, item.name());
                        v.push(p);
                    }
                }
            }
            Draw::Row(i) => {
                let Some(b) = form.e.buttons.get(*i) else { return };
                let label = if b.label.trim().is_empty() { t!("no label") } else { &b.label };
                v.push(
                    row(Hit::Row(*i), joined(&joined(label, &b.entity), mode_name(&b.mode)))
                        .chosen(form.sel == Some(*i)),
                );
            }
            Draw::Cell(i) => {
                let Some(name) = form.results.get(*i) else { return };
                v.push(
                    press(Hit::Icon(*i), r, Role::Row, *name)
                        .chosen(form.button().is_some_and(|b| b.icon == *name))
                        .group(GRID),
                );
            }
            Draw::Picture(i) | Draw::PictureTile(i) => {
                let Some(p) = self.pictures.get(*i) else { return };
                v.push(press(Hit::Picture(*i), r, Role::Row, crate::icon_folder::stem(p)).group(GRID + 1));
            }
            Draw::MakerColour(i) => {
                let (Some(m), Some(c)) = (&form.maker, crate::icon_maker::palette().get(*i).copied()) else { return };
                let on = m.spec.bg == c && m.spec.shape != crate::icon_maker::Shape::None;
                v.push(
                    press(Hit::MakerColour(*i), r, Role::Radio, format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2))
                        .chosen(on)
                        .group(GRID + 2),
                );
            }
            Draw::MakerEmoji(i) => {
                let e = crate::icon_maker::EMOJI[*i];
                v.push(
                    press(Hit::MakerEmoji(*i), r, Role::Radio, e)
                        .chosen(form.maker.as_ref().is_some_and(|m| m.spec.text == e))
                        .group(GRID + 3),
                );
            }
            Draw::PickRow(i) => {
                let Some(c) = form.pick.rows.get(*i) else { return };
                v.push(row(Hit::PickRow(*i), joined(&joined(&c.name, &c.entity), c.kind_name())));
            }
            Draw::ItemRow(i) => {
                let Some(m) = form.e.commands.get(*i) else { return };
                let name = if m.name.trim().is_empty() { t!("no name") } else { &m.name };
                v.push(row(Hit::ItemRow(*i), joined(name, m.does())).chosen(form.pick.item == Some(*i)));
            }
            Draw::BatteryDefault => {
                let words = joined(t!("Default"), &joined(t!("Show below"), &self.below_words(None)));
                v.push(press(Hit::BatteryBelow(None), self.battery_parts(r).1, Role::Button, words));
            }
            Draw::BatteryRow(i) => {
                let Some((device, level)) = self.bat_rows.get(*i) else { return };
                let own = &form.e.battery_own;
                let (_, below, rename, show) = self.battery_parts(r);
                let name = joined(&own.name_of(device), &level.map(|l| format!("{l}%")).unwrap_or_default());
                v.push(press(
                    Hit::BatteryBelow(Some(*i)),
                    below,
                    Role::Button,
                    joined(&name, &joined(t!("Show below"), &self.below_words(Some(device)))),
                ));
                v.push(press(
                    Hit::BatteryRename(*i),
                    rename,
                    Role::Button,
                    joined(&name, if form.pick.is_renaming(device) { t!("done") } else { t!("rename") }),
                ));
                v.push(
                    press(Hit::BatteryShow(*i), show, Role::Button, joined(&name, t!("shown")))
                        .on(self.battery_shown(device)),
                );
            }
            Draw::Chip(l, i, text) => {
                let split = r.right - self.p(pickers::CHIP_X);
                let body = RECT { right: split, ..r };
                if *l == AppList::Together {
                    v.push(press(Hit::Chip(*l, *i), body, Role::Button, &text[..]));
                } else {
                    v.push(P { what: Do::Read, part: Access::new(id("text", text), body, Role::Text, &text[..]) });
                }
                v.push(press(
                    Hit::ChipRemove(*l, *i),
                    RECT { left: split, ..r },
                    Role::Button,
                    joined(text, t!("remove")),
                ));
            }
            Draw::Pin(i) => {
                let Some(line) = form.e.pins.get(*i) else { return };
                let split = r.right - self.p(44);
                let name = pin_name(line);
                v.push(P {
                    what: Do::Read,
                    part: Access::new(id("text", line), RECT { right: split, ..r }, Role::Text, &name[..]),
                });
                v.push(press(Hit::PinRemove(*i), RECT { left: split, ..r }, Role::Button, joined(&name, t!("unpin"))));
            }
            Draw::SetRow(i) => {
                let Some(name) = form.pin_sets.get(*i) else { return };
                let on = *name == form.pin_set;
                let split = r.right - self.p(44);
                v.push(
                    press(Hit::SetUse(*i), RECT { right: split, ..r }, Role::Radio, &name[..])
                        .chosen(on)
                        .group(ROWS + 10 + n as u32),
                );
                if !on {
                    v.push(press(
                        Hit::SetRemove(*i),
                        RECT { left: split, ..r },
                        Role::Button,
                        joined(name, t!("remove")),
                    ));
                }
            }
            Draw::TrayRow(i) => {
                let Some(t) = self.trows.get(*i) else { return };
                let (place, group, up, down, forget, look) = self.tray_parts(r);
                let button = |hit, at, what: &str| press(hit, at, Role::Button, joined(&t.name, what));
                v.push(button(Hit::TrayLook(*i), look, t!("icon and brightness")));
                let w = (place.right - place.left) / 3;
                for (k, (at, label)) in [
                    (tray::Place::Bar, t!("taskbar")),
                    (tray::Place::Overflow, t!("overflow")),
                    (tray::Place::Hidden, t!("hidden")),
                ]
                .into_iter()
                .enumerate()
                {
                    let seg = RECT { left: place.left + k as i32 * w, right: place.left + (k as i32 + 1) * w, ..place };
                    v.push(
                        press(Hit::TrayPlace(*i, k), seg, Role::Radio, joined(&t.name, label))
                            .chosen(t.place == at)
                            .group(ROWS + 10 + n as u32),
                    );
                }
                v.push(button(
                    Hit::TrayGroup(*i),
                    group,
                    &tf!("group, {name}", name = t.group.as_deref().unwrap_or(t!("none"))),
                ));
                v.push(button(Hit::TrayUp(*i), up, t!("move up")));
                v.push(button(Hit::TrayDown(*i), down, t!("move down")));
                if !t.running {
                    v.push(button(Hit::TrayForget(*i), forget, t!("forget")));
                }
            }
            Draw::GroupRow(g) => {
                let Some((name, arrow)) = self.tgroups.get(*g) else { return };
                let at = RECT { left: r.left + self.p(LABEL_W), right: r.left + self.p(LABEL_W) + self.p(220), ..r };
                v.push(
                    press(Hit::GroupArrow(*g), at, Role::Button, joined(name, t!("behind its own arrow"))).on(*arrow),
                );
            }
            _ => {}
        }
    }

    /// What the keys go to: all but the texts, which a screen reader reads
    /// by itself.
    fn stops(&self) -> Vec<(Do, Access)> {
        self.parts().into_iter().filter(|(d, _)| *d != Do::Read).collect()
    }

    fn at(&self, v: &[(Do, Access)]) -> Option<usize> {
        let edit = unsafe { GetFocus() };
        if let Some((f, _)) = self.edits.iter().find(|(_, h)| *h == edit) {
            return v.iter().position(|(d, _)| *d == Do::Edit(*f));
        }
        if self.focus.id == 0 {
            return None;
        }
        v.iter().position(|(_, p)| p.id == self.focus.id).or_else(|| parts::nearest(&just(v), self.focus.rect))
    }

    /// Scroll until the page's part at `r` is in view, with a little room.
    fn reveal(&mut self, r: crate::edge::Rect) {
        let v = self.view();
        let room = self.p(24);
        let by = if r.top < v.top + room {
            r.top - v.top - room
        } else {
            (r.bottom + room - v.bottom).max(0).min(r.top - v.top - room)
        };
        self.set_scroll(self.scroll + by);
    }

    /// The mark round the part with the keys, drawn last.
    pub(super) fn draw_focus(&self, s: &Surface) {
        if !self.focus.mark {
            return;
        }
        let v = self.stops();
        let Some(i) = self.at(&v) else { return };
        let (what, p) = &v[i];
        let line = self.p(2).max(2);
        let r = p.rect;
        let out = crate::edge::Rect::new(r.left - line, r.top - line, r.right + line, r.bottom + line);
        let page = self.on_page(*what);
        if page {
            s.clip(Some(self.view()));
        }
        mark(s, out, line, self.theme.fg);
        if page {
            s.clip(None);
        }
    }

    /// Whether a part scrolls with the page.
    fn on_page(&self, what: Do) -> bool {
        match what {
            Do::Hit(Hit::Rail(_)) | Do::Edit(Field::Search) => false,
            Do::Hit(Hit::Act(a)) => !self.footer_buttons().iter().any(|b| b.0 == a),
            _ => true,
        }
    }
}

/// A part being made.
struct P {
    what: Do,
    part: Access,
}

impl P {
    fn on(self, on: bool) -> P {
        P { part: self.part.on(on), ..self }
    }
    fn chosen(self, on: bool) -> P {
        P { part: self.part.chosen(on), ..self }
    }
    fn expanded(self, on: bool) -> P {
        P { part: self.part.expanded(Some(on)), ..self }
    }
    fn group(self, n: u32) -> P {
        P { part: self.part.group(n), ..self }
    }
}

fn press(hit: Hit, at: RECT, role: Role, name: impl Into<String>) -> P {
    P { what: Do::Hit(hit), part: Access::new(id("hit", format!("{hit:?}")), at, role, name) }
}

fn just(v: &[(Do, Access)]) -> Vec<Access> {
    v.iter().map(|(_, p)| p.clone()).collect()
}

// ------------------------------------------------------------------- keys

/// The mouse was used: the mark goes, and the keys go on from there.
pub(super) fn pressed_at(x: i32, y: i32) {
    with_win(|w| {
        w.focus.mark = false;
        let hit = w.hit(x, y);
        let v = w.parts();
        let there = v.iter().find(|(d, _)| match (d, hit) {
            (Do::Hit(a), Some(b)) => *a == b,
            (Do::Slide(a), Some(Hit::Slider(b))) => *a == b,
            _ => false,
        });
        if let Some((_, p)) = there {
            w.focus = Focus { id: p.id, rect: p.rect, mark: false };
        }
        w.invalidate();
    });
}

/// Give the keys to part `id`, bringing it into view.
pub(super) fn go(to: Id) {
    let edit = with_win(|w| {
        let find = |w: &Win| w.parts().into_iter().find(|(_, p)| p.id == to);
        let (what, p) = find(w)?;
        if w.on_page(what) {
            w.reveal(p.rect);
        }
        let rect = find(w)?.1.rect;
        w.focus = Focus { id: to, rect, mark: true };
        w.invalidate();
        Some(if let Do::Edit(f) = what { w.edit(f) } else { w.hwnd })
    });
    // Not while the window is borrowed: this sends it messages.
    if let Some(Some(h)) = edit {
        unsafe {
            let _ = SetFocus(Some(h));
            if with_win(|w| h != w.hwnd) == Some(true) {
                SendMessageW(h, EDIT_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
        }
    }
}

/// What a click on it, or a drag of it, would do.
fn work_it(what: Do) {
    match what {
        Do::Hit(hit) => {
            // On the picture, a drag's end picks the part.
            if let Hit::Part(Some(b)) = hit {
                drop_part(b, 0, 0);
            } else {
                activate(hit);
            }
        }
        Do::Edit(_) | Do::Slide(_) | Do::Read => {}
    }
}

fn slide_to(sl: Sl, v: f64) {
    let moved = with_win(|w| {
        let r = sl.range();
        let v = r.clamp(v.round() as i32);
        let sel = w.form.live_sel;
        if v == sl.get(&w.form.e, sel) {
            return None;
        }
        sl.set(&mut w.form.e, sel, v);
        w.relayout();
        Some(w.form.e.sliders)
    })
    .flatten();
    match moved {
        // An icon's own look.
        Some(_) if sl.1 => live(),
        Some(v) => preview_sliders(v),
        None => {}
    }
}

/// A key in the window or one of its text boxes, before Windows' own
/// handling of a dialog's. True if it was used.
pub(super) fn key(vk: VIRTUAL_KEY, typing: bool) -> bool {
    let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let (shift, ctrl) = (held(VK_SHIFT), held(VK_CONTROL));
    let Some((v, at, page)) = with_win(|w| {
        let v = w.stops();
        let at = w.at(&v);
        let view = w.view();
        (v, at, view.bottom - view.top)
    }) else {
        return false;
    };
    let list = just(&v);
    if vk == VK_TAB && !ctrl {
        if let Some(to) = parts::tab(&list, at, shift) {
            go(list[to].id);
        }
        return true;
    }
    if typing {
        return false;
    }
    let scroll = |by: i32| {
        with_win(|w| w.set_scroll(w.scroll + by));
        true
    };
    let way = match vk {
        VK_LEFT => Some(Way::Left),
        VK_RIGHT => Some(Way::Right),
        VK_UP => Some(Way::Up),
        VK_DOWN => Some(Way::Down),
        _ => None,
    };
    let forward = matches!(way, Some(Way::Right | Way::Down));
    let Some(at) = at else {
        // Nothing has the keys yet: they scroll the page.
        return match vk {
            VK_PRIOR => scroll(-page),
            VK_NEXT => scroll(page),
            _ if way.is_some() => list.first().map(|p| go(p.id)).is_some(),
            _ => false,
        };
    };
    let (what, part) = v[at].clone();
    if let (Do::Slide(sl), parts::Value::Range { min, max, now, .. }) = (what, &part.value) {
        let tenth = ((max - min) / 10.0).max(1.0);
        let to = match vk {
            VK_LEFT | VK_DOWN => Some(now - 1.0),
            VK_RIGHT | VK_UP => Some(now + 1.0),
            VK_PRIOR => Some(now + tenth),
            VK_NEXT => Some(now - tenth),
            VK_HOME => Some(*min),
            VK_END => Some(*max),
            _ => None,
        };
        if let Some(to) = to {
            show_mark();
            slide_to(sl, to);
            return true;
        }
    }
    // The order of the smart home buttons, which the mouse drags.
    if let (Do::Hit(Hit::Row(i)), true, Some(w)) = (what, ctrl, way) {
        let to = if w == Way::Up { i.checked_sub(1) } else { Some(i + 1) };
        let moved = with_win(|w| {
            let to = to.filter(|t| *t < w.form.e.buttons.len())?;
            w.form.e.buttons.swap(i, to);
            w.form.sel = Some(to);
            w.relayout();
            Some(to)
        })
        .flatten();
        if let Some(to) = moved {
            live();
            go(id("hit", format!("{:?}", Hit::Row(to))));
        }
        return true;
    }
    if ctrl {
        return false;
    }
    let near: Vec<usize> = (0..list.len()).filter(|&i| part.group != 0 && list[i].group == part.group).collect();
    let to = match vk {
        VK_RETURN | VK_SPACE => {
            show_mark();
            if !part.off {
                work_it(what);
                stay(part.id);
            }
            return true;
        }
        VK_PRIOR => return scroll(-page),
        VK_NEXT => return scroll(page),
        VK_HOME | VK_END if near.is_empty() => return scroll(if vk == VK_HOME { i32::MIN / 4 } else { i32::MAX / 4 }),
        VK_HOME => near.first().copied(),
        VK_END => near.last().copied(),
        _ => {
            let Some(w) = way else { return false };
            if near.is_empty() {
                parts::beside(&list, part.rect, w)
            } else {
                // Within the group, by where things are: a grid's rows are
                // of any length.
                let group: Vec<Access> = near.iter().map(|&i| list[i].clone()).collect();
                let one = matches!(part.role, Role::Radio | Role::Tab)
                    .then(|| parts::step(&group, near.iter().position(|&i| i == at)?, !forward, false))
                    .flatten();
                parts::beside(&group, part.rect, w).or(one).map(|i| near[i])
            }
        }
    };
    if let Some(to) = to {
        let id = list[to].id;
        go(id);
        // Choices and pages change as the keys come to them.
        if part.group != 0
            && matches!(part.role, Role::Radio | Role::Tab)
            && !matches!(v[to].0, Do::Hit(Hit::SetUse(_)))
        {
            work_it(v[to].0);
            stay(id);
        }
    }
    true
}

fn show_mark() {
    with_win(|w| {
        w.focus.mark = true;
        w.invalidate();
    });
}

/// After something was done, which may have laid the page out anew: the keys
/// stay with the part, or what is nearest to where it was.
fn stay(at: Id) {
    let now = with_win(|w| {
        let v = w.stops();
        // Something that was opened for typing has the keys already.
        let i = if unsafe { GetFocus() } == w.hwnd {
            v.iter().position(|(_, p)| p.id == at).or_else(|| w.at(&v))
        } else {
            None
        };
        i.map(|i| v[i].1.id)
    })
    .flatten();
    if let Some(id) = now {
        go(id);
    }
}

// --------------------------------------------------------- screen readers

/// What `uia` tells of the window. The text boxes in view tell of
/// themselves.
pub fn parts() -> Option<Vec<Access>> {
    WIN.with(|w| {
        let w = w.try_borrow().ok()?;
        let Some(w) = w.as_ref() else { return Some(Vec::new()) };
        let shown = |f: Field| unsafe { IsWindowVisible(w.edit(f)) }.as_bool();
        Some(w.parts().into_iter().filter(|(d, _)| !matches!(d, Do::Edit(f) if shown(*f))).map(|(_, p)| p).collect())
    })
}

pub fn focused() -> Option<(HWND, Access)> {
    WIN.with(|w| {
        let w = w.try_borrow().ok()?;
        let w = w.as_ref()?;
        if unsafe { GetFocus() } != w.hwnd {
            return None;
        }
        let mut v = w.stops();
        let i = w.at(&v)?;
        Some((w.hwnd, v.swap_remove(i).1))
    })
}

pub fn work(to: Id, act: uia::Act) {
    let Some(Some((what, part))) = with_win(|w| w.parts().into_iter().find(|(_, p)| p.id == to)) else { return };
    match (act, what) {
        (uia::Act::Focus, _) | (_, Do::Edit(_)) => go(to),
        (uia::Act::Set(v), Do::Slide(sl)) => slide_to(sl, v),
        (uia::Act::Open(want), _) if part.expanded == Some(want) => {}
        (uia::Act::Set(_), _) => {}
        _ => work_it(what),
    }
}

/// Whether a part at `r` isn't scrolled away.
pub fn in_view(r: crate::edge::Rect) -> bool {
    WIN.with(|w| {
        let Ok(w) = w.try_borrow() else { return true };
        let Some(w) = w.as_ref() else { return false };
        let v = w.view();
        let fixed = r.right <= v.left || w.footer_buttons().iter().any(|b| crate::edge::Rect::from(b.1) == r);
        fixed || r.bottom > v.top && r.top < v.bottom
    })
}

/// Give the text boxes the names they have on the page. Once a screen
/// reader has asked, not before.
pub fn name_edits() {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME};
    thread_local! {
        static NAMED: RefCell<Vec<(isize, String)>> = const { RefCell::new(Vec::new()) };
    }
    let Some(names) = with_win(|w| {
        let edit = |(d, p): (Do, Access)| if let Do::Edit(f) = d { Some((hval(w.edit(f)), p.name)) } else { None };
        w.parts().into_iter().filter_map(edit).collect::<Vec<_>>()
    }) else {
        return;
    };
    if NAMED.with(|n| *n.borrow() == names) {
        return;
    }
    unsafe {
        let Ok(s) = CoCreateInstance::<_, IAccPropServices>(&CAccPropServices, None, CLSCTX_INPROC_SERVER) else {
            return;
        };
        for (h, name) in &names {
            let t = wide(name);
            let _ = s.SetHwndPropStr(hwnd(*h), OBJID_CLIENT.0 as u32, 0, PROPID_ACC_NAME, PCWSTR(t.as_ptr()));
        }
    }
    NAMED.with(|n| *n.borrow_mut() = names);
}

#[cfg(test)]
impl Win {
    pub fn with_keys(&self) -> Option<Access> {
        let mut v = self.stops();
        let i = self.at(&v)?;
        Some(v.swap_remove(i).1)
    }
}

#[cfg(test)]
pub fn part_id(hit: Hit) -> Id {
    press(hit, RECT::default(), Role::Row, "").part.id
}

#[cfg(test)]
pub fn all() -> Vec<(bool, Access)> {
    with_win(|w| w.parts().into_iter().map(|(d, p)| (d != Do::Read, p)).collect()).unwrap_or_default()
}
