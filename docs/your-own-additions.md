# Your own battery devices, menu items and scripts

Some things need no change to NimbleBar's code at all: a battery level for a
device it doesn't read, your own items on the bar's menu, a live icon fed by
a program of yours, and handing your headphones to your phone.

If one of these turns out useful to others, that's a good sign it should
become a proper feature: open an issue.

## A battery device

There are three things to try, from least to most work. Take them in order.

### 1. It may already work

- Anything whose battery Windows shows in Settings > Bluetooth & devices is
  shown already.
- Razer devices on their own USB receiver or cable are asked directly,
  without Razer Synapse, whether or not they're listed. `nimblebar.log` has
  a `battery:` line saying which transaction id a new one answered to.

### 2. A line in the device list

(To rename or hide a device that already shows, use **Batteries** on
the settings window's Clock and batteries page.)

`nimblebar-devices.txt`, in the `settings` folder, adds, renames or hides
devices. [`examples\nimblebar-devices.example.txt`](../examples/nimblebar-devices.example.txt)
shows every kind of line:

```
razer 00C1 1F Razer Viper V3 Pro
hide Xbox Wireless Controller
```

The product id is the four hex digits after `PID_` in Device Manager, the
device, Properties, Details, Hardware Ids. If your Razer device works,
please send its line in an issue, so that it can be built in.

### 3. A battery script

For anything else (another brand's mouse, a game controller, a UPS, a phone
over adb), write a small program in any language that prints one line per
device:

```
Name: 42
Name: 42 charging
Name: 42 always
```

`charging` adds the charging mark, and `always` shows the device whatever
its level. Then add it to `nimblebar.ini`:

```
[battery_scripts]
mouse = powershell -NoProfile -ExecutionPolicy Bypass -File battery-scripts\mymouse.ps1
```

Each line is a command line, run through `cmd /c` with no window, from the
folder with `nimblebar.exe`, at every battery check (about every five
minutes). It has 10 seconds. A script that hangs is stopped with everything
it started, and one that fails costs only its own reading. A program that a
script leaves running when it ends is left alone. The bar is never affected. `battery-scripts\laptop.ps1`, in NimbleBar's folder, is a complete
example (`examples/battery-scripts/` in the source).

Scripts are welcome in `examples/battery-scripts/`: send yours as a pull
request.

When a brand's devices all report the same way, as Razer's do, support for
them can be built in:
[CONTRIBUTING.md](../CONTRIBUTING.md#built-in-support-for-a-new-kind-of-battery-device)
says how.

## Your own menu items

The settings window's Behaviour page adds items to the bar's right-click
menu, each opening a program, file, folder or web address. For a script that
should run without a window, write a command line under `[commands]` in
`nimblebar.ini`:

```
[commands]
command = Lights off | powershell -File C:\Scripts\lights-off.ps1
```

It is stopped if it takes over a minute.

## Live icons from your own programs

Write `name = 42` lines into a `.txt` file in the `settings\live-values`
folder next to `nimblebar.exe`, and a live icon shows them as rings
(`inner=value.name`). For instructions, see
[Live icons](live-icons.md).

## Send to phone

`send_to_phone = <command line>` under `[general]` in `nimblebar.ini` adds
"Send to phone" to a Bluetooth device's right-click menu in the output
switcher: NimbleBar disconnects it, then runs your command with
`NIMBLEBAR_DEVICE_NAME` and `NIMBLEBAR_DEVICE_MAC` set. The Android example,
`phone\send-to-phone.ps1` in NimbleBar's folder (`examples/phone/` in the
source), uses adb and an automation app on the phone.

Read those variables inside a script (`$env:NIMBLEBAR_DEVICE_MAC` in
PowerShell) rather than putting `%NIMBLEBAR_DEVICE_NAME%` on the command
line itself: a script treats the value as text.
