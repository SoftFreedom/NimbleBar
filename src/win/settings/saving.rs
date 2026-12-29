//! Saving the settings, their earlier versions, and backups.

use super::*;

/// The open-file dialog. `kinds`: what each is called, and its files.
pub(in crate::win) fn open_file(owner: HWND, kinds: &[(&str, &str)]) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let filter: Vec<u16> = kinds
        .iter()
        .flat_map(|(name, files)| format!("{name}\0{files}\0").encode_utf16().collect::<Vec<_>>())
        .chain(Some(0))
        .collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut ofn) }.as_bool().then(|| from_wide(&buf))
}

/// The save-file dialog, for a zip.
pub(super) fn save_zip(owner: HWND, name: &str) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    for (b, c) in buf.iter_mut().zip(name.encode_utf16()) {
        *b = c;
    }
    let filter = wide(&format!("{}\0*.zip\0", t!("NimbleBar backups")));
    let ext = wide("zip");
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: PCWSTR(ext.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe { GetSaveFileNameW(&mut ofn) }.as_bool().then(|| from_wide(&buf))
}

/// "Back up...": ask where, and write it on a worker.
pub(super) fn back_up() {
    let Some(hwnd) = with_win(|w| w.hwnd) else { return };
    let Some(file) = save_zip(hwnd, &crate::win::backup::file_name()) else { return };
    let _ = std::thread::Builder::new().name("backup".into()).spawn(move || {
        let said = match crate::win::backup::save(Path::new(&file)) {
            Ok(()) => tf!("Backed up to {file}.", file = file),
            Err(e) => tf!("Not backed up: {e}.", e = e),
        };
        ui_later(move || status(&said));
    });
}

/// "Import a backup...": ask which, look at it on a worker, and once they
/// say yes restart into it.
pub(super) fn import() {
    let Some(hwnd) = with_win(|w| w.hwnd) else { return };
    let Some(file) = open_file(hwnd, &[(t!("NimbleBar backups"), "*.zip")]) else { return };
    let _ = std::thread::Builder::new().name("import".into()).spawn(move || {
        let looked = crate::win::backup::check(Path::new(&file));
        ui_later(move || match looked {
            Ok(()) => import_asking(file),
            Err(e) => status(&tf!("Not imported: {e}.", e = e)),
        });
    });
}

pub(super) fn import_asking(file: String) {
    let Some(hwnd) = with_win(|w| w.hwnd) else { return };
    let text = wide(&tf!(
        "Replace NimbleBar's settings and pins with the ones in this backup?\n\n{file}\n\n\
         What you have now is kept as a backup in the data folder next to nimblebar.exe, and NimbleBar restarts.\n\n\
         Settings can hold commands to run, so import only a backup you trust.",
        file = file
    ));
    let caption = wide(t!("Import a backup"));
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
    crate::win::backup::set_next(file.into());
    close();
    unsafe {
        let _ = PostMessageW(Some(crate::win::util::bar()), WM_APP_RESTART, WPARAM(2), LPARAM(0));
    }
}

/// What happens once the settings are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum After {
    /// Apply: the window stays open.
    Stay,
    /// Save and exit: close, restarting only if a change needs it.
    Close,
    /// Restart now, or after the first run.
    Restart,
}

