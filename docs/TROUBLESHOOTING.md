# Troubleshooting and FAQ

Start at the top: the first section gets you a working taskbar back, whatever
state NimbleBar is in.

## My taskbar is gone

NimbleBar hides Windows' own taskbar while it runs and shows it again when it
quits. A small guardian process (`nimblebar-guard.exe`) does that even if
NimbleBar crashes or is ended in Task Manager.

The guardian notices only that NimbleBar has ended. Two cases get past it:

- **NimbleBar is frozen**: still running, but its bar doesn't answer.
- **Both were ended together**, which is what **End process tree** in Task
  Manager does. Use **End task** on `nimblebar.exe` instead.

If neither bar is showing, or NimbleBar's bar is frozen, try these in order.
Each one is enough on its own.

1. **Quit NimbleBar from the Run box.** Press Win+R, type the full path to
   `nimblebar.exe` followed by `--restore-taskbar`, and press Enter:

   ```
   "C:\Users\you\Documents\NimbleBar\nimblebar.exe" --restore-taskbar
   ```

   (The installer puts it in `%LOCALAPPDATA%\Programs\NimbleBar`.)

   It asks NimbleBar to close, ends it after five seconds if it's frozen,
   shows Windows' taskbar again and says so in a small window. If Win+R
   doesn't open, press **Ctrl+Shift+Esc** for Task Manager, choose **Run
   new task** and type the same line there.

2. **End NimbleBar in Task Manager.** Press **Ctrl+Shift+Esc**, find
   `nimblebar.exe`, and choose **End task**. The guardian shows Windows'
   taskbar at once.

3. **Restart Windows Explorer, once NimbleBar is no longer running.** This
   works even if NimbleBar's files are gone. In Task Manager, find **Windows
   Explorer** in the list, right-click it and choose **Restart**. Explorer
   draws a fresh taskbar. Any File Explorer windows you had open close.
   Do step 2 first: while NimbleBar runs, it hides the fresh taskbar again.

4. **Stop everything from Task Manager's Run box.** If Windows Explorer isn't
   in the list, in Task Manager choose **Run new task**, paste this line and
   press Enter:

   ```
   cmd /c taskkill /f /im nimblebar.exe & taskkill /f /im nimblebar-guard.exe & taskkill /f /im explorer.exe & start explorer.exe
   ```

   It stops NimbleBar and its guardian if they're running, then restarts
   Explorer.

5. **Sign out or restart the PC.** Windows' taskbar always comes back on a
   fresh start. If **Start with Windows** is on, NimbleBar starts again too:
   see the next section to keep it from doing that.

### Stop NimbleBar starting with Windows, from outside it

If NimbleBar is broken at every sign-in, switch off its start-up entry
without opening it. Either:

- Task Manager (Ctrl+Shift+Esc), **Startup apps**, right-click **NimbleBar**,
  **Disable**; or
- in Command Prompt:

  ```
  reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v NimbleBar /f
  ```

## I changed a setting and now the bar is unusable

Put the look back to how it started. Colours, sizes, brightness and icon
dimming are reset; pins, Home Assistant, tray placement and every other
setting stay.

- From the bar: right-click an empty part, **NimbleBar settings**,
  **Appearance**, then **Reset appearance to defaults** under **Start
  over** at the bottom.
- If you can't reach the settings window, press Win+R and run:

  ```
  "C:\Users\you\Documents\NimbleBar\nimblebar.exe" --reset-look
  ```

  It closes NimbleBar if it's running, resets the look and starts it again.

Both keep a copy of the old files first, in the `data` folder, with the
date and time in the name, for example `nimblebar.ini.bak-20261220-213005`.
To undo a reset, quit NimbleBar, move the backup to the `settings` folder
and name it `nimblebar.ini` again.

## NimbleBar says it can't read its settings file

`settings\nimblebar.ini` is there, but NimbleBar couldn't read it as text. This
happens when an editor saved it in another encoding (UTF-16, say), or
another program has it open. NimbleBar then runs on its defaults, keeps the
settings window closed and leaves the file exactly as it is, so nothing is
lost.

Open the file in Notepad, choose **Save as**, pick **UTF-8** under
Encoding, save over it, and restart NimbleBar. Or move the file away and
restart to begin again from the defaults; `data\settings-history` holds
earlier versions.

