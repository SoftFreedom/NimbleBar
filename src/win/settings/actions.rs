//! What a click, or a key, on a part of the window does.

use super::*;

pub(super) fn activate(hit: Hit) {
    let closes = matches!(
        hit,
        Hit::Act(
            Act::Save
                | Act::Cancel
                | Act::Apply
                | Act::RestartNow
                | Act::QuickStart
                | Act::ResetLook
                | Act::MakerUse
                | Act::MakerOwn
                | Act::MakerBack
        )
    ) || matches!(hit, Hit::MakerColour(_) | Hit::MakerEmoji(_) | Hit::MakerShape(_) | Hit::MakerScope(_));
    activate_inner(hit);
    // Everything else shows on the bar straight away.
    if !closes
        && !matches!(
            hit,
            Hit::Rail(_)
                | Hit::GoTo(_)
                | Hit::Part(_)
                | Hit::Tog(Tog::ShowOff)
                | Hit::Act(
                    Act::OpenIni
                        | Act::Backup
                        | Act::Import
                        | Act::OpenLog
                        | Act::WinTaskbar
                        | Act::UpdateCheck
                        | Act::UpdateInstall
                        | Act::OpenValues
                        | Act::TrayMatch
                        | Act::Versions
                        | Act::SaveVersion
                        | Act::CancelVersion
                        | Act::LiveUseFor
                        | Act::SysArrange
                        | Act::NewPinSet
                        | Act::CreatePinSet
                        | Act::CancelPinSet
                        | Act::PickFor(_)
                        | Act::OpenIcons
                        | Act::PictureFile
                        | Act::MakeIcon
                        | Act::ChoosePicture
                )
                | Hit::PinRemove(_)
                | Hit::SetUse(_)
                | Hit::SetRemove(_)
        )
    {
        live();
    }
}

