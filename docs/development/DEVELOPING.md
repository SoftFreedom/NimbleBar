# Developing NimbleBar

How the code is laid out and how to work on it. [README.md](../../README.md) is
the introduction for people who use it. [CONTRIBUTING.md](../../CONTRIBUTING.md)
has the ground rules a change must keep, and [DESIGN.md](DESIGN.md) says
how the main parts work and why they are built that way.

## The short version

- **Native Rust on the Win32 API**, through Microsoft's `windows` crate. No
  UI framework, no web view. There are two direct dependencies: `windows`
  (with `windows-core`) and `serde_json`.
- **Drawn with GDI** into a 32-bit bitmap in memory, copied to the window
  with `BitBlt` (`src/win/surface.rs`). There is no drawing library. The
  icon maker uses Direct2D and DirectWrite for colour emoji.
- **Windows' own taskbar is hidden, not removed**, and a second small
  program, `nimblebar-guard.exe`, shows it again whenever `nimblebar.exe`
  exits.
- **Showing and hiding is NimbleBar's own code** (`src/autohide.rs`,
  `src/win/space.rs`), with no delay and no slide.
- **Start-up time doesn't matter much**: it starts once at sign-in. What
  matters is how it responds while running and how much it holds in memory.

[DESIGN.md](DESIGN.md) has how each of these works.

## Build and test

You need, on 64-bit Windows:

- Rust 1.87 or later, the stable `x86_64-pc-windows-msvc` toolchain, from
  rustup.rs.
- Microsoft's C++ build tools and a Windows SDK. rustup offers to install
  them if they are missing. They are a download of several gigabytes.
- git on `PATH`, if you want the log to name the commit a build came from.
  Without git it says "unknown".

```
cargo build --release --locked
cargo test --release
```

The two programs are `target\release\nimblebar.exe` and
`target\release\nimblebar-guard.exe`. Most tests cover the logic that doesn't
call Windows. Those under `src/win/` lay out and draw the bar, the panels and
the settings window without showing them. How it behaves on a real desktop is
checked by running it.

`cargo build --release --no-default-features` turns smart home (Home
Assistant and Philips Hue) off: no settings page, no connection, no buttons.
The websocket and HTTP client code is still compiled into that exe; it is
never called.

One trap: Windows PowerShell 5.1 with `$ErrorActionPreference = "Stop"`
treats cargo's progress lines as an error and stops the build. Run cargo
from a plain terminal, Command Prompt or Git Bash.

## Trying a build

NimbleBar hides the Windows taskbar, so check the way back first.

1. If a copy of NimbleBar is already running, quit it. Only one runs at a
   time: a second one exits at once without a message.
2. Run `target\release\nimblebar.exe`. NimbleBar's bar takes the place of
   Windows' taskbar.
3. Open Task Manager (Ctrl+Shift+Esc) and end `nimblebar.exe`. Windows'
   taskbar must come back at once. If it doesn't, stop there:
   [TROUBLESHOOTING.md](../TROUBLESHOOTING.md) says how to get it back.
4. Start it again and use it. Right-click an empty part of the bar for
   **Quit NimbleBar**.

Settings, the log and everything else NimbleBar writes are in the `settings`
and `data` folders next to its exe, so a build you run from `target\release` keeps its data there,
and `cargo clean` deletes it.

Things that help while working:

- `dev\rebuild.cmd` (Command Prompt) or `dev/rebuild.sh` (Git Bash) rebuilds
  while NimbleBar runs. cargo can't overwrite a running exe, so the script
  moves the running pair aside, builds, and asks the running bar to restart
  into the new build. Close the settings window first: a restart closes it
  without saving.
- `nimblebar.exe --shot bar` asks the running NimbleBar to save a PNG of its
  own bar to `target\release\data\shots\`. `--shot flyout`, `--shot settings`,
  `--shot settings:<page>` and `--shot all` do the same for an open panel
  and the settings window. `--shot bar:1600:pins` draws the bar as on a
  monitor 1600 pixels wide, with pinned apps only, for pictures in
  documents, and `--shot bar:edge=left` as at that edge of the screen.
  `--shot more` draws the open panel of the apps there is no room for;
  `full` (`--shot more:full:edge=left`) repeats the apps until there are too
  many. It never
  captures the desktop. The top of
  `src/win/shot.rs` lists the pages.
- `nimblebar.exe --pictures <sample.json> <folder>` draws the bar and its
  panels from made-up values, beside a NimbleBar that is in use and without
  touching it. Run it from a copy of the exe with a `settings` folder of its
  own. The top of `src/win/pictures.rs` says what it saves.
- `cargo test --release -- --ignored bar_pictures` saves pictures of the bar
  at every edge, few apps and many, without NimbleBar running
  (`src/win/bar_tests.rs`).
- `trace = 1` under `[general]` in `nimblebar.ini` adds reveal and hide
  timings to `nimblebar.log`.
- `cargo run --example ha_probe -- http://homeassistant.local:8123 <token file> light.x`
  checks a Home Assistant connection from a terminal, without the bar.
  `examples/rescue_probe.rs` tries the pause-and-resume half of the
  Bluetooth recovery the same way.
