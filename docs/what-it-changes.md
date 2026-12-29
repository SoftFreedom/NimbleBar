# What NimbleBar changes on your PC

## While it runs

- It hides Windows' taskbar and takes over the notification area (the tray
  icons). Both go back when it quits. A few apps don't put their tray icon back until they are restarted.
- If Windows' taskbar is set to always show, NimbleBar turns on Windows'
  **Automatically hide the taskbar** while it runs, so that Windows keeps
  no empty strip for it. It goes back when NimbleBar quits or crashes, or,
  after a power cut, the next time NimbleBar runs and quits.
- `nimblebar-guard.exe` runs beside it, and for 30 seconds after it ends.
- If you turn on **NimbleBar's own Start menu** or **Win+1 to 9** (with Win+T
  and Win+B), it watches the keyboard for the Windows key. Both are off for a
  new install, and then nothing watches the keyboard.
- It presses Windows' own shortcuts for you when you click its Start, Task
  View, notifications, quick settings and language buttons.
- If you set **AirPods** to **Shown** in the list of batteries (**Clock and
  batteries**), it listens for the Bluetooth broadcasts AirPods send, and
  only listens. They are hidden in a new install.
- It starts the apps you click and runs the commands you write into its
  settings. **End task** ends an app without asking.

## After it quits

What stays changed is only what you changed through it: the
default speaker and microphone, apps' volumes, Wi-Fi and Bluetooth on or
off, the Wi-Fi networks you joined or forgot, and night light and do not
disturb.

## What it writes

- Files in its own folder, in `settings` and `data`, and nowhere else, except
  when you install an update: that replaces the programs and documents in
  the folder. [TROUBLESHOOTING.md](TROUBLESHOOTING.md#where-nimblebar-keeps-things)
  lists them.
- One value in the registry, only if you turn on **Start with Windows**:
  `NimbleBar` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
- Windows' own registry value for night light, when you switch that from the
  bar. Do not disturb is switched through Windows, which keeps it.
- A Wi-Fi network you join is saved by Windows, with its password, like one
  joined from Windows' own list. NimbleBar keeps no copy of the password.
- If you used the installer: its shortcut in the Start menu and its entry in
  Windows' list of installed apps, both removed by uninstalling.

## What it never does

It installs no service and no driver, and never asks for administrator
rights. One limit follows from that: while a program running as
administrator is in front, NimbleBar's shortcut buttons and clicks on that
program's tray icon don't get through.