pub(super) fn save(after: After) {
    let Some(r) = with_win(|w| {
        let mut e = read_form(w);
        if !e.bar_color.is_empty() && Rgb::parse(&e.bar_color).is_none() {
            return Err((t!("The bar colour should look like #0F0F10.").to_string(), Some(Page::Appearance), None));
        }
        if !e.ha_url.trim().is_empty() {
            if let Err(why) = crate::ws::parse_url(e.ha_url.trim()) {
                return Err((tf!("Home Assistant: {e}.", e = why.here().trim_end_matches('.')), Some(Page::Ha), None));
            }
        }
        if !e.hue_bridge.trim().is_empty() && crate::hue::clean_bridge(&e.hue_bridge).is_none() {
            return Err((t!("The Hue bridge's address should look like 192.168.1.30.").into(), Some(Page::Ha), None));
        }
        if let Some(i) = e.buttons.iter().position(|b| !b.has_entity()) {
            return Err((tf!("Button {i} needs an entity, like switch.lamp.", i = i + 1), Some(Page::Ha), Some(i)));
        }
        // One added and never filled in just goes.
        e.commands.retain(|m| *m != crate::menu_items::MenuItem::empty());
        if let Some(i) = e.commands.iter().position(|m| !m.complete()) {
            w.form.e.commands = e.commands;
            w.form.pick.item = Some(i);
            return Err((
                tf!("Menu item {i} needs a name and something to open.", i = i + 1),
                Some(Page::Behaviour),
                None,
            ));
        }
        let token = w.form.token.trim().to_string();
        if !token.is_empty() && e.token_file.trim().is_empty() {
            // From the settings folder, so the whole folder can be moved.
            e.token_file = "..\\data\\ha-token.txt".into();
        }
        // The form is what's written, so nothing seems unsaved afterwards.
        w.form.e.token_file = e.token_file.clone();
        if w.form.e.commands.len() != e.commands.len() {
            w.form.e.commands = e.commands.clone();
            w.form.pick.item = None;
        }
        let after = if after == After::Close && !w.restart.is_empty() { After::Restart } else { after };
        if after != After::Stay {
            w.saved = true;
        }
        Ok((
            w.hwnd,
            w.path.clone(),
            config::write(&e, &w.old_text),
            token,
            resolve_path(&e.token_file),
            e.autostart,
            after,
            w.old_text.clone(),
            std::mem::take(&mut w.form.unpinned),
        ))
    }) else {
        return;
    };
    let (me, path, text, token, token_path, autostart, after, before, unpinned) = match r {
        Ok(v) => v,
        Err((msg, page, row)) => {
            with_win(|w| {
                if let Some(p) = page {
                    w.page = p;
                }
                if row.is_some() {
                    w.form.sel = row;
                }
                w.form.status = msg;
                w.relayout();
            });
            sync_edits();
            return;
        }
    };
    sync_edits();
    status(t!("Saving..."));
    // Pins taken out of the list come off the bar now; the pin set's
    // file is also written below, ahead of any restart.
    let pin_set = if unpinned.is_empty() { None } else { crate::win::with_app(|a| a.unpin_specs(&unpinned)).flatten() };
    let me = hval(me);
    // Off the UI thread: it never waits on the disk. The token is written
    // only to its file, never logged.
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let failed = || {
            // The pins taken out are still to be saved.
            let again = unpinned.clone();
            ui_later(move || {
                with_win(|w| w.form.unpinned.splice(0..0, again).for_each(drop));
            });
            unsafe {
                let _ = PostMessageW(Some(hwnd(me)), WM_APP_SETTINGS_FAILED, WPARAM(0), LPARAM(0));
            }
        };
        if let Some((set_path, set_text)) = pin_set {
            if crate::files::write_atomic(&set_path, &set_text).is_err() {
                failed();
                return;
            }
        }
        if !token.is_empty() {
            if let Some(dir) = token_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if crate::files::write_atomic(&token_path, &token).is_err() {
                failed();
                return;
            }
        }
        if crate::win::autostart::is_on() != autostart && !crate::win::autostart::set(autostart) {
            failed();
            return;
        }
        // The file as it was, kept among the earlier versions.
        if !before.trim().is_empty() && before != text {
            keep_history(&before);
        }
        if crate::files::write_atomic(&path, &text).is_err() {
            failed();
            return;
        }
        match after {
            After::Restart => post(WM_APP_RESTART),
            After::Close => ui_later(|| {
                with_win(|w| w.saved = true);
                close();
            }),
            After::Stay => ui_later(move || {
                // The file now holds this; Cancel goes back to here.
                with_win(|w| {
                    w.old_text = text.clone();
                    w.applied_text = text;
                    w.original_cfg = crate::win::with_app(|a| a.cfg.clone()).unwrap_or_default();
                    w.original = crate::win::with_app(|a| a.fill).unwrap_or(w.original);
                    w.original_sliders = w.form.e.sliders;
                    w.form.status = if w.restart.is_empty() {
                        t!("Saved.").into()
                    } else {
                        t!("Saved. Restart to use the changes named at the top.").into()
                    };
                    w.invalidate();
                });
            }),
        }
    });
}

/// Keep `text`, the settings file before a save, in `settings-history\`,
/// and only the newest there. On the saving worker.
pub(super) fn keep_history(text: &str) {
    keep_autosave(text, false);
}