A pin set's file (`settings\pin-sets\<name>.txt`) is treated the same way: if it
can't be read, the bar shows no pins, says so in `nimblebar.log`, and
doesn't save over the file.

## Where NimbleBar keeps things

Everything is in two folders next to `nimblebar.exe`: `settings` is what you
chose, and `data` is what NimbleBar remembers by itself, with the smart home
keys.

To back up your setup, or take it to another copy of NimbleBar, use **Back
up** and **Import a backup** in settings, **Advanced**. The first page of a
new copy has the import too. A backup is one zip file with everything in
`settings` and, from `data`, the smart home keys, the saved and earlier
versions of the settings and the last known values. The keys can be read by
anyone who has the file. Not in it: the log, and anything kept outside these
two folders, such as a program a pin points to or a token file you put
elsewhere. An import replaces what is in `settings`, but for live values
that are already there, and first keeps what you had as
`before-import-<date>.zip` in `data`. That is a backup too: import it to go
back.

To share your setup without the keys, copy the `settings` folder.

The installer puts NimbleBar in `%LOCALAPPDATA%\Programs\NimbleBar`; the
zip is wherever you unzipped it. The only things outside that folder are the
Start with Windows entry in the registry and, if you used the installer, its
Start menu shortcut and its entry in Windows' list of installed apps. So the folder must be one NimbleBar
can write to (not under `Program Files`), and if you move it, turn **Start
with Windows** off first and on again after.

In `settings`:

