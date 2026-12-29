# Contributing to NimbleBar

## What is welcome

- **Bug reports.** Always. The more exactly you can say what you did and
  what happened, the sooner it can be found.
- **Better translations.** The languages other than English were made by an
  AI and not checked by speakers. Each is one file in `assets/languages`.
- **Fixes.** A pull request that fixes something is welcome.
- **Features.** Feel free to ask for one in an issue, though I may not get
  to it. You can also build it yourself: NimbleBar is meant to be a starting
  point for your own taskbar.

NimbleBar is looked after in spare time. A fix or an answer may take a
while.

## Ground rules

NimbleBar is built around these, and a change needs to keep to them.

- **Light and fast.** The budget: under 25 MB of memory (private working
  set, Task Manager's Memory column), nothing to do while idle apart from
  the clock's tick once a minute, and reveal or hide within one frame. A
  game in front should never notice NimbleBar. The README has the current
  figures.
- **The UI thread never waits.** Anything that can take time (devices, files,
  the network, other programs) runs on a worker thread and posts its result
  to the bar window.
- **Events first, and no new standing timer.** React to what Windows sends.
  NimbleBar has one timer that always runs: the clock's, once a minute.
- **Don't add an input hook.** The one there is, for the Windows key, is
  described in
  [DESIGN.md](docs/development/DESIGN.md#keyboard-and-screen-readers).
- **Colours come from the theme.** No colour is written into the drawing
  code.
- **Optional things cost nothing when they're off.** A feature that is off,
  or not set up, starts no thread, timer or connection. A new install starts
  with nothing that watches the keyboard, listens on Bluetooth or connects
  to anything.

## Building and testing

[DEVELOPING.md](docs/development/DEVELOPING.md) explains how the code is laid out, and its
[Build and test](docs/development/DEVELOPING.md#build-and-test) section has what you need and
the commands. The `hue` feature works only together with `home-assistant`.

Before sending a change, run `cargo fmt`, `cargo clippy` and `cargo test`
(GitHub runs them too), and try what you changed in a build on Windows.
Kill `nimblebar.exe` in Task Manager once to check that Windows' taskbar
comes back.

## Without changing the code

Some things need no change to the code at all: a battery device, your own
menu items, live icons fed by your own programs, and Send to phone.
[Your own battery devices, menu items and scripts](docs/your-own-additions.md)
has them.

## Built-in support for a new kind of battery device

When a brand's devices all report the same way (as Razer's do), built-in
support helps everyone with that brand. Copy the Razer pair:

- `src/razer.rs` is the pure part: building requests and reading replies,
  with unit tests made from bytes captured on a real device.
- `src/win/battery.rs` does the Windows calls on the battery worker:
  finding the device and exchanging reports.

Keep to the rules above: only on the battery worker, only during a scan,
nothing that waits more than a fraction of a second per device. Say which
device you tested on, and paste the captured bytes into the tests.

A Razer device that works with a line in the device list goes into `DEVICES`
in `src/razer.rs`, with a comment saying it was tested, and how it connects.

## Other changes

- Settings belong in `src/config.rs` (reading and writing `nimblebar.ini`)
  and the settings window in `src/win/settings.rs`. A new slider is a
  `Range` at the end of `RANGES`.
- Write NimbleBar's own files through `src/files.rs` (`write_atomic`), and
  never write back a file whose read failed: `text_to_edit` says when.
- Put logic that doesn't need Windows in a top-level module with unit
  tests, and keep `src/win/` to the Windows calls.
- Don't add a dependency to get a feature working.
- Say plainly what you could and couldn't test, above all hardware you
  don't have.
- If a change alters how a part described in [DESIGN.md](docs/development/DESIGN.md) works,
  change that section in the same commit.
- Keep the tone of the user-facing text: short plain sentences, no jargon.

## Licence

NimbleBar is GPL-3.0-or-later. By sending a change you agree that it's
shared under the same licence.