/// Keep an autosave: the file before a save, or (`unsaved`) changes the
/// window closed without saving, so they aren't lost.
pub(super) fn keep_autosave(text: &str, unsaved: bool) {
    let dir = data_dir().join(crate::versions::HISTORY_DIR);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let name = if unsaved { crate::versions::unsaved_file } else { crate::versions::history_file };
    let name = crate::versions::free_name(name(t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond), |n| {
        dir.join(n).exists()
    });
    let _ = crate::files::write_atomic(dir.join(name), text);
    let files: Vec<String> = std::fs::read_dir(&dir)
        .map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    for f in crate::versions::to_prune(&files) {
        let _ = std::fs::remove_file(dir.join(f));
    }
}

/// A version's words in the menu, and its file.
pub(super) type Labelled = (String, PathBuf);

/// Earlier and named versions, newest first: (label, file).
pub(super) fn version_list() -> (Vec<Labelled>, Vec<Labelled>) {
    let read = |dir: &str| -> Vec<(String, PathBuf)> {
        std::fs::read_dir(data_dir().join(dir))
            .map(|r| r.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect())
            .unwrap_or_default()
    };
    let mut named: Vec<(String, PathBuf)> = read(crate::versions::NAMED_DIR)
        .into_iter()
        .filter_map(|(n, p)| n.strip_suffix(".ini").map(|s| (s.to_string(), p.clone())))
        .collect();
    named.sort_by_key(|a| a.0.to_lowercase());
    let mut earlier: Vec<(String, String, PathBuf)> = read(crate::versions::HISTORY_DIR)
        .into_iter()
        .filter_map(|(n, p)| crate::versions::history_label(&n, crate::win::locale::date_time).map(|l| (n, l, p)))
        .collect();
    earlier.sort_by(|a, b| b.0.cmp(&a.0));
    (named, earlier.into_iter().take(15).map(|(_, l, p)| (l, p)).collect())
}

/// Versions: name the settings as they stand, or load a named or earlier
/// version into the window, to apply or save like any change.
pub(super) fn versions_menu() {
    let Some((hwnd, r, fg, bg, dpi)) = with_win(|w| {
        let r = w
            .items
            .iter()
            .find(|it| matches!(it.d, Draw::Menu(Act::Versions, _)))
            .map(|it| w.to_client(it.r))
            .unwrap_or_default();
        (w.hwnd, r, w.theme.fg, w.theme.elev, w.dpi)
    }) else {
        return;
    };
    let (named, earlier) = version_list();
    use crate::win::menu::Entry;
    // Default is always there: every setting as a new copy starts, as
    // Reset all does.
    let mut entries = vec![
        Entry::Item(1, t!("Save these settings with a name...").into()),
        Entry::Separator,
        Entry::Item(1000, t!("Default").into()),
    ];
    let mut files = Vec::new();
    if !named.is_empty() {
        entries.push(Entry::Separator);
        for (n, p) in named {
            files.push((n.clone(), p));
            entries.push(Entry::Item(files.len() + 1, tf!("Use \u{201c}{n}\u{201d}", n = n)));
        }
    }
    entries.push(Entry::Separator);
    if earlier.is_empty() {
        entries.push(Entry::Item(0, t!("Autosaves show here after a save").into()));
    }
    for (l, p) in earlier {
        files.push((l.clone(), p));
        entries.push(Entry::Item(files.len() + 1, l));
    }
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    match crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y)) {
        0 => {}
        1 => {
            with_win(|w| {
                w.form.naming = true;
                w.relayout();
            });
            focus(Field::VersionName);
        }
        1000 => reset_all(),
        n => {
            let Some((label, path)) = files.get(n - 2).cloned() else { return };
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    load_text(&text, &tf!("Loaded {label}. Apply or Save to keep it; Reset goes back.", label = label))
                }
                Err(_) => status(t!("Couldn't read that version.")),
            }
        }
    }
}

/// The form from a settings file's text, staying open (Reset and
/// versions).
pub(super) fn load_text(text: &str, msg: &str) {
    let text = text.to_string();
    let msg = msg.to_string();
    with_win(move |w| {
        let mut e = config::editable(&text);
        e.autostart = w.form.e.autostart;
        // A version is settings; what's pinned is the pin set's.
        e.pins = std::mem::take(&mut w.form.e.pins);
        w.form.pick.close();
        w.form.e = e;
        w.form.live_sel = None;
        w.form.sel = None;
        w.form.status = msg;
        w.relayout();
    });
    sync_edits();
    live();
}