| File | What it holds |
| --- | --- |
| `nimblebar.ini` | Settings. Safe to edit by hand: save it as UTF-8 text and restart NimbleBar after. |
| `nimblebar-devices.txt` | Battery devices you added, renamed or hid by hand (optional). |
| `nimblebar-tray.txt` | Where each tray icon goes, its dimming and own picture. |
| `nimblebar-app-dims.txt` | Each app's own icon brightness. |
| `pin-sets\` | Your pin sets, one file each: the pinned apps, their order, spacers and dividers. `removed\` keeps sets you removed. |
| `pins\` | Shortcuts NimbleBar made for apps you pinned from the bar. Pin sets point to them. |
| `icons\` | Pictures of your own to use as icons: see [your own icons](icons.md). `chosen\` in it holds copies of pictures you chose from elsewhere. |
| `tray-icons\` | Icons you made in the icon maker. |
| `live-values\` | Text files your own programs write for live icons. |

In `data`:

| File | What it holds |
| --- | --- |
| `nimblebar.log` | What NimbleBar did and any errors. Past 2 MB the oldest lines go; delete it whenever you like. "Reporting a problem" below lists what is in it. |
| `hue-key.txt`, `ha-token.txt` | The keys for your Hue bridge and Home Assistant, if set up. Plain text, not encrypted: whoever can read them can control your lights and your Home Assistant. Don't share, sync or back up this folder to a place others can read. |
| `nimblebar-pin-set.txt` | Which pin set is on the bar. |
| `nimblebar-windows-pins.txt` | The Windows pins it last saw, to follow new ones. |
| `nimblebar-lights.txt`, `nimblebar-airpods.txt` | Last known light and AirPods values. |
| `nimblebar-bt-seen.txt` | The names of Bluetooth audio devices and when each was last used, for the output switcher. |
| `nimblebar-taskbar-was-showing.txt` | There only while NimbleBar has Windows' taskbar set to hide automatically, to put it back to always showing afterwards. |
| `nimblebar-update-check.txt` | When the daily check for a new version last ran, if you turned it on. |
| `settings-history\` | The last 30 versions of `nimblebar.ini`, one kept at each save. |
| `settings-versions\` | Versions of the settings you saved with a name. |
| `shots\` | Pictures made with `nimblebar.exe --shot` (a developer aid). |
| `*.bak-*` | Backups from a reset. Delete them whenever you like. |
| `before-import-*.zip` | What you had before importing a backup, keys included. Delete them whenever you like. |

Beside them, `nimblebar-update\` is there only during an update. It holds
the new version while it is checked and then, in `previous\`, the programs it
replaced, until the new version has started and deletes it. If a new version
doesn't start, quit what is left of it, and move the two programs from
`previous\` back over the new ones.

## Uninstalling

If you used the installer: Windows' **Settings**, **Apps**, **Installed
apps**, **NimbleBar**, **Uninstall**. It quits NimbleBar, gives Windows'
taskbar back, removes the start-up entry, and asks before it deletes your
settings.

If you used the zip:

1. In settings, **Behaviour**, turn off **Start with Windows**.
2. Right-click the bar and choose **Quit NimbleBar**.
3. Delete the folder.

Nothing else is left on the PC. Your Windows pins and taskbar settings were
never changed.

- If you deleted the folder first, **NimbleBar** is still listed under
  Startup apps and points at nothing. Remove it with the `reg delete` line
  under "Stop NimbleBar starting with Windows" above.
- If an app's tray icon is missing after NimbleBar quits, quit that app and
  open it again.
- If you used smart home, the token you made in Home Assistant and the key
  the Hue bridge gave NimbleBar still work until you delete them there.

## Windows or my antivirus warns about NimbleBar

- **"Windows protected your PC"** (SmartScreen) appears for apps that aren't
  signed with a paid certificate or aren't downloaded often yet. Choose
  **More info**, then **Run anyway**. Only do this for a copy from this
  project's Releases page, or one you built yourself.
- **Antivirus flags.** NimbleBar watches the keyboard for the Windows key
  (to open its own Start menu) and for Win+1 to 9, Win+T and Win+B. Watching the keyboard is
  something keyloggers do too, so some scanners are wary of it. NimbleBar
  only looks at the Windows key and what's pressed with it, lets every other
  key through untouched, and stores and sends nothing. The only network
  connections NimbleBar makes are to your own Home Assistant or Hue bridge,
  if you set one up, and to GitHub when you check for updates or turn on the
  daily check. The watcher is installed only once **NimbleBar's own
  Start menu** or **Win+1 to 9, Win+T and Win+B use this bar** is turned on; both are
  off for a new install. To remove it again, turn both off in settings and
  restart NimbleBar (right-click the bar, **Restart NimbleBar**): until the
  restart it stays, letting every key through.
- You can read every line of the source and build it yourself: see
  [DEVELOPING.md](development/DEVELOPING.md).

## The bar pops up during games

NimbleBar is made to stay down while a full-screen game is in front.
Borderless games (a window the size of the screen) are harder to tell from
a big window, so there's a setting: **Behaviour**, **Reveal over borderless games**. Turn it
off and the bar won't reveal over a borderless game when the mouse reaches
its edge of the screen.

## A tray icon is missing

- Apps add their tray icons when they start or when a taskbar appears. A few
  apps started before NimbleBar don't re-add theirs: quit the app and open
  it again.
- The icon may be tucked away. Open the arrow on the bar, or check the
  **Tray icons** page in settings, where every icon NimbleBar has seen is
  listed with where it goes (bar, overflow or hidden). New icons start where
  Windows' own taskbar has them; **Match Windows' taskbar** there puts all of
  them back that way.
- Shift+right-click an icon for NimbleBar's own menu for it.

## A battery isn't showing

- A battery shows only while its level is under **Show below** (**Clock and
  batteries**). The first row is for every device; one can have its own.
  **Always** shows it at any level.
- **Bluetooth devices** show what Windows reports in its own Bluetooth
  settings. If Windows shows no level, NimbleBar can't either.
- **AirPods** are read from what they broadcast nearby, so set **AirPods** to
  **Shown** in that list, and have Bluetooth on. The **case** only broadcasts while
  its lid is open: open it near the PC once and its level stays, greyed when
  it's old.
- **Razer devices** are read from their receiver or cable, without Razer
  Synapse. Any Razer device is asked; only the **Razer Viper V3 Pro** has
  been tested. If yours isn't found, or has an odd name, add a line for it to
  `settings\nimblebar-devices.txt` (see `examples\nimblebar-devices.example.txt`). A device
  that's asleep doesn't answer until you move it.
- **Anything else** can report through a battery script: a small program
  that prints `Name: 42`.
  [Your own battery devices](your-own-additions.md#3-a-battery-script)
  shows how, with an example.
- To keep a device off the bar, or call it something else, use **Battery
  devices** on the settings window's Clock and batteries page.
- **Phone** battery comes from Home Assistant: set its sensor on the Home
  Assistant page.

## My Bluetooth headphones drop out and don't come back

Turn on **Pause and reconnect when Bluetooth headphones drop out** (settings,
**Sound**). When they go, NimbleBar pauses what's playing, asks them to
connect again, and plays on from a little before the sound was lost. It works
with any Bluetooth headphones or speaker.

- **It stays paused** if they were away more than 10 minutes, or you started
  something or chose another output meanwhile.
- **It tries to reconnect** less and less often, for 10 minutes. It can't
  tell headphones that are out of range from ones you switched off or your
  phone took, so it tries those too. Disconnecting them from NimbleBar's own
  Bluetooth panel stops it.
- **With AirPods it knows more**, because they broadcast: it leaves them alone
  in their case, or if they're still close by when they disconnect.
- **It pauses and resumes** apps that show up in Windows' media controls
  (Spotify, browsers, most players). Games and calls aren't touched. Going
  back a little works only in players that allow it.
- **The log says what it did.** Look for lines starting `Bluetooth recovery`.

## Smart home

- **The Smart home page is missing**: in settings, **Behaviour**, under
  Features, turn on **Smart home buttons and light sliders** and save.
- **Hue: Find doesn't see the bridge**: type its address instead. The Hue
  app shows it under Settings, My Hue system, the bridge, or your router's
  list of devices does. The PC and the bridge need to be on the same
  network.
- **Hue: Pair says the button wasn't pressed**: press Pair, then the round
  button on top of the bridge within 30 seconds.
- **Hue: changes made in the Hue app take a minute to show**: the bridge
  doesn't announce changes to other apps, so NimbleBar reads it once a
  minute. Changes made from the bar show at once.
- **A Hue button says the key isn't accepted**: the bridge forgot
  NimbleBar (after a reset, say). Pair again on the Smart home page.
- **Home Assistant buttons stay grey**: check that the address opens Home
  Assistant in your browser, check the token, and look for `Home Assistant:`
  lines in `nimblebar.log`.
- **"Windows doesn't accept the certificate"**, in the log or under Pick: the
  rest of the line says why, and the
  [smart home guide](smart-home.md#if-your-home-assistant-uses-https) says
  what to do about each reason.
- **Hue in general**: the Hue part was written from Philips' description of
  the bridge and has not yet been tried on a real one. If it fails, the log
  lines starting `Hue:` are what to send with a report.

## Other monitors

With **A bar on every monitor** on, each other monitor gets a slimmer bar
with Start, apps and the clock. The tray, volume and Home Assistant panels
stay on the main monitor (the one Windows calls the main display).
**Other monitors show only their own windows** decides whether each bar shows
every app or only those with a window on that monitor.

## Task Manager shows more memory than the README says

The README's figure is the private working set, as Task Manager's
**Memory** column counts it. The working set on the **Details** tab is
larger (about 62 MB on the PC where 13 MB was measured), because it also
counts Windows libraries shared with other programs.

## Windows 10

NimbleBar is made for Windows 11. Windows 10 may work, with simpler icons
(Segoe MDL2 Assets stands in for Windows 11's icon font), but it isn't
tested and isn't a goal. The installer needs Windows 11, so use the zip.
Older versions aren't supported.

## Reporting a problem

1. If the problem is about the bar appearing or hiding, turn on **Log reveal
   and hide timings** (settings, **Advanced**, Troubleshooting) and make it
   happen again.
2. Find `nimblebar.log` in the `data` folder next to `nimblebar.exe`. In settings, **Advanced**,
   **Open the log** also opens it.
3. Open an issue on the project page with what you did, what you expected,
   what happened, your Windows version (Win+R, `winver`), the NimbleBar
   version (the log's `started: build` line has it), and the log.

The log is a plain text file on your PC. NimbleBar never sends it anywhere,
and when it passes 2 MB it drops the oldest lines. Delete it whenever you
like. Each start is a line with the date and time; the other lines give the
seconds since then. Look it over and remove what you'd rather not share
before attaching it. It holds:

- every click on the bar: what was clicked and where on the bar, and when
  the bar showed and hid;
- full paths of programs with tray icons and of NimbleBar's own files,
  which include your Windows user name when they are under `C:\Users`;
- names of apps, of pin sets, and of browser profile folders;
- names of Bluetooth and audio devices, which often carry a person's name;
- names of Wi-Fi networks you connected to, joined, left or forgot through
  the bar, and why joining failed;
- battery levels, including those of AirPods nearby that aren't yours (the
  model and level, nothing that says whose);
- the Hue bridge's address and your Home Assistant's address;
- what the Bluetooth recovery paused and resumed, if you use it.

It never holds a Wi-Fi password, your Home Assistant token or your Hue key. The keyboard
watcher (for the Windows key) writes nothing to it.