- `python dev/wss-test-server.py <folder>` stands in for a Home Assistant
  behind `https://`, for the ignored tests in `src/win/wss.rs`. The top of
  the file says how.

## Command-line switches

`nimblebar.exe` with no switch starts the bar. The others talk to the bar
that is already running, then exit:

| Switch | What it does |
|---|---|
| `--restore-taskbar` | Quits NimbleBar if it's running and shows Windows' taskbar. |
| `--backup <file>` | Writes a backup of the settings to that file, with NimbleBar running or not. Says nothing; exits with 0 if it worked. |
| `--import <file>` | Quits the running NimbleBar, puts the backup's settings in place of this copy's, then starts as usual. |
| `--reset-look` | Puts colours, sizes and dimming back to their defaults, keeping a backup of the old settings, then starts as usual. |
| `--pin-set <name>` | Puts another pin set on the bar ([docs/pin-sets.md](../pin-sets.md)). |
| `--keyboard` | Gives the running bar the keyboard, at its first part. For a shortcut with a shortcut key. |
| `--restart` | Asks the running bar to restart itself, into whatever exe is at its path now. |
| `--shot ...` | Saves pictures of NimbleBar's own windows (above). |
| `--pictures ...` | Draws pictures from made-up values (above). It doesn't need or talk to a running bar. |
| `--self-check <version>` | Used by an update: says, by its exit code, whether this program is that version, and leaves. |
| `--close-for-setup` | Used by the installer: quits the NimbleBar in this folder, shows Windows' taskbar and ends the guardian. |
| `--after <pid>` | Used by NimbleBar itself when it restarts: wait for the old process to end first. |

## The icon

`assets/nimblebar.ico` is the icon of both programs, the installer and the
settings window. `build.rs` puts it in the programs. `python dev/make-icon.py`
draws it; for a version of your own, replacing the file is enough.

## Where things are

`src/lib.rs` lists every module. The split that matters:

**`src/*.rs`: logic that never calls Windows.** Most of the tests are here.

| Files | What they hold |
|---|---|
| `autohide.rs` | The auto-hide state machine. |
| `config.rs`, `reset.rs`, `versions.rs`, `backup.rs`, `settings_search.rs` | Reading and writing `nimblebar.ini`, resets, kept versions of the settings, what a backup holds, the settings window's search. |
| `pin_sets.rs`, `pin_sync.rs`, `order.rs`, `identity.rs`, `grouping.rs` | Pins, pin sets, the order of the app row, which app a window belongs to, how windows share buttons. |
| `edge.rs`, `placement.rs`, `overflow.rs`, `dead_zone.rs`, `slider.rs`, `clock.rs`, `calendar.rs` | The geometry of a bar at any edge of the screen, where the bar's parts go, which app buttons fit, the hover dead zone, slider maths, the clock's text, the calendar grid. |
| `lang.rs`, `lang_file.rs` | The language in use and the texts in it; reading the files in `assets/languages` and finding the texts in the source, shared with `build.rs`. |
| `theme.rs`, `palettes.rs` | Colours. `palettes.rs` is the list of themes: edit it to change one or add one. |
| `progress.rs`, `thumb_buttons.rs`, `jump_list.rs` | What apps say about their progress and about their own buttons under a preview, and the form of Windows' jump list files. |
| `tray_proto.rs`, `tray_layout.rs`, `app_dims.rs` | The format tray icons arrive in, where each icon goes, per-app icon dimming. |
| `battery.rs`, `devices.rs`, `razer.rs`, `airpods.rs`, `power.rs` | Battery levels: what to show, the device list file, Razer's report bytes, AirPods' broadcast, the PC's own battery. |
| `rescue.rs` | What to do when Bluetooth headphones drop out. |
| `update.rs`, `zip.rs` | Versions, what a release must hold, checksums, and reading and writing zips. |
| `ha.rs`, `ha_client.rs`, `ws.rs`, `net_error.rs`, `hue.rs`, `hue_client.rs`, `smart.rs`, `light_memory.rs`, `entity_pick.rs` | Smart home: Home Assistant's messages and connection, the websocket client, why a connection or certificate failed in words, the Hue bridge, one handle over both, and which devices the settings window's Pick lists. |
| `live_icon.rs`, `icon_maker.rs`, `icon_folder.rs`, `mdi.rs` | Live icons, icons made in NimbleBar, which picture in the `icons` folder is an app's, the icon font's names (`build.rs` makes the table from `assets/mdi/_variables.scss`). The font is a subset of Material Design Icons: `assets/mdi/README.md` says what was left out and how to make it again. |
| `search.rs`, `outputs.rs`, `menu_items.rs` | The Start menu's search, the output-device row, the user's own items on the right-click menu. |
| `net.rs`, `wifi.rs`, `night_light.rs` | What the PC is online through, the Wi-Fi list with a new network's password and profile, and the form of Windows' night light value. |
| `parts.rs` | What a part of a window is to the keyboard and to screen readers: its name, role, state and place, and which part a key goes to next. |
| `png.rs`, `resample.rs`, `log.rs`, `files.rs` | A small PNG writer for `--shot`, icon scaling, the log file, and writing a file so that a crash can't leave it half-written. |