/// Every setting but what you made or connected ([`config::reset`]). Saved
/// only with Apply or Save, and the old file is kept as an earlier version.
pub(super) fn reset_all() {
    with_win(|w| {
        let old = std::mem::take(&mut w.form.e);
        w.form.pick.close();
        w.form.e = config::reset(old);
        w.form.status = t!("Every setting is back to how it starts, but your pins, smart home, live icons, menu items and devices. Apply or Save to keep it; Reset goes back.").into();
        w.relayout();
    });
    sync_edits();
    live();
}

/// Keep the form as it stands under the name typed.
pub(super) fn save_version() {
    let Some((name, text)) = with_win(|w| (w.form.version_name.clone(), config::write(&read_form(w), &w.old_text)))
    else {
        return;
    };
    let Some(name) = crate::versions::clean_name(&name) else {
        status(t!("Type a name for this version first."));
        return;
    };
    status(t!("Saving..."));
    // Off the UI thread: it never waits on the disk.
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let dir = data_dir().join(crate::versions::NAMED_DIR);
        let ok = std::fs::create_dir_all(&dir).is_ok()
            && crate::files::write_atomic(dir.join(format!("{name}.ini")), text).is_ok();
        ui_later(move || {
            with_win(|w| {
                if ok {
                    w.form.naming = false;
                    w.form.version_name.clear();
                }
                w.form.status = if ok {
                    tf!("Kept as \u{201c}{name}\u{201d}. It's under Versions.", name = name)
                } else {
                    t!("Couldn't write the version's file.").into()
                };
                w.relayout();
            });
            sync_edits();
        });
    });
}

/// Show the form on the bar as it stands, and note what needs a restart.
pub(super) fn live() {
    let Some((text, first)) = with_win(|w| (config::write(&read_form(w), &w.old_text), w.form.first)) else { return };
    let cfg = config::load(&text, &settings_dir());
    let before = crate::lang::code();
    let restart = crate::win::with_app(|a| a.preview_config(cfg)).unwrap_or_default();
    if crate::lang::code() != before {
        spoken();
    }
    with_win(|w| {
        // A first run restarts anyway when it finishes.
        let restart = if first == First::No { restart } else { Vec::new() };
        if restart != w.restart {
            w.restart = restart;
            w.relayout();
        }
    });
}

/// Whether the form holds changes the file doesn't.
pub(super) fn dirty() -> bool {
    with_win(|w| config::write(&read_form(w), &w.old_text) != w.applied_text).unwrap_or(false)
}

/// The window's close box: with unsaved changes, ask.
pub(super) fn close_asking() {
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDCANCEL, IDYES, MB_ICONQUESTION, MB_YESNOCANCEL};
    if !dirty() {
        close();
        return;
    }
    let Some(hwnd) = with_win(|w| w.hwnd) else { return };
    let text = wide(t!("Save your changes to NimbleBar's settings?\n\nNo puts the bar back the way it was."));
    let caption = wide(t!("NimbleBar settings"));
    let r = unsafe {
        MessageBoxW(Some(hwnd), PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), MB_YESNOCANCEL | MB_ICONQUESTION)
    };
    if r == IDYES {
        save(After::Close);
    } else if r != IDCANCEL {
        close();
    }
}

/// A setting changed on the bar while this window is open: the form follows.
pub fn edited_elsewhere(edit: impl Fn(&mut Editable) + Send + 'static) {
    ui_later(move || {
        with_win(|w| {
            edit(&mut w.form.e);
            w.relayout();
        });
    });
}

/// "Hide from the switcher", in the settings.
pub fn hide_device(e: &mut Editable, name: String, paired: bool) {
    if paired {
        e.paired_devices.retain(|p| !p.eq_ignore_ascii_case(&name));
        if !e.paired_hidden.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
            e.paired_hidden.push(name);
        }
    } else {
        e.output_devices.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        e.output_devices.push((name, crate::outputs::DevIcon::Hidden));
    }
}

/// The settings file changed under the window (the bar wrote something in
/// it): read again so a later Save keeps it.
pub fn file_changed(text: &str) {
    let text = text.to_string();
    with_win(move |w| {
        w.old_text = text.clone();
        // As the file has it, not the form: what isn't saved yet still
        // counts as that.
        w.applied_text = config::write(&config::editable(&text), &text);
    });
}