pub(super) fn activate_inner(hit: Hit) {
    match hit {
        Hit::Place(i) => place_menu(i),
        Hit::PickColour(f) => pick_color(f),
        Hit::ClearColour(f) => {
            if let Some(h) = with_win(|w| w.edit(f)) {
                // Through the text box, so it previews like typing.
                set_text(h, "");
            }
        }
        Hit::Launch(k) => {
            with_win(|w| {
                w.form.e.launch_style = config::LaunchStyle::ALL[k.min(config::LaunchStyle::ALL.len() - 1)];
                w.invalidate();
            });
        }
        Hit::MakerColour(i) => {
            if let Some(c) = crate::icon_maker::palette().get(i).copied() {
                with_win(|w| {
                    if let Some(m) = &mut w.form.maker {
                        m.spec.bg = c;
                        m.colour = format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2);
                        if m.spec.shape == crate::icon_maker::Shape::None {
                            m.spec.shape = crate::icon_maker::Shape::Circle;
                        }
                    }
                    w.invalidate();
                });
                sync_edits();
            }
        }
        Hit::MakerEmoji(i) => {
            with_win(|w| {
                if let Some(m) = &mut w.form.maker {
                    m.spec.text = crate::icon_maker::EMOJI[i].to_string();
                }
                w.invalidate();
            });
            sync_edits();
        }
        Hit::MakerShape(k) => {
            with_win(|w| {
                if let Some(m) = &mut w.form.maker {
                    m.spec.shape = [
                        crate::icon_maker::Shape::Circle,
                        crate::icon_maker::Shape::Square,
                        crate::icon_maker::Shape::None,
                    ][k.min(2)];
                }
                w.invalidate();
            });
        }
        Hit::MakerScope(k) => {
            with_win(|w| {
                if let Some(m) = &mut w.form.maker {
                    m.for_one = k == 0;
                }
                w.invalidate();
            });
        }
        Hit::Part(b) => {
            with_win(|w| {
                w.home_sel = b;
                w.relayout();
            });
        }
        Hit::LiveRow(i) => {
            with_win(|w| {
                // A second click closes it again.
                w.form.live_sel = if w.form.live_sel == Some(i) { None } else { Some(i) };
                w.relayout();
            });
            sync_edits();
        }
        Hit::LiveRowBar(i) => {
            with_win(|w| {
                if let Some(l) = w.form.e.live_icons.get_mut(i) {
                    l.bar = !l.bar;
                }
                w.invalidate();
            });
        }
        Hit::LiveChoose(k) => live_choose(k),
        Hit::Picture(_)
        | Hit::PickRow(_)
        | Hit::ItemRow(_)
        | Hit::BatteryRename(_)
        | Hit::BatteryShow(_)
        | Hit::BatteryBelow(_)
        | Hit::Chip(..)
        | Hit::ChipRemove(..) => pickers::click(hit),
        Hit::AirPodsCase(k) => {
            with_win(|w| {
                w.form.e.airpods_case = crate::airpods::ShowCase::ALL[k.min(2)];
                w.relayout();
            });
        }
        Hit::SysUp(i) | Hit::SysDown(i) => {
            with_win(|w| {
                let mut order = crate::placement::sys_order(&w.form.e.system_order);
                let j = if matches!(hit, Hit::SysUp(_)) {
                    i.checked_sub(1)
                } else {
                    Some(i + 1).filter(|j| *j < order.len())
                };
                if let Some(j) = j {
                    order.swap(i, j);
                    w.form.e.system_order = order;
                }
                w.invalidate();
            });
        }
        Hit::TrayArrow(k) => {
            with_win(|w| {
                w.form.e.tray_arrow_left = k == 0;
                w.invalidate();
            });
        }
        Hit::Rail(p) | Hit::GoTo(p) => {
            clear_search();
            with_win(|w| {
                w.page = p;
                w.scroll = 0;
                w.relayout();
            });
            LAST_PAGE.with(|l| l.set(p));
            if p == Page::Ha {
                hue_load();
            }
        }
        Hit::Tog(t) => {
            with_win(|w| {
                w.form.flip(t);
                // These change what the page or the rail shows.
                if matches!(
                    t,
                    Tog::SwitcherPaired
                        | Tog::SmartHome
                        | Tog::DeadZone
                        | Tog::BarVolume
                        | Tog::Group
                        | Tog::Previews
                        | Tog::AirPods
                        | Tog::AllMonitors
                        | Tog::Pc(_)
                        | Tog::ShowOff
                        | Tog::LiveOwnLook
                        | Tog::LiveOn
                        | Tog::BarMedia
                ) {
                    w.relayout();
                } else {
                    w.invalidate();
                }
            });
        }
        Hit::Theme => pick_theme(),
        Hit::Language => pick_language(),
        Hit::Click(i) => {
            with_win(|w| {
                if let Some(b) = w.form.button_mut() {
                    b.click = if i == 0 { "run".into() } else { "restore".into() };
                }
                w.invalidate();
            });
        }
        Hit::Open(i) => {
            with_win(|w| {
                if let Some(b) = w.form.button_mut() {
                    b.sliders_open = if i == 0 { "hover".into() } else { "right-click".into() };
                }
                w.invalidate();
            });
        }
        Hit::Layer(i) => {
            with_win(|w| w.form.live_layer = i);
            relayout();
        }
        Hit::Paired(i) => {
            with_win(|w| {
                if let Some(name) = w.form.paired.get(i).cloned() {
                    let e = &mut w.form.e;
                    if e.paired_devices.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
                        e.paired_devices.retain(|p| !p.eq_ignore_ascii_case(&name));
                    } else {
                        // Ticking one that was hidden brings it back.
                        e.paired_hidden.retain(|p| !p.eq_ignore_ascii_case(&name));
                        e.paired_devices.push(name);
                    }
                }
                w.invalidate();
            });
        }
        Hit::OutDev(i, k) => {
            with_win(|w| {
                if let Some((name, _)) = w.form.outs.get(i).cloned() {
                    let kind = crate::outputs::KINDS[k.min(3)];
                    let list = &mut w.form.e.output_devices;
                    list.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                    list.push((name, kind));
                }
                w.invalidate();
            });
        }
        Hit::AppWheel(i) => {
            with_win(|w| {
                w.form.e.app_wheel = crate::config::AppWheel::ALL[i.min(2)];
                w.invalidate();
            });
        }
        Hit::MiddleClick(i) => {
            with_win(|w| {
                w.form.e.app_middle_click = crate::config::MiddleClick::ALL[i.min(1)];
                w.invalidate();
            });
        }
        Hit::Stay(i) => {
            with_win(|w| {
                w.form.e.stay_on_screen = i == 0;
                w.invalidate();
            });
        }
        Hit::BarEdge(i) => {
            with_win(|w| {
                if let Some(e) = Edge::ALL.get(i) {
                    w.form.e.bar_edge = *e;
                }
                w.invalidate();
            });
        }
        Hit::StartPos(i) => {
            use crate::config::StartButton;
            with_win(|w| {
                w.form.e.start_button = [StartButton::Centre, StartButton::Left, StartButton::Hidden][i.min(2)];
                w.invalidate();
            });
        }
        Hit::Mode(i) => {
            with_win(|w| {
                if let Some(b) = w.form.button_mut() {
                    b.mode = ["toggle", "script", "scene"][i.min(2)].into();
                }
                w.invalidate();
            });
        }
        Hit::Row(i) | Hit::Handle(i) => {
            with_win(|w| {
                if w.form.sel != Some(i) {
                    w.form.sel = Some(i);
                    w.form.query.clear();
                }
                w.relayout();
            });
            sync_edits();
        }
        Hit::Icon(i) => {
            with_win(|w| {
                if let Some(name) = w.form.results.get(i).copied() {
                    if let Some(b) = w.form.button_mut() {
                        b.icon = name.to_string();
                    }
                }
                w.invalidate();
            });
        }
        Hit::PinRemove(i) => {
            // Out of the list now; unpinned on the bar when saved.
            with_win(|w| {
                if i < w.form.e.pins.len() {
                    let line = w.form.e.pins.remove(i);
                    w.form.unpinned.push(config::split_pin(&line).0.to_string());
                    w.form.status = t!("Unpinned when you Apply or Save.").into();
                }
                w.relayout();
            });
        }
        Hit::SetUse(i) => {
            let Some(Some(name)) = with_win(|w| w.form.pin_sets.get(i).cloned()) else { return };
            // The bar reads its file and changes; the list follows
            // (`pin_sets_changed`).
            crate::win::switch_pin_set(&name);
            status(&tf!("\u{201c}{name}\u{201d} goes on the bar.", name = name));
        }
        Hit::SetRemove(i) => {
            let Some(Some(name)) = with_win(|w| w.form.pin_sets.get(i).cloned()) else { return };
            let msg = match crate::win::with_app(|a| a.remove_pin_set(&name)) {
                Some(Ok(())) => tf!("Removed the pin set \u{201c}{name}\u{201d}. Its file is kept in settings\\pin-sets\\removed, next to nimblebar.exe.", name = name),
                Some(Err(m)) => m,
                None => t!("The bar is busy; try again.").into(),
            };
            pin_sets_changed();
            status(&msg);
        }
        Hit::TrayPlace(i, k) => tray_row_do(i, |key| {
            tray::set_place(key, [tray::Place::Bar, tray::Place::Overflow, tray::Place::Hidden][k.min(2)])
        }),
        Hit::TrayUp(i) => tray_row_do(i, |key| tray::move_step(key, -1)),
        Hit::TrayDown(i) => tray_row_do(i, |key| tray::move_step(key, 1)),
        Hit::TrayForget(i) => tray_row_do(i, tray::forget),
        Hit::TrayGroup(i) => pick_tray_group(i),
        Hit::TrayLook(i) => pick_tray_look(i),
        Hit::GroupArrow(g) => {
            if let Some((name, on)) = with_win(|w| w.tgroups.get(g).cloned()).flatten() {
                tray::set_collapsed(&name, !on);
                relayout();
            }
        }
        Hit::Thumb | Hit::Slider(_) => {}
        Hit::Act(a) => act(a),
    }
}