**`src/win/`: everything that calls Windows.**

| Files | What they hold |
|---|---|
| `mod.rs` | `run` (the program's whole life), the message loop, the window procedures, the right-click menus. |
| `app.rs` | The `App`: all state, and what the bar does. |
| `paint.rs`, `clock_stack.rs`, `surface.rs`, `icons.rs`, `image.rs`, `menu.rs` | Laying out and drawing the bar, the clock of a bar at a side of the screen, the drawing surface, icons, image files, NimbleBar's own menus. |
| `tasks.rs`, `native_pins.rs`, `sets.rs`, `drop.rs` | The task list and pins, Windows' own pins folder, pin sets on disk, dragging a file onto an app button. |
| `locale.rs` | Windows' own languages, how the region writes dates and weeks, and the title of the Alt+Tab window. |
| `shell_names.rs`, `taskband.rs`, `thumb_bar.rs`, `jumps.rs`, `tip.rs` | The names Windows has for apps, receiving badges, progress and apps' own buttons, those buttons with their pictures, reading, opening and changing jump lists, the name under the pointer. |
| `tray.rs` | Taking over the notification area and giving it back. |
| `flyout.rs`, `wifi_panel.rs`, `start.rs`, `peek.rs`, `secondary.rs` | The bar's panels, the network panel, the Start menu, peeking at the desktop, the bars on other monitors. |
| `parts.rs`, `flyout\parts.rs`, `keys.rs`, `uia.rs` | The parts of the bar and of its panels, working them from the keyboard, telling screen readers about them. |
| `audio.rs`, `media.rs`, `bt.rs`, `radios.rs`, `net.rs`, `wifi.rs`, `quiet.rs`, `camera.rs`, `keyboard.rs` | Volume, now playing, Bluetooth audio devices, Wi-Fi and Bluetooth on and off, the connection, Wi-Fi networks, night light and do not disturb, camera and microphone in use, the touch keyboard button. |
| `battery.rs`, `airpods.rs`, `rescue.rs`, `sysmon.rs`, `values.rs`, `command.rs` | Battery scans, listening for AirPods, the Bluetooth recovery, CPU and memory values, the `live-values` folder, running the user's own command lines. |
| `settings.rs` and `settings\` | The settings window. `settings.rs` has its types, the window and its messages; the files in the folder are listed below. |
| `icon_maker.rs`, `icon_folder.rs`, `live_icon.rs` | Drawing made icons and live icons, watching the `icons` folder and copying into it. |
| `native.rs`, `space.rs`, `guard.rs`, `reset.rs`, `backup.rs`, `autostart.rs`, `winkey.rs` | Hiding and showing Windows' taskbar, reserving the bar's space and noticing full-screen programs, starting the guardian, the ways out, backing up and importing the settings, Start with Windows, the Windows-key hook. |
| `winhttp.rs`, `wss.rs` | Downloads over HTTPS and the encrypted websocket, both through WinHTTP. |
| `update.rs`, `setup.rs` | Checking for a new version and putting it in place; what the installer asks of the bar. |
| `shot.rs`, `pictures.rs`, `util.rs`, `bar_tests.rs`, `preview_tests.rs`, `keys_tests.rs`, `settings\access_tests.rs` | `--shot`, `--pictures`, small helpers, tests that lay the bar out without a window, tests of window previews and jump lists, tests of the keyboard and of screen readers' questions on a desktop of their own. |
| `settings\review_tests.rs` | An ignored test that saves a picture of every screen in one language, with the texts in each, for a speaker to check. |

**`src/win/settings/`: the settings window, by job.**

| Files | What they hold |
|---|---|
| `layout.rs` | What every page is made of: sections, rows and notes, and where the text boxes go. |
| `home.rs`, `preview.rs` | The **Your bar** page, and its picture of the bar. |
| `pages.rs`, `live.rs`, `smart_home.rs`, `maker.rs` | The other pages and the menus they open. |
| `pickers.rs` | Lists that choose instead of type: pictures, smart home devices, menu items, battery devices, grouping. |
| `draw.rs`, `rows.rs` | Drawing what is on a page, and the rows of its lists. |
| `form.rs` | What the text boxes, switches and sliders read and change. |
| `actions.rs` | What a click or a key does. |
| `saving.rs` | Saving, earlier versions and backups. |
| `access.rs` | The window's keyboard, and its parts for screen readers. |

`src/bin/nimblebar-guard.rs` is the guardian. It waits on the main process
and shows Windows' taskbar when that process ends.

## Things to know before changing code

- **One thread owns the windows.** The `App` lives in a thread-local
  `RefCell` in `src/win/mod.rs`, and handlers reach it through `with_app`.
  Never hold that borrow across a call that runs its own message loop or
  waits for another window (a menu, a dialog, `SendMessageTimeout`):
  messages that arrive meanwhile find the `App` busy and are skipped.
- **Slow work goes to a worker thread**, which posts its result back to the
  bar window (`post_box` in `src/win/util.rs`). Devices, files, the network
  and other programs all count as slow.
- **Icons the bar draws are freed with `icons::destroy`**, never
  `DestroyIcon` directly. Windows can give a freed icon's handle to the next
  icon made, so the icon cache has to forget it first.
- **`repaint()` draws only while the bar is on screen.** Hidden, it marks
  the bar out of date and the bar is drawn as it comes up. `draw()` draws
  either way.
- **Whatever can be clicked needs a part** (`win/parts.rs`,
  `flyout/parts.rs`, `settings/access.rs`), or the keyboard and screen
  readers never find it.
- **Every text shown or told to a screen reader is marked** (see
  [Texts and languages](#texts-and-languages)). Never compare one, or write
  it to a file: it is another text in another language.
- **The bar is one flat fill** with no line along its top.

## Texts and languages

The English is in the code, inside a macro from `src/lang.rs`:

- `t!("Volume")` for a text as it is;
- `tf!("Mute {name}", name = row.name)` with something filled in;
- `n!("CPU")` for one in a constant table, and `lang::tr(...)` where it is
  shown;
- `said!("can't find {bridge}", bridge = b)` for a reason that goes both to
  the log (`{}`, English) and to the user (`{:#}`).

What follows a `~` is for translators and never shown:
`t!("Open~a network without a password")`. Use it when one English word has
two meanings. The log, command-line answers and what is written in files stay
plain English.

**A new or changed text** needs its translation in every file of
`assets/languages`. The test `every_language_is_complete` lists what is
missing, left over, or has other `{places}`. Until then the program shows the
English.

**To correct a translation,** change the line under the English in the
language's file and build.

**To add a language,** copy one of the files to `<code>.txt`, change the
lines at its top and the translations:

- `code` is the file's name and what `language =` in the settings says;
- `name` is the language's own name for itself;
- `windows` is how Windows' names for it begin (`pt`, or `zh-CN zh-SG`);
- `font` is only for letters Segoe UI doesn't have.

Nothing else has to change; to drop a language, delete its file. The tests
whose names start with `every_language_fits` draw the settings pages and the
panels in each language and list the words that are cut off: shorten those.
Then look at it: `language_pictures` (an ignored test) saves every settings
page, and `--pictures` takes a `"language"` in its JSON file for the panels.
Right-to-left languages would need more than a file: the drawing code goes
from left to right.

## AI assistance

Most of the code was written with an AI coding assistant.
