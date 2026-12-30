# NimbleBar

NimbleBar is an open-source replacement for the Windows 11 taskbar, fast and
lightweight, written in Rust on the plain Win32 API. It hides Windows' own
taskbar (and gives it back the moment NimbleBar quits or crashes) and puts
its own bar in its place. The bar can sit at any edge of the screen, and
stay there or hide until the pointer touches that edge.

**Just want to use it?**
[Download NimbleBar](https://github.com/SoftFreedom/NimbleBar/releases/latest):
on that page, under **Assets**, pick the installer
(`NimbleBar-<version>-Setup.exe`). It isn't signed, so
[Windows may warn you](#install) the first time.

**Make it your own.** NimbleBar is meant to be a starting point for your own
taskbar. The hard parts are here and working: standing in for Windows'
taskbar, giving it back after a crash, the tray, window previews and per-app
volume. Fork it, change anything, and take it somewhere I wouldn't.

What "fast" and "lightweight" mean, measured on one PC in December 2026:

- **Memory:** about 13 MB in Task Manager.
- **Processor:** 0.2% of one core in ordinary use, about 1% while other apps'
  windows keep changing.
- **Reveal:** 3 to 6 ms after the pointer touches the edge, peak about 11.
- **Download:** 2.5 MB for the zip, 3.8 MB for the installer.

## What it looks like

### Volume for each app

Rest the pointer on the volume button for a slider for every app that plays
sound, one click to switch between speakers and headphones, and controls for
what's playing.

![NimbleBar along the bottom of a dark desktop, with the pointer on the volume button. The panel above it has a slider for each app, the output devices, and what's playing](docs/images/volume.png)

### Window previews

Rest the pointer on an app for a large picture of each of its windows, with
its title. If the app has buttons of its own for it, such as play and next,
they are under the picture.

![Two large window previews side by side above the bar, each with its title](docs/images/previews.png)

### Custom tray icons

#### Battery levels

Your mouse, phone, headphones and other wireless devices, each with its
level. A device shows when it runs low. Earbuds that report more, such as
AirPods, open to the left one, the right one and the case.

<img src="docs/images/batteries.png" width="640" alt="Three battery levels on the bar: earbuds, a mouse and a phone. A panel above gives the left earbud, the right one and the case">

It reads Bluetooth devices, AirPods (once you turn that on) and Razer
devices, the last without Razer Synapse (one model, the Viper V3 Pro, has
been tested). Anything else can be added with a line in a text file or a
small script: see [your own battery devices](docs/your-own-additions.md#a-battery-device).

#### Smart home quick buttons

One click turns on a light, a fan or a scene. Rest the pointer on a light
for its brightness and colour temperature.

<img src="docs/images/smart-home.png" width="640" alt="Three smart home buttons on the bar: a desk lamp, a ceiling light and a fan. Two sliders above the lamp set its brightness and colour temperature">

It works with **Home Assistant** and **Philips Hue** (paired with the
bridge's button, no account or cloud). The Hue part was written from
Philips' published description of the bridge and has not yet been tried on
a real one. Until you set one up, smart home does nothing at all: no
connection, no timer, nothing on the bar. You can also build NimbleBar with
it switched off for good.

### Any edge of the screen

The bar goes at the bottom, top, left or right, and its panels open from
there. When the bar is full, app buttons and their
icons get smaller, and only then do the last apps move behind a "more" button.
<!-- picture -->Here it is on the left, with the calendar open.<!-- /picture -->

<img src="docs/images/side.png" width="640" alt="The bar down the left edge of the screen, with the calendar open beside the clock">

It stays on screen, where maximised windows stop at it, or hides and comes
up at once when the pointer touches the edge. It keeps out of the way of
full-screen videos and games.

### Live icons

A live icon is a small dial that fills as a number changes, so you can read
it without opening anything. It has one ring or two, up to three letters,
and the colours you pick.

<img src="docs/images/live-icons.png" width="640" alt="A dial with two rings in place of the Claude app's icon: orange is what's used of a limit, grey is how much of its time has gone, red is what was used faster than time is going. Below it, the bar with that icon among the apps">

In this example, the icon shows my Claude usage, read by a Home Assistant
sensor from the [Claude Usage](https://github.com/trickv/hass-claude-usage)
integration.

- **What it can show:** your PC's CPU, memory, graphics card and disk, with
  a switch for each; any Home Assistant sensor; or any number a program or
  script writes to a text file.
- **Where it goes:** on the bar by itself, or in place of an app's icon. The
  app's button then shows the number and still opens the app.

For instructions on setting up live icons, see the
[live icons guide](docs/live-icons.md). To use a picture, letters or an emoji
as an icon instead, see [your own icons](docs/icons.md).

### More it can do

- **Other apps' tray icons:** keep each one on the bar, tuck it into the
  overflow, or hide it even while it runs. Group, resize or dim them, or give
  them your own icon.
- **A Start menu of its own** (optional): one search box over your apps and
  Windows Settings pages, on the Windows key too.
- **Keyboard shortcuts:** Win+1 to 9 for NimbleBar's own buttons (once you
  turn it on), and the bar, its panels and its settings all work without a
  mouse or with a screen reader. See [the keyboard guide](docs/keyboard.md).
- **Bluetooth recovery** (off until you turn it on): when your headphones or
  speaker drop out, NimbleBar pauses what's playing, reconnects them, and
  plays on from about where the sound was lost. This is new, and has not yet
  been tried on a real walk out of range.

### Settings

Click a part of the bar to choose what it shows, or drag it to move it.

![The settings window's Your bar page, with a picture of the bar and each part named](docs/images/settings-home.png)

There are themes, light and dark mode, and settings for the bar's colour,
brightness and height, and the size and dimming of its icons, all at once or
app by app.

### Languages

English, German, Spanish, French, Brazilian Portuguese, Japanese and
Simplified Chinese. NimbleBar speaks the language Windows does, or the one
you choose (settings, **Behaviour**, **Language**); it changes at once.
Dates, and the day a week starts on, follow your region in Windows, like the
clock.

**The translations were made by an AI and no speaker has checked them yet.**
If anything reads oddly or confuses you, please say so: open an issue with
the text and what it should say. These PDFs show every screen with the
English beside it:
[German](https://github.com/SoftFreedom/NimbleBar/releases/download/v1.0.0/NimbleBar-in-German.pdf),
[Spanish](https://github.com/SoftFreedom/NimbleBar/releases/download/v1.0.0/NimbleBar-in-Spanish.pdf),
[French](https://github.com/SoftFreedom/NimbleBar/releases/download/v1.0.0/NimbleBar-in-French.pdf),
[Brazilian Portuguese](https://github.com/SoftFreedom/NimbleBar/releases/download/v1.0.0/NimbleBar-in-Brazilian-Portuguese.pdf),
[Japanese](https://github.com/SoftFreedom/NimbleBar/releases/download/v1.0.0/NimbleBar-in-Japanese.pdf) and
[Simplified Chinese](https://github.com/SoftFreedom/NimbleBar/releases/download/v1.0.0/NimbleBar-in-Simplified-Chinese.pdf).
Or change the line yourself in [`assets/languages`](assets/languages), one
text file per language, and send a pull request. Is your language missing?
Open an issue to ask for it.

## Status

Version 1.0 is the first release. It has been in daily use on one PC since
December 2026, and the installer has been tried on a second.

**Tested on:** Windows 11 Home (Insider build 26300) in English, one 4K
display at 150% scaling (the drawing also at
100, 125, 200 and 250%), mouse and keyboard, with Windows' own taskbar set
to hide automatically.

**Not tested yet:**

- Windows 10. The zip may work; the installer needs Windows 11.
- A touch screen.
- Windows in another language. If the bar comes up on every Alt+Tab, or a
  Bluetooth device's name has extra words, please report it.
- Long use with more than one monitor. Other monitors get a slimmer bar
  (apps, Start, clock); the tray and panels stay on the main one.
- A real Home Assistant behind `https://`.
- Joining a new Wi-Fi network, and unplugging a network cable.
- Updating to a published version from the settings window.

**What it doesn't do yet:**

- Show the unread count some Microsoft Store apps put on their taskbar
  button: Windows keeps those to its own taskbar. Badges and progress that
  apps set the ordinary way do show.
- Pin a folder to File Explorer's jump list, or take one off it.
- Support other languages than those above, or lay itself out from right to
  left. Its log and command-line answers are in English.
- Start a focus session, or join a Wi-Fi network that needs a company
  account. Those open Windows' own pages.

## Install

The [Releases page](https://github.com/SoftFreedom/NimbleBar/releases/latest)
is the only place NimbleBar itself is published: a copy from elsewhere may
have been changed by someone else. It has two downloads with the same files
in them:

- **The installer**, `NimbleBar-<version>-Setup.exe`. It installs for you
  alone, in `%LOCALAPPDATA%\Programs\NimbleBar`, and asks for no
  administrator rights. It adds NimbleBar to the Windows Start menu and to
  Windows' list of installed apps and, if you tick it, starts NimbleBar with
  Windows.
- **The zip**, `NimbleBar-<version>.zip`, which installs nothing. Unzip it
  where you want to keep it, for example in `Documents`: you get one folder,
  `NimbleBar`.

Either way NimbleBar keeps its settings in folders beside its exe, so don't
put it under `Program Files`, where it can't write.

1. Run the installer, or unzip the zip and run `nimblebar.exe` in its folder.
   NimbleBar's bar takes the place of Windows' taskbar.
2. The first time, a welcome asks whether the bar stays on screen, and
   offers **Set it up** (a few short pages, each skippable) or **Quick
   start** (the basics, one click). Either way you can change everything
   later: right-click an empty part of the bar and
   choose **NimbleBar settings**. Its **Your bar** page shows every part the
   bar can have.

The programs are not signed, so expect warnings, in this order. Your browser
may say the download "isn't commonly downloaded". Windows may show **Windows
protected your PC**: choose **More info**, then **Run anyway**. An antivirus
may object to a program that hides the taskbar and can watch the Windows
key; [TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) says what NimbleBar does there
and why. Do this only for a copy from the Releases page or one you built.

To check that your download is the one that was published, compare its
SHA-256 checksum with the `NimbleBar-<version>-SHA256.txt` file on the same
release. In Command Prompt: `certutil -hashfile NimbleBar-<version>.zip SHA256`
(or the installer's name).
The programs need nothing else installed.

The [guides](docs/README.md) cover setting up Home Assistant and Hue, your
own icons, pin sets, and live icons fed by your own programs or scripts.

## Getting Windows' taskbar back

Right-click the bar and choose **Quit NimbleBar**: Windows' taskbar comes
straight back. If NimbleBar crashes or is ended in Task Manager, a small
guardian process (`nimblebar-guard.exe`) puts it back.

If the bar is frozen, press **Ctrl+Shift+Esc** for Task Manager, find
`nimblebar.exe` and choose **End task**. If you still have no taskbar,
right-click **Windows Explorer** there and choose **Restart**.
[TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) has every other case, and what to
do if a setting leaves the bar unusable.

To keep a copy of your setup, or take it to another PC: in settings,
**Advanced**, **Back up** writes your settings, pins and icons to one file,
and **Import a backup** puts them back.

## What it changes on your PC

While it runs, NimbleBar hides Windows' taskbar and takes over the tray
icons; both go back when it quits. It keeps its files in its own folder,
installs no service or driver, and never asks for administrator rights.
[What NimbleBar changes on your PC](docs/what-it-changes.md) lists everything
it does and writes.

## Updating

NimbleBar updates itself when you ask it to. In settings, **Advanced**,
press **Check for updates**, then **Install and restart**. It downloads the
new version from the Releases page, checks it, puts it in place and restarts
the bar. If anything fails, the version you have stays. It works the same
whether you used the installer or the zip.

It can also check once a day, if you turn that on during setup or on the same
page. A button then appears on the bar for a bigger update (1.1 after 1.0).
Smaller ones (1.0.1) show only when you check yourself. Nothing is downloaded
or installed until you click.

If you'd rather do it by hand, run the new installer over the old version. Or
quit NimbleBar and unzip the new version over the old folder.

Your settings are in the `settings` and `data` folders and are kept in every
case. Earlier versions stay on the Releases page. The version you are running
is on the **Advanced** page.

## Uninstalling

With the installer: Windows' **Settings**, **Apps**, **Installed apps**,
**NimbleBar**, **Uninstall**. With the zip: turn off **Start with Windows**
in settings (**Behaviour**), quit NimbleBar and delete the folder.
[More about uninstalling](docs/TROUBLESHOOTING.md#uninstalling).

## Self-build

If you want to change NimbleBar beyond what its settings offer, you can
modify its source code and make it your own. You edit the code, then build
the program from it on your PC. If you only want to use NimbleBar, you don't
need any of this: [install it](#install) instead.

To build it, you need Rust 1.87 or later (stable, from rustup.rs) on 64-bit Windows,
with Microsoft's C++ build tools, which rustup offers to install.

Clone this repository, and in its folder:

```
cargo build --release --locked
```

The two exes are in `target\release`. `cargo build --release
--no-default-features` switches smart home (Home Assistant and Hue) off for
good: no settings page, no connection. Its network code is still compiled
into the exe and is never called. `dev\release.cmd` builds them and
packs a release zip, and `dev\installer.cmd` makes the installer from it. See [DEVELOPING.md](docs/development/DEVELOPING.md) for how the code is
laid out and how to work on it.

## What's next

Most of the time so far went into the bar itself. How the settings are laid
out needs more thought, and suggestions are welcome:
[open an issue](https://github.com/SoftFreedom/NimbleBar/issues) or
[start a discussion](https://github.com/SoftFreedom/NimbleBar/discussions).

After that: more testing on other PCs, with several monitors and with a real
Hue bridge, and translations checked by people who speak the language.

## Contributing

Bug reports are welcome, and so are pull requests that fix something.
Feel free to ask for a feature too, though I may not get to it. You can
also build it yourself, with NimbleBar as the base. NimbleBar is looked
after in spare time, and a fix may take a while.

[CONTRIBUTING.md](CONTRIBUTING.md) has how to build and test, and how to
build in support for a battery device.

## Privacy

No ads, no telemetry, no accounts. NimbleBar connects to nothing unless you
ask it to, in one of two ways:

- **Smart home**, if you set it up: the Home Assistant address and the Hue
  bridge you gave it. Windows looks up the name you typed, as it does for any
  program, and **Find** asks once on your local network where the Hue bridge
  is.
- **Updates**, when you press **Check for updates** or **Install and
  restart**, or once a day if you turn that on: GitHub, where NimbleBar is
  published. GitHub sees your IP address and the name NimbleBar, as it would
  see your browser. Nothing about you or your PC is sent.

**Only an `https://` address is encrypted.** With an `http://` or `ws://`
address the Home Assistant token crosses your network as readable text, and
the Hue key always does. Use those on a home network you trust, and never
with an address on the internet. With `https://`, Windows checks the server's
certificate, and may ask Microsoft or the certificate's issuer about it, as
it does for any program. The token and the key are also kept as plain text
files in NimbleBar's folder. The
[smart home guide](docs/smart-home.md) says what that means.

NimbleBar keeps a log on your PC and never sends it anywhere.
[TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md#reporting-a-problem) lists what is
in it.

## Credits

NimbleBar builds on what these projects worked out and published:

- [ManagedShell](https://github.com/cairoshell/ManagedShell) and
  [RetroBar](https://github.com/dremin/RetroBar): how a program takes over
  the notification area and stands in for Windows' taskbar.
- [EarTrumpet](https://github.com/File-New-Project/EarTrumpet): per-app
  volume and switching the default output.
- [OpenRazer](https://github.com/openrazer/openrazer): how Razer devices
  report their battery.
- [AirPodsDesktop](https://github.com/SpriteOvO/AirPodsDesktop) and
  [OpenPods](https://github.com/adolfintel/OpenPods): what AirPods broadcast.
- [ToothTray](https://github.com/m2jean/ToothTray): connecting Bluetooth
  audio devices.
- [win-nightlight-cli](https://github.com/kvnxiao/win-nightlight-cli) and
  [WinDndToggle](https://github.com/HalZheng/WinDndToggle): how night light
  and do not disturb are switched.
- [Material Design Icons](https://pictogrammers.com/library/mdi/) by
  Pictogrammers: the icon font for smart home buttons and the icon picker.
- Solarized by Ethan Schoonover: one of the themes.

[THIRD-PARTY-NOTICES.md](licenses/THIRD-PARTY-NOTICES.md) has their licences and what
was taken from each.

NimbleBar is an independent project. It is not affiliated with or endorsed
by Microsoft, Apple, Razer, Signify (Philips Hue), the Open Home Foundation
(Home Assistant) or any other company or project whose product it names.

## Licence

NimbleBar. Copyright (C) 2026 SoftFreedom.

This program is free software: you can redistribute it and/or modify it
under the terms of the GNU General Public License as published by the Free
Software Foundation, either version 3 of the License, or (at your option)
any later version.

This program is distributed in the hope that it will be useful, but WITHOUT
ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
more details.

The licence is in [LICENSE](LICENSE). In short: free to use, share and
change, and anyone who shares a changed copy shares its source too.
Third-party parts are listed in
[THIRD-PARTY-NOTICES.md](licenses/THIRD-PARTY-NOTICES.md), with their licence texts
in `licenses/THIRD-PARTY-LICENSES.txt`.