pub(super) fn act(a: Act) {
    match a {
        Act::MakerUse => maker_use(),
        Act::Reset => reset_form(),
        Act::MakerOwn => {
            pickers::apply_icon(None);
            // The chooser stays, to choose another.
            if with_win(|w| w.page == Page::Maker) == Some(true) {
                maker_back(t!("Back to the app's own icon."));
            }
        }
        Act::MakerBack => {
            if !pickers::back_to_chooser() {
                maker_back("");
            }
        }
        Act::Save => {
            let first = with_win(|w| w.form.first != First::No).unwrap_or(false);
            save(if first { After::Restart } else { After::Close });
        }
        Act::Cancel => close(),
        Act::Versions => versions_menu(),
        Act::LiveUseFor => live_use_for(),
        Act::SysArrange => {
            with_win(|w| {
                w.form.sys_arrange = !w.form.sys_arrange;
                w.relayout();
            });
        }
        Act::ResetAll => reset_all(),
        Act::SaveVersion => save_version(),
        Act::CancelVersion => {
            with_win(|w| {
                w.form.naming = false;
                w.relayout();
            });
        }
        Act::NewPinSet => {
            with_win(|w| {
                w.form.set_naming = true;
                w.relayout();
            });
            focus(Field::PinSetName);
        }
        Act::CancelPinSet => {
            with_win(|w| {
                w.form.set_naming = false;
                w.form.set_name.clear();
                w.relayout();
            });
            sync_edits();
        }
        Act::CreatePinSet => {
            let Some((name, from)) = with_win(|w| (w.form.set_name.clone(), w.form.pin_set.clone())) else { return };
            match crate::win::with_app(|a| a.new_pin_set(&name)) {
                Some(Ok(name)) => {
                    with_win(|w| {
                        w.form.set_naming = false;
                        w.form.set_name.clear();
                    });
                    pin_sets_changed();
                    sync_edits();
                    status(&tf!(
                        "\u{201c}{name}\u{201d} is on the bar: a copy of \u{201c}{from}\u{201d}, to change from here.",
                        name = name,
                        from = from
                    ));
                }
                Some(Err(m)) => status(&m),
                None => status(t!("The bar is busy; try again.")),
            }
        }
        Act::LiveAdd => {
            with_win(|w| {
                let n = (1..).find(|n| !w.form.e.live_icons.iter().any(|l| l.name == format!("icon{n}"))).unwrap_or(1);
                let pal = crate::icon_maker::palette();
                let c = pal.get(n * 5 % pal.len().max(1)).copied().unwrap_or(w.theme.accent);
                let mut li =
                    crate::live_icon::LiveIcon::for_pc(&format!("icon{n}"), &crate::live_icon::PC_VALUES[0], c);
                li.letter = "A".into();
                li.bar = false;
                w.form.e.live_icons.push(li);
                w.form.live_sel = Some(w.form.e.live_icons.len() - 1);
                w.relayout();
            });
            sync_edits();
            focus(Field::LiveLetter);
        }
        Act::LiveRemove => {
            with_win(|w| {
                if let Some(i) = w.form.live_sel.take() {
                    if i < w.form.e.live_icons.len() {
                        w.form.e.live_icons.remove(i);
                    }
                }
                w.relayout();
            });
            sync_edits();
        }
        Act::Backup => back_up(),
        Act::Import => import(),
        Act::OpenLog => {
            let path = data_dir().join("nimblebar.log");
            let _ = std::thread::Builder::new().name("open-log".into()).spawn(move || {
                if !path.exists() {
                    let _ = std::fs::write(&path, "");
                }
                let _ = std::process::Command::new("notepad.exe").arg(&path).spawn();
            });
        }
        Act::UpdateCheck => crate::win::update::look(),
        Act::UpdateInstall => crate::win::update::fetch(),
        Act::WinTaskbar => {
            crate::win::with_app(|a| a.tasks.launch("ms-settings:taskbar"));
        }
        Act::OpenIni | Act::OpenValues => {
            let path = if a == Act::OpenIni {
                settings_dir().join("nimblebar.ini")
            } else {
                let d = settings_dir().join("live-values");
                let _ = std::fs::create_dir_all(&d);
                d
            };
            // Off the UI thread: Explorer or Notepad can take a moment.
            let _ = std::thread::Builder::new().name("open-file".into()).spawn(move || {
                let op = wide("open");
                let w = wide(&path.to_string_lossy());
                unsafe {
                    windows::Win32::UI::Shell::ShellExecuteW(
                        None,
                        PCWSTR(op.as_ptr()),
                        PCWSTR(w.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                }
            });
        }
        Act::Apply => save(After::Stay),
        Act::RestartNow => save(After::Restart),
        Act::Pick => pick_color(Field::BarColor),
        Act::PickLight => pick_color(Field::BarColorLight),
        Act::ResetLook => reset_look(),
        Act::QuickStart => {
            // The new-install defaults are already in the form; say once,
            // after the restart, where the rest is.
            with_win(|w| w.form.e.features_hint = true);
            save(After::Restart);
        }
        Act::Guided => {
            with_win(|w| {
                w.form.first = First::Guided;
                w.page = Page::Home;
                w.scroll = 0;
                w.relayout();
            });
        }
        Act::Back | Act::Next => guided_step(a == Act::Next),
        Act::HueFind => hue_find(),
        Act::HuePair => hue_pair(),
        Act::PickFor(_)
        | Act::OpenIcons
        | Act::PictureFile
        | Act::MakeIcon
        | Act::ChoosePicture
        | Act::ItemAdd
        | Act::ItemRemove
        | Act::ItemBrowse
        | Act::GroupAdd(_) => pickers::press(a),
        Act::ReplaceToken => {
            with_win(|w| {
                w.form.replace_token = true;
                w.relayout();
            });
            focus(Field::Token);
        }
        Act::TrayMatch => {
            if !tray::match_windows() {
                status(t!("Windows keeps no list of tray icons here, so nothing was changed."));
            }
            relayout();
        }
        Act::ImportPins => {
            // Pins change at once, like the Tray page's changes.
            let n = crate::win::with_app(|a| a.import_native_pins()).unwrap_or(0);
            status(&match n {
                0 => t!("Every Windows pin is already here.").to_string(),
                1 => t!("Added 1 pin from Windows.").to_string(),
                n => tf!("Added {n} pins from Windows.", n = n),
            });
            pin_sets_changed();
        }
        Act::Add => {
            with_win(|w| {
                let n = (1..).find(|n| !w.form.e.buttons.iter().any(|b| b.id == format!("button_{n}"))).unwrap_or(1);
                w.form.e.buttons.push(ButtonDef {
                    id: format!("button_{n}"),
                    icon: "lightbulb".into(),
                    mode: "toggle".into(),
                    ..Default::default()
                });
                w.form.sel = Some(w.form.e.buttons.len() - 1);
                w.form.query.clear();
                w.relayout();
            });
            sync_edits();
            focus(Field::Label);
        }
        Act::Remove => {
            with_win(|w| {
                if let Some(i) = w.form.sel.take() {
                    if i < w.form.e.buttons.len() {
                        w.form.e.buttons.remove(i);
                    }
                }
                w.relayout();
            });
            sync_edits();
        }
    }
}

/// Reset: every setting back to how it was at the last save (or when the
/// window opened, if nothing was saved since), and the bar with it. The
/// window stays open.
pub(super) fn reset_form() {
    with_win(|w| {
        let mut e = config::editable(&w.old_text);
        e.autostart = crate::win::autostart::is_on();
        // Pins taken out of the list and not saved go back in: the list
        // is the bar's again.
        e.pins = std::mem::take(&mut w.form.e.pins);
        w.form.unpinned.clear();
        w.form.pick.close();
        w.form.e = e;
        w.form.status = t!("Back to how they were at the last save.").into();
        w.relayout();
    });
    pin_sets_changed();
    sync_edits();
    live();
}

/// "Reset appearance to defaults", once they say yes: restart NimbleBar,
/// and the new process backs up and resets the look files before it starts
/// (this one would write its own copy back on the way out).
pub(super) fn reset_look() {
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO};
    let Some(hwnd) = with_win(|w| w.hwnd) else { return };
    let text = wide(t!("Put NimbleBar's colours, sizes, brightness and icon dimming back to their defaults?\n\n\
         Pins, Home Assistant and your other settings stay. The old settings are kept as a backup \
         in the data folder next to nimblebar.exe, and NimbleBar restarts."));
    let caption = wide(t!("Reset appearance"));
    let r = unsafe {
        MessageBoxW(
            Some(hwnd),
            PCWSTR(text.as_ptr()),
            PCWSTR(caption.as_ptr()),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    };
    if r != IDYES {
        return;
    }
    close();
    let bar = crate::win::util::bar();
    unsafe {
        let _ = PostMessageW(Some(bar), WM_APP_RESTART, WPARAM(1), LPARAM(0));
    }
}

pub(super) fn pick_color(field: Field) {
    let Some((hwnd, mut custom, cur, light)) =
        with_win(|w| (w.hwnd, w.custom, w.form.text(field), field == Field::BarColorLight))
    else {
        return;
    };
    let fallback = match field {
        Field::BarColor | Field::BarColorLight => crate::theme::by_id(if light { "light" } else { "dark" }).bar_fill(),
        _ => with_win(|w| w.theme.accent).unwrap_or(crate::theme::by_id("dark").accent),
    };
    let cur = Rgb::parse(&cur).unwrap_or(fallback);
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: COLORREF(cur.colorref()),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    let ok = unsafe { ChooseColorW(&mut cc) }.as_bool();
    let edit = with_win(|w| {
        w.custom = custom;
        w.edit(field)
    });
    if ok {
        let c = cc.rgbResult.0;
        // Through the text box, so its EN_CHANGE previews it like typing.
        if let Some(h) = edit {
            set_text(h, &format!("#{:02X}{:02X}{:02X}", c as u8, (c >> 8) as u8, (c >> 16) as u8));
        }
    }
}
