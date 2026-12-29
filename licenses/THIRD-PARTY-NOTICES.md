# Third-party notices

NimbleBar itself is Copyright (C) 2026 SoftFreedom, and is free software
under the GNU General Public License, version 3 or (at your option) any
later version (`LICENSE`). It comes with no warranty.

This file is about the rest: what NimbleBar includes that others made, what
it learned from, and whose names it uses. The full licence texts are in
`THIRD-PARTY-LICENSES.txt`, beside this file.

## What is built into the programs

| Part | Where it is | Licence |
|---|---|---|
| Material Design Icons webfont 7.4.47, by Pictogrammers | Built into `nimblebar.exe`, changed: 272 icons that are other companies' logos and characters are left out | Apache-2.0 (the Pictogrammers Free License) |
| `windows`, `windows-core` and the crates they bring, by Microsoft | Rust crates, in both programs | MIT or Apache-2.0 |
| `serde_json`, `serde_core`, `itoa` | Rust crates | MIT or Apache-2.0 |
| `memchr` | Rust crate | Unlicense or MIT |
| `zmij` | Rust crate | MIT |
| The Rust standard library | In both programs | MIT or Apache-2.0 |

`THIRD-PARTY-LICENSES.txt` lists every crate with its version, where its
source is, and the licence text and copyright line it ships with.

The icon font is not the font as Pictogrammers published it. NimbleBar
leaves out the 259 icons that Pictogrammers themselves mark as deprecated
(the logos of companies, products and projects, which belong to their
owners) and 13 more of the same kind. The other 7,175 icons are unchanged.
`assets/mdi/README.md` in the source says how the font was made and what was
left out. A few marks remain, the Bluetooth and USB symbols among them; they
too belong to their owners.

Windows' own fonts (Segoe UI, Segoe Fluent Icons, Segoe MDL2 Assets) are
used from the installed system and are not included.

## The Solarized palette

The theme "Solarized dark" (`src/palettes.rs`) is built on Solarized by
Ethan Schoonover. Its background, text, accent and green are Solarized's
colours; its border, warning and error colours are not.

> Copyright (c) 2011 Ethan Schoonover
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in
> all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
> THE SOFTWARE.

## Projects the code learned from

None of these is a dependency, and apart from the one function noted
below, NimbleBar's code is its own and not a translation of theirs. It
relies on what these projects worked out and published about Windows and
about devices: the layout of data, the numbers of messages and commands,
tables of model ids. The licences are as each project's repository stated
them in December 2026.

| Project | Licence | What NimbleBar took from it | Where |
|---|---|---|---|
| [ManagedShell](https://github.com/cairoshell/ManagedShell) | Apache-2.0 | The layout of the data tray icons arrive in, the method of taking over the notification area, and how the task list is built from shell hook messages | `src/tray_proto.rs`, `src/win/tray.rs`, `src/win/tasks.rs` |
| [RetroBar](https://github.com/dremin/RetroBar) | Apache-2.0 | That Windows' taskbar can be hidden and shown again by a program that runs beside Explorer | `src/win/native.rs` |
| [EarTrumpet](https://github.com/File-New-Project/EarTrumpet) | MIT, with a clause that excludes three named companies | How Windows' audio sessions behave, and the numbers needed to call `IPolicyConfig` | `src/win/audio.rs` |
| [OpenRazer](https://github.com/openrazer/openrazer) | GPL-2.0-or-later | The layout of Razer's report, its battery and charging commands, and the product and transaction ids | `src/razer.rs`, `src/devices.rs` |
| [AirPodsDesktop](https://github.com/SpriteOvO/AirPodsDesktop) | GPL-3.0-or-later | The layout of the broadcast AirPods and Beats send, and model ids | `src/airpods.rs` |
| [OpenPods](https://github.com/adolfintel/OpenPods) | GPL-3.0-or-later | The same, and the decoder noted below | `src/airpods.rs` |
| [ToothTray](https://github.com/m2jean/ToothTray) | BSD-2-Clause | That a Bluetooth audio device can be connected and disconnected through `KSPROPSETID_BtAudio` | `src/win/bt.rs` |
| [win-nightlight-cli](https://github.com/kvnxiao/win-nightlight-cli) | MIT | The form of the registry value that holds night light's state | `src/night_light.rs` |
| [WinDndToggle](https://github.com/HalZheng/WinDndToggle) | MIT | The ids and the first functions of the interface that switches do not disturb, and the names of its profiles | `src/win/quiet.rs` |

One function is closer to its source than the rest. `parse` in
`src/airpods.rs`, about ten lines that decode AirPods' broadcast, follows
the decoder in OpenPods step by step. OpenPods is Copyright (C) 2019-2022
Federico Dossena and is licensed under the GNU General Public License,
version 3 or any later version, which is also NimbleBar's licence
(`LICENSE`).

## Names

NimbleBar is an independent project. It is not affiliated with, endorsed by
or sponsored by Microsoft, Apple, Razer, Signify (the maker of Philips Hue),
the Open Home Foundation (Home Assistant) or any other company or project
whose product it names. Windows, AirPods, Beats, Razer, Philips Hue, Home
Assistant, Bluetooth and the other product names in these documents are
trademarks of their owners. They are used only to say what NimbleBar works
with.
