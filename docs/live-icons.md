# Live icons

A live icon is drawn from numbers that change: a letter in the middle and
up to two rings around it that fill clockwise from the top. It was made for
limits that start again on a clock (inner ring: a short limit, outer ring: a
long one), but any number from 0 to 100 works: a disk filling up, a battery, a
download, a CPU.

Each ring can also show how much of its time has gone, drawn lighter behind
what's used. When you've used less than the time gone (behind pace), the
lighter part shows what's left to use. When you've used more (ahead of
pace), the used part past that mark is drawn a little darker.

## 1. Describe the icon

The easy way is in Settings, **Live icons**:

- **This PC:** turn on CPU, Memory, GPU, GPU memory or Disk space, and each
  gets a dial of its own on the bar.
- **Your live icons:** every icon with how it looks now and its values,
  and a switch to put it on the bar on its own. Click one to open it right
  there: where it shows (on the bar as a dial, and **Use it for an app...**
  to put it in place of an app's icon), what each ring shows (**Choose**
  lists this PC's values, the live-values folder's names and Home
  Assistant sensors), its letters, its own colours, and if you like a look
  of its own (each layer's opacity, brightness and saturation, for this
  icon only). **Add a live icon** makes a new one; **Remove this icon**
  takes one away.

A live icon works two ways. On the bar on its own it's a dial to look at:
clicking it does nothing. In place of an app's icon, the app's button shows
the number and still opens the app.

Everything there is kept as lines under `[live_icons]` in `nimblebar.ini`,
one per icon, which you can also write by hand:

```ini
[live_icons]
work = letter=W color=#2563eb elapsed=#94a3b8 inner=sensor.work_session_usage inner_elapsed=sensor.work_session_elapsed outer=sensor.work_week_usage outer_elapsed=sensor.work_week_elapsed
```

| Key | What it is |
|---|---|
| `letter` | Up to three letters in the middle. Default: the name's first letter. |
| `color` | The rings' and letter's colour, `#RRGGBB`. Required. |
| `elapsed` | The time-gone colour. Default: a lighter `color`. |
| `ahead`, `track`, `letter_color` | Its own colours for used ahead of pace, the empty ring and the letters. Default: the colours set for every live icon in Settings. |
| `look` | Its own look: 15 numbers, each layer's opacity, brightness and saturation (empty ring, time gone, used, ahead of pace, letters). Default: the look set for every live icon. |
| `inner`, `outer` | The value for each ring: 0 to 100 (a percent). At least one. |
| `inner_elapsed`, `outer_elapsed` | Optional: how much of that ring's time has gone, 0 to 100. |
| `bar` | `bar=1` also shows it on the bar on its own, in the Live icons part (see below). |

Restart NimbleBar after adding or changing a line.

## 2. Where the numbers come from

A value is a **name**. Two kinds of name work:

### Home Assistant sensors

A Home Assistant entity, like `sensor.disk_use_percent`, as in the example
above. Set up Home Assistant first ([smart home](smart-home.md)). The
sensor's state must be a number; `%` after it is fine.

### Your PC: `system.` values

NimbleBar reads these itself, every two seconds, once a live icon uses
one: `system.cpu`, `system.ram` (memory in use), `system.gpu` (the graphics
card's 3D use, as Task Manager shows it), `system.gpu_memory` (the graphics
card's own memory in use) and `system.disk` (how full the Windows drive
is). For example, CPU inside and memory outside:

```ini
pc = letter=PC color=#46c46e inner=system.cpu outer=system.ram bar=1
```

Fan speeds and temperatures aren't among them: Windows has no standard way
to read them without the maker's driver or a hardware monitor program. Such
a program, or a script around it, can write them to the live-values folder
below.

### Your own programs and scripts: the `live-values` folder

A name starting with `value.` is read from the **`live-values`** folder
in `settings`, next to `nimblebar.exe` (NimbleBar makes it the first time a live icon uses
it). Put any number of `.txt` files there, each with lines like:

```
cpu = 42
backup = 87.5
```

and use them as `inner=value.cpu` or `outer=value.backup`. Names are not
case-sensitive. Lines starting with `;` or `#` are skipped.

NimbleBar notices the moment a file there changes (Windows tells it; it
never checks on a timer), so whatever writes the file decides how often the
icon updates. That's how to hook up anything: a program you wrote, a
script on a schedule, a game's stats, a web service.

**Example: a number from a web address, every minute (PowerShell).** Save as
`update-values.ps1` next to `nimblebar.exe` and run it at log-on (Task Scheduler, or the Startup
folder):

```powershell
$out = Join-Path $PSScriptRoot 'settings\live-values\my-api.txt'
while ($true) {
    try {
        $r = Invoke-RestMethod 'http://localhost:9000/status'
        "jobs_done = $($r.percentComplete)" | Set-Content $out -Encoding utf8
    } catch { }
    Start-Sleep -Seconds 60
}
```

**Example: from Python.**

```python
from pathlib import Path
Path(r"C:\Path\To\NimbleBar\settings\live-values\render.txt").write_text(f"render = {progress}\n")
```

Write the whole file each time (not line by line), so NimbleBar never reads
half of it. A value that isn't a number (or a missing one) leaves that ring
empty.

## 3. Put it on the bar

- **On its own:** add `bar=1` to its line. It shows in the bar's **Live
  icons** part, left of the tray icons to start with. In Settings, **Your
  bar**, drag that part (or any other) along the picture of the bar, or
  click it and choose where it goes: either edge, or beside another part.
- **In place of an app's icon:** right-click the app's button, **Change
  icon...**, then **Live: work**. For a tray icon, **Shift+right-click**
  it. See [your own icons](icons.md).

## 4. Its look

Settings, **Live icons** page, **How every live icon looks**: a sample icon, and for each
layer (the empty ring, time gone, used, used ahead of pace, the letter) its
opacity, brightness, saturation, and a colour of its own if you want one
(say, red for ahead of pace). They apply to every live icon and show as you
drag.

## Usage limits, as an example

Say a service you use has a daily limit and a monthly one, and Home
Assistant has sensors for each (percent used, and percent of its time
gone). One line gives that app's button its own dial:

```ini
[live_icons]
alex = letter=A color=#2563eb elapsed=#94a3b8 inner=sensor.alex_day_usage inner_elapsed=sensor.alex_day_elapsed outer=sensor.alex_month_usage outer_elapsed=sensor.alex_month_elapsed
```

Without Home Assistant, a script that gets the same numbers can write them
to the `live-values` folder instead. NimbleBar doesn't fetch numbers like
these itself: it doesn't use other apps' sign-ins.

## A new kind of live icon

Rings are the only kind so far. A new kind (bars, a number, a gauge) is a
small addition to `src/live_icon.rs`: a `Kind`, its keys, the names it
reads and how it's drawn. See [CONTRIBUTING.md](../CONTRIBUTING.md).
