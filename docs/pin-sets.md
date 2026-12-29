# Pin sets

What is pinned to the bar is kept apart from the settings, in a **pin set**:
the pinned apps, the order of the app row, and the spacers and dividers in
it. You can keep several sets (one for work, one for games) and switch
between them. One set is on the bar at a time.

Pinning, unpinning and dragging on the bar change the set that is on the bar
as you do them. There is nothing to save.

## In the settings window

**Apps**, then **Pin sets**: **New pin set...** makes one (it starts as a
copy of the set on the bar), and each set's row puts it on the bar or
removes it. A removed set's file is moved to `settings\pin-sets\removed\`, so
it can be brought back by hand.

Once there is more than one set, the bar's right-click menu lists them too.

## From a shortcut or hotkey

```
nimblebar.exe --pin-set Games
```

asks the running NimbleBar to put the set named `Games` on the bar. Any
program that can run a command line (a hotkey tool, a macro key) can switch
sets this way.

## The files

Each set is one text file, `settings\pin-sets\<name>.txt`, in the folder
with `nimblebar.exe`. `data\nimblebar-pin-set.txt` holds the name of the set
that is on the bar.

A set's file is the app row, top to bottom as the bar reads left to right:

```
pin = C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Firefox.lnk
pin = shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App
divider:1
pin = pins\scrcpy.lnk | C:\Tools\scrcpy\scrcpy.exe
app:notepad.exe
```

| Line | What it is |
|---|---|
| `pin = <what>` | A pinned app: a shortcut (`.lnk`), a program (`.exe`), or `shell:AppsFolder\<app id>` for a Store app. A path like `pins\App.lnk` starts from the `settings` folder. |
| `pin = <what> \| <exe>` | A pin that starts a launcher, which then runs the real app. The part after `\|` names the app's exe, so the app's windows go on the pin instead of on a second button. |
| `divider:N`, `spacer:N` | A line or a gap in the row. `N` tells them apart. |
| `app:<key>` | Where an app that isn't pinned goes while it runs. NimbleBar writes these. |

Lines starting with `;` or `#` are skipped.

A shortcut's app id decides which windows it stands for. That is how one
shortcut can pin one browser profile: **Pin to taskbar** on a window's
right-click menu writes such a shortcut into the `pins` folder. A bare
`.exe` can't tell browser profiles apart.

**Edit a set's file only while another set is on the bar, or while NimbleBar
isn't running.** The running bar holds its set in memory and writes the file
again on every change, so an edit to that file is lost.
