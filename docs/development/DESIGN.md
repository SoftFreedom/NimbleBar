# Design

How NimbleBar's parts work, and why they are built that way. Read
[DEVELOPING.md](DEVELOPING.md) first for where each file is; this page
explains the parts that are hard to work out from the code alone. Each
section names the files it is about.

## Aims

Four aims shape most of what follows: little memory, nothing to do while
idle, a bar that shows and hides at once, and nobody left without a
taskbar. [CONTRIBUTING.md](../../CONTRIBUTING.md) has the rules a change
keeps to.

## Standing in for Windows' taskbar

`src/win/native.rs`, `src/win/guard.rs`, `src/bin/nimblebar-guard.rs`

**Windows' taskbar is hidden, and Explorer keeps running.** That keeps the
Windows Start menu, Win+X, notifications and the desktop working, and it
means a broken NimbleBar can always be undone by showing the taskbar again.
NimbleBar does not replace the Windows shell.

**A second program, the guardian, gives the taskbar back.** A hidden
taskbar would stay hidden if NimbleBar were killed. So
`nimblebar-guard.exe` waits on NimbleBar's process and shows the taskbar
when that process ends, for any reason. It is one blocking wait and uses no
processor time until then. NimbleBar hides the taskbar only once the
guardian has signalled that it is watching. If the guardian ends first,
NimbleBar notices and shows the taskbar itself.

**The guardian stays for 30 seconds.** Explorer can hide its taskbar again
shortly after it has been shown (seen on a quit with the Windows Start menu
open). So after NimbleBar ends, the guardian listens for 30 seconds for
Explorer hiding the taskbar and shows it again. It stops at once if a new
NimbleBar starts, which hides the taskbar on purpose.

**NimbleBar's current folder is the user's profile folder.** Every program
started from the bar inherits the bar's current folder and keeps it open,
which would stop the user moving or deleting the folder NimbleBar is in.
NimbleBar finds its own files from where its exe is, never from the current
folder.

## Showing, hiding and the bar's space

`src/autohide.rs`, `src/edge.rs`, `src/win/space.rs`

**One module knows which edge the bar is on** (`src/edge.rs`). Everything
else works along the bar and across it, and asks that module for the
rectangle: where the bar and its trigger lie, where a panel opens, which way
the pointer left. Code written for a bar at the bottom works at every edge
through its "inner" coordinates, measured from the side the panels open on.
Windows' own hidden taskbar stays at its own edge; the two don't need to
match.

**Hiding is NimbleBar's own, driven by events.** An invisible window one
pixel deep along the bar's edge of the screen reveals the bar when the
pointer touches it, and the bar hides when the pointer leaves it. Every change happens in
the handler of the event that caused it; nothing runs in between. Windows'
own auto-hide has a delay and a slide that can't be changed. A mouse hook
or raw mouse input would put NimbleBar in the path of every mouse movement
in every program, so neither is used.

**A bar that stays on screen reserves its strip as an app bar**
(`SHAppBarMessage`), so maximised windows stop at it. It gives way to a
program that fills its monitor.

**Windows' taskbar is set to hide automatically while NimbleBar runs.**
Windows keeps space free for its own taskbar while that taskbar is set to
always show, even when it is hidden. If the setting was off, a file in
`data` (`nimblebar-taskbar-was-showing.txt`) records that until it has been
put back: by NimbleBar as it quits, by the guardian after a crash, or the next
time NimbleBar runs.

**Full-screen and borderless programs.** Over an exclusive full-screen
program the bar never shows. Over a borderless game (a window the size of
the screen) it can still be revealed, because that is hard to tell from any
other large window; the setting `reveal_over_borderless` turns that off.
Windows says which of the two is in front.

**A press on the bar closes Windows' Start menu** (`leave_start`). Windows'
own taskbar takes the focus when it's clicked, and Start closes because of
that. NimbleBar's bar never takes it, and while Start is in front Windows
lets no other program bring a window forward. So the press sends the Windows
key, which closes Start, and the click is carried out once Start has gone, or
after half a second. It only ever brings an app forward: the app that was in
front before Start isn't minimised.

## Drawing

`src/win/surface.rs`, `src/win/paint.rs`, `src/win/icons.rs`

**The bar is drawn with GDI into a bitmap in memory**, then copied to the
window. It needs flat fills, icons and text, and is redrawn only when
something changes, so this is enough and holds almost no memory. The bar
and its panels are ordinary opaque windows: a layered window lets clicks
fall through every pixel whose alpha is zero.

**Only what is on screen is drawn.** Other programs change their titles and
tray icons all day. While the bar is hidden those changes only mark it out
of date, and it is drawn as it comes up. A window's new title is not a
change at all, since the bar shows no titles.

**An icon is scaled once.** Scaled icons are kept until the icon itself
changes, and icons are compared by their picture, not their handle. An icon
the bar owns is freed through `icons::destroy`, because Windows can give a
freed handle to the next icon made.

**Each part of the bar is placed at an edge or beside another part**
(`src/placement.rs`), never at a measured position, so parts can't overlap
as things come and go.

**App buttons get smaller first, then go behind a "more" button**
(`placement::app_fit`, `src/overflow.rs`). The room around the icons goes
first, then the icons shrink, down to the 16 pixels of Windows' own small
ones. After that the last ones in the row go, and one place on the bar is
kept for the app used last among those, so the app in front is always
visible. That app keeps the place until another one from behind the button is
used: giving it up as soon as the focus moved would shift the row at every
switch between windows. The panel behind the button shows window previews
inside itself, beyond the apps, so that the apps stay under the pointer. The
other monitors' bars use the same panel.

**A bar at a side of the screen has the same parts**, one under the other,
from the same layout: left becomes top. Three things have a form of their
own. Start is always first. The sliders stand upright, with the high end at
the top. The clock is stacked (`src/win/clock_stack.rs`): the time, AM or PM,
and the date, which breaks at its separators, because the date formats of
many regions are wider than the bar. A line that is still too wide is drawn
smaller, never cut off. Its sizes are worked out for the widest time of day,
so they don't change with the hour.

## Apps and pins

`src/identity.rs`, `src/win/tasks.rs`, `src/pin_sets.rs`, `src/win/sets.rs`

**An app is its app id.** Windows gives each window an AppUserModelID.
Browsers give each profile its own, so one exe can be several apps. A pin
made from a shortcut with an id owns only the windows with that id; a pin
that is a bare exe can't tell profiles apart. Pinning a window that says
how to start another like it writes a shortcut with the id, the command and
the icon into the `pins` folder, as Windows' own taskbar does.

**A window's own icon comes before its host program's.** An app that sets
its own app id but has no Start menu entry (a script running under an
interpreter, say) has no icon registered for that id. Its window's icon is
used before the icon of the program that hosts it.

**What is pinned is kept apart from the settings, in pin sets.** Settings
say how the bar looks and behaves. A pin set says what is on the app row:
the pins, their order, the spacers and dividers. Each set is one text file.
Pinning, unpinning and dragging change the set on the bar as they happen,
so a saved version of the settings never changes what is pinned.
[docs/pin-sets.md](../pin-sets.md) has the file format.

**An app's name is the one Windows lists it under** (`src/win/shell_names.rs`),
looked up by its id in the shell's Apps folder, on the shell worker, and
kept while NimbleBar runs. The name in the program file is often one no one
knows the app by.

**Panels open as the pointer reaches their button** (`hover_panel` in
`src/win/app.rs`), with no wait, or with a click if `panels_on_hover` is off.
A click on a button whose panel the pointer has just opened leaves it open:
closing it would undo what the click was for, and the next movement would
open it again. From the keyboard the same press closes it.

**A name shows on hover only where nothing else says it**
(`src/win/tip.rs`): an app without a preview, and tray icons, with their own
text. The window is made when a name shows and destroyed when it goes. The
one timer runs once, while the pointer rests.

## Badges, progress and an app's own buttons

`src/progress.rs`, `src/thumb_buttons.rs`, `src/win/taskband.rs`,
`src/win/thumb_bar.rs`

**Apps speak to the taskbar they find.** `ITaskbarList3` runs inside the
app. It finds the front window of class `Shell_TrayWnd`, reads that window's
`TaskbandHWND` property and sends plain window messages to the window named
there. NimbleBar's tray window is the front one, so it carries the property
too, and names a window of NimbleBar's that takes the messages. Without the
property every such call in every app fails.

**What arrives is passed on to Explorer**, so its taskbar is right when it
comes back. Three things aren't: the badge's description, a button's
tooltip and the buttons under a preview are in memory the app shares with
the receiving window's process alone.

**An app picks its taskbar once**, when it makes the object. So NimbleBar
sends open windows `TaskbarButtonCreated` when it takes over and when it
leaves, the message at which apps are meant to start again. An app that
ignores it keeps talking to the taskbar it found first until it restarts.

**The buttons under a preview come as shared memory.** The message holds a
global atom that stands for memory shared with NimbleBar alone, and the app
frees it as soon as the message has been handled. So it is copied at once: a
list of buttons, or an image list as `ImageList_Write` writes it. Any number
that isn't an atom is refused first, since `SHLockShared` takes it for an
address and crashes. An app's icons are copied too, as it may destroy its
own. What comes is kept while the window exists, and a preview gets room for
buttons only if one of its windows has some.

**A press goes back as Windows' taskbar sends it**: `WM_COMMAND` with
`THBN_CLICKED` and the button's number, posted to the app's window. An app
that runs as administrator may not receive it.

**Nothing moves by itself.** Progress of unknown length is a still piece in
the middle of the line, since an animation would need a timer.

## Jump lists

`src/jump_list.rs`, `src/win/jumps.rs`

**They are read from the files Windows keeps them in.** The documented
interfaces only let an app write its own list. The files are in
`%APPDATA%\Microsoft\Windows\Recent`, named after a checksum of the app's id:
`CustomDestinations` has the app's own sections and tasks,
`AutomaticDestinations` the files opened with it and which are pinned. Their
form isn't documented. Every length in them is checked, and a file that
isn't as expected gives no list; the rest of the menu is unaffected.
NimbleBar only reads them.

**Windows makes the changes.** To remove a file there is a documented
interface, `IApplicationDestinations`. It takes a pinned file off as well, so
a pinned one can only be unpinned. Pinning has an interface that isn't
documented, `IAutomaticDestinationList`, and three things keep it from doing
harm:

- It is asked for by the id of its present form. Windows has given it a new
  id when its form changed, and without this one there is no **Pin**.
- The call is made in a process of its own, `nimblebar.exe --jump-list`,
  which is stopped after five seconds. If it crashes, the bar doesn't.
- That process first has the interface say what is pinned. Unless that
  agrees with the file, it changes nothing. It reads the file again
  afterwards, and a difference it didn't ask for goes to the log.

File Explorer's list is left alone: its pinned folders are also those in the
side pane of its windows.

**A row's own menu opens after the first has closed.** Windows reports a
right-click on a row only if the right button doesn't choose rows, so a menu
with files in it is opened that way. The menu key does the same through a
message filter on NimbleBar's own thread, there only while that menu is up.

**The menu never waits for the disk.** The shell worker reads the list when
the menu is asked for, and the menu opens when it arrives, or without it
after a fifth of a second. Nothing is kept between menus.

**A file's row is named from its path alone**, without looking at the file,
which could be on a network drive that's away. If showing recent files is
turned off in Windows, there are none here either.

## Tray

`src/tray_proto.rs`, `src/tray_layout.rs`, `src/win/tray.rs`

**NimbleBar receives tray icons by owning a window of class
`Shell_TrayWnd`.** Windows delivers tray icons, in `WM_COPYDATA` messages,
to the first window of that class it finds. NimbleBar registers the class,
keeps its window above Explorer's so it is found first, and broadcasts
`TaskbarCreated` so that running apps add their icons again. Every message
is also passed on to Explorer, so Explorer's own record stays complete and
the tray can be handed back when NimbleBar ends. App bar messages from
other programs arrive at the same window and are passed to Explorer too.

**An icon's place is saved by the program that owns it and the icon's id**,
since window handles change at every start. A right-click goes to the app,
as on Windows' taskbar. NimbleBar's own choices for an icon are on
Shift+right-click and in the settings window.

**One copy among several of the same app is told apart by what stays the
same when it restarts**: the app id its windows carry, or else how it was
started. If nothing differs, an icon chosen for one copy goes on every
copy.

**An icon not seen before starts where Windows has it**
(`src/windows_tray.rs`): on the bar if Windows' taskbar shows it, otherwise
behind the arrow, which is also where Windows puts new ones. Windows' list
is in the registry (`Control Panel\NotifyIconSettings`), by program and
number or by GUID. It is read when an unknown icon arrives, and when
**Match Windows' taskbar** is pressed in the settings. After that, the place
is NimbleBar's own.

**The arrow is there only while it has something behind it**, while an icon
is dragged, to have somewhere to drop it, and while its panel is open.

**An icon whose owner window is gone is taken out** when another icon
arrives and on the clock's tick, so an app that quit or crashed without
deleting its icon leaves it for a minute at most. Windows' own tray does
this when the pointer passes over the icon.

## Sound

`src/win/audio.rs`, `src/win/media.rs`

Volume, the list of apps playing and the default device come from Core
Audio, on a worker thread that owns every COM object. Changes arrive as
events, so the mark on an app that is playing sound costs nothing while
idle.

Windows gives sound levels only when asked. The volume panel's meters are
read about thirty times a second, and only while that panel is open. Its
list leaves out programs in Windows' `SystemApps` folder, which open a sound
stream but aren't apps, and the ones hidden with a right-click.

Choosing an output device also makes the same physical device's microphone
the default, when it has one.

## Batteries

`src/battery.rs`, `src/razer.rs`, `src/airpods.rs`, `src/win/battery.rs`,
`src/win/airpods.rs`

One worker scans every five minutes, on the clock's tick. Nothing in it
runs on the UI thread and it adds no timer.

- **Bluetooth devices** show the level Windows reports for them.
- **Razer devices** often report their battery only to Razer's own
  software. NimbleBar sends the receiver the two read requests that
  OpenRazer documents, during the scan.
- **AirPods and Beats** broadcast their levels over Bluetooth. NimbleBar
  only listens, with a filter so that other devices never wake it. The bar
  shows the lower of the two. The case broadcasts only while open, so its
  last level is kept with its time.
  Other people's AirPods are left out by signal strength, since their
  addresses change.
- **A phone** comes from Home Assistant, as one more value on the
  connection the bar already holds. It is greyed while the phone is away or
  the connection is down, because it is then an old level.

**Bluetooth headphones that drop out** (`src/rescue.rs`,
`src/win/rescue.rs`) are paused, reconnected and resumed, when the setting is
on. It watches whichever Bluetooth output is the default. Windows doesn't say
why a device went, so any that goes is taken to be out of range and asked
back at growing intervals for ten minutes. AirPods broadcast, which tells
more: a drop counts as a walk only if their broadcasts faded first, and ones
in their case or still close by are left alone. What was playing is resumed
only within ten minutes, only if nothing was touched meanwhile, and from
where the sound was lost. The worker for it exists only while the setting is
on, and listens for broadcasts only once AirPods are the output.

## Network

`src/net.rs`, `src/win/net.rs`, `src/wifi.rs`, `src/win/wifi.rs`,
`src/win/wifi_panel.rs`

**What the PC is online through.** Windows calls when an adapter, a route or
the internet's reach changes. A worker then reads all three, and the bar
hears of it only when the answer is new. The adapter with the cheapest route
out is the one shown; virtual adapters without a route are left out. Whether
the internet answers is Windows' own finding: NimbleBar tests nothing
itself.

**Joining a Wi-Fi network** means giving Windows a profile for it, which
Windows encrypts and keeps. The profile is new or nothing: it never replaces
one that is there, and if the connection fails it is deleted again. The
profile of an open network or a WEP one doesn't connect by itself later:
neither can prove it is the same network. Networks that are open or take only
a password are joined here (WEP, WPA, WPA2, WPA3); every other kind opens
Windows' list. WEP, WPA and anything encrypting with TKIP are marked "Weak
security". Windows can't tell a wrong WEP password: the network is joined and
nothing comes through.

**The password** is typed into a box NimbleBar draws, not a Windows text
control, which would leave copies in memory nobody can reach. It is kept in
one block of fixed size, goes from there into the profile's text, and both
are overwritten when they are let go. The box draws dots only, and there is
no button to show it.

**Why it failed** comes from Windows' reason codes. WPA2 says little more
than that the key exchange stopped, and WPA3 not even that, so the panel
says "check the password" where it can't be sure.

## Night light and do not disturb

`src/night_light.rs`, `src/win/quiet.rs`

Microsoft documents no way to switch either. Both are done in a way that
changes nothing when Windows isn't exactly as expected, and then opens
Windows' page.

- **Night light** is a registry value that Windows watches. Every byte of it
  must be one NimbleBar knows, and writing back what was read must give the
  same bytes. Then only the state and its two times change. The value is
  read once more just before it is written, in case Windows changed it.
- **Do not disturb** is read through a documented interface. It is switched
  through the service behind Windows' own switch, asked for by its exact
  interface id, so a Windows with another version of it answers with an
  error and not a wrong call. If Windows is quiet because of a rule (a game,
  a set time) and not the switch, nothing is changed.

The worker for the two exists only while a button or the Quick settings
panel shows them. It waits for Windows to report a change.

## Smart home

`src/ha.rs`, `src/ha_client.rs`, `src/ws.rs`, `src/win/wss.rs`,
`src/net_error.rs`, `src/hue.rs`, `src/hue_client.rs`, `src/smart.rs`

**Home Assistant is one websocket with a subscription.** Changes arrive as
they happen and nothing runs between them.

**`ws://` is NimbleBar's own client, `wss://` is Windows'.** Both need the
same thing: one thread waiting for a message while another sends. For
`ws://` that is a small client over a socket. For `wss://` it is WinHTTP's
websocket, so there is no TLS library to carry and keep current, and
certificates are checked against Windows' own store. `ws.rs` puts both
behind one reader and one writer.

WinHTTP allows a send during a receive, but a synchronous handle must not be
closed under a waiting call. So the handle is asynchronous, and the reader
waits on a condition variable for Windows' callback. What Windows reads and
writes is kept until its last callback for the handle. Its keep-alive
packets, every 30 seconds by default, are turned off. WinHTTP has no way to
send a websocket ping, so there the ping on the clock's tick is Home
Assistant's own `ping` message.

**A certificate Windows refuses is refused**, with the reason in words
(`src/net_error.rs`), and no setting changes that. Redirects aren't followed,
so the token goes only to the address that was typed. `winhttp.dll` is
loaded at its first use (`build.rs`), so a bar without an encrypted
connection doesn't carry it.

**A lost connection is tried again, a refused token isn't.** The wait
between tries grows to half a minute. A token Home Assistant doesn't take
won't be taken the next time either, and Home Assistant can block an address
that keeps trying, so the next try is NimbleBar's next start. A server that
accepts the connection and then says nothing is given up after 20 seconds.

**Closing is what ends a read that waits.** For `ws://` that takes two steps:
the socket is shut down, which fails later reads, and the read under way is
cancelled with `CancelIoEx`. Windows would otherwise let it wait until the
other side answers.

**Home Assistant and Philips Hue sit behind one handle.** Hue lights, rooms
and scenes appear to the rest of the bar as Home Assistant-style entities
whose names start with `hue.`, so buttons, sliders and panels work for
both. Another system can be added the same way: a client that takes the
same calls, and an entity prefix.

**Hue uses the bridge's local interface over plain HTTP**, which needs no
encryption library. That interface sends no events, so the bridge is read
once a minute on the clock's tick. Pairing is the button on the bridge.

The Hue connection is not encrypted, nor is Home Assistant's over `ws://`;
[docs/smart-home.md](../smart-home.md) says what that means for the user. For a new install smart home is off,
and nothing in it runs.

## Keyboard and screen readers

`src/parts.rs`, `src/win/parts.rs`, `src/win/flyout/parts.rs`,
`src/win/keys.rs`, `src/win/secondary.rs`, `src/win/uia.rs`,
`src/win/settings/access.rs`, `src/win/winkey.rs`

**One description serves the keyboard and screen readers.** NimbleBar draws
its windows itself, so Windows knows nothing of what is in them. Each window
can list its parts: a name, what kind of thing it is, its state and its
place. The list is made when it is needed, from the same layout the drawing
and the mouse use, and a part does what a click on it does. So the three
can't disagree about where a thing is or what it is for.

**The bar has the keyboard only when it is given it**, by Win+T, Win+B or
`nimblebar.exe --keyboard`. A hidden bar comes up and stays. Escape gives the
keyboard back to the window that was in front, and any other window that
comes to the front ends it too. Arrows follow what is seen, so they run down
a bar at the side of the screen, and an arrow away from the edge goes into an
open panel.

**Alt+Shift and an arrow move things**, the keys Windows' own taskbar uses.
An app button, a divider, a spacer or a tray icon goes one place along the
main bar, or among the icons behind the tray's arrow. It goes through the
same functions as a drop with the mouse, so the order is saved the same way
and the setting that locks dragging locks this too. One step differs from a
drop: a tray icon goes past a whole group at once, because the group's icons
stay together, and a divider stops before the end of a row with apps behind
the "more" button, where it would no longer show. The arrows stop on dividers
and spacers so that they can be moved, and removed from their menu.

A screen reader isn't told of a move by the focus, which stays on the same
part. The new place ("Place 2 of 6") is sent as a UI Automation
notification.

**F6 goes to the next monitor's bar and Shift+F6 back**, as F6 goes between
the areas of a window elsewhere in Windows. The keys land on the same app or
button if that bar has it, else on its first. A bar held down by a program in
full screen is gone past. There the keys do what the mouse can do on that
bar, so only the apps have a menu, and nothing is moved. Win+T, Win+B and
`--keyboard` always go to the main bar.

Only the bar with the keys is held up. The one they left is let go after the
next one has the keyboard: a window that hides while it has the keyboard
makes Windows pick another program's window to give it to.

**Alt let go asks a window for its menu** (`SC_KEYMENU`), and Windows then
waits for that menu's keys. The bars and panels have no menu, so they refuse
it. Otherwise the key after Alt+Shift+arrow could be lost.

**Win+T and Win+B need the keyboard hook.** Explorer holds both, so
`RegisterHotKey` is refused, and Explorer would give the keyboard to the
taskbar that is hidden. They are a part of the setting for Win+1 to 9, so
that the hook runs for nobody who hasn't asked for it.

**Screen readers are answered through UI Automation**, and only once one
asks (`WM_GETOBJECT`). Until then no provider exists and Windows' library for
it isn't loaded. A question can arrive while NimbleBar is in the middle of
something. It is then answered from what was last known, or refused, and
never waits. What a screen reader asks to be done is posted, for the same
reason.

**A password never leaves its box.** The part for it says that it is a
password, and has no value to read.

**Menus are Windows' menus with rows NimbleBar draws**, so Windows handles
their keys. A row begins with an `MSAAMENUINFO`, from which Windows reads its
name, and first letters are matched in `WM_MENUCHAR`.

**A Windows contrast theme replaces NimbleBar's.** Its colours are used as
they are, without the bar colour, brightness and dimming from the settings.
The chosen row of a menu or of Start has the theme's own colours for that.

**One low-level keyboard hook, for the Windows key.** Windows has no event
for "the Windows key was pressed alone", so opening NimbleBar's own Start
menu with it needs a hook. The same hook serves Win+1 to 9, which must
follow NimbleBar's order of buttons, not the hidden taskbar's, and Win+T and
Win+B.

It runs on its own thread, looks only at the Windows keys and what is
pressed with them, and lets everything else through untouched. It is
installed only when one of the two settings is on. It is the only input
hook in the program.

A hook isn't told of every release: the lock screen, for one, sees it
instead. So a Windows key that seems to be down is checked with
`GetAsyncKeyState` before a key is taken as pressed with it. Otherwise a
plain digit typed after unlocking would be swallowed.

## Settings

`src/config.rs`, `src/win/settings.rs`, `src/win/settings/`, `src/versions.rs`, `src/backup.rs`,
`src/win/backup.rs`

**The settings window is drawn by NimbleBar itself**, with the bar's own
drawing code, and Windows' edit boxes only where text is typed. Windows'
standard controls can't be made to follow a dark theme throughout, and a
web view would add a second way of building interfaces and far more memory
than the bar itself uses.

**The window writes the same `nimblebar.ini` a person can edit.** A pasted
Home Assistant token goes straight to its own file and is never shown again
or logged. Each save keeps the file as it was, in
`data\settings-history`.

**Two folders beside the exe hold every file.** `settings` is what the user
chose and may edit or copy; `data` is what NimbleBar remembers by itself.
The token and the Hue key are in `data`, so that `settings` can be shared
without them. Paths in the settings that aren't whole start from `settings`;
command lines run from the folder with the exe. `settings_dir` and
`data_dir` in `src/win/util.rs` are the only places that name them.

**An import happens between two runs.** The bar holds its pins, tray layout
and settings in memory and writes them as they change, so files put under a
running one would be overwritten. Settings checks the chosen backup, asks,
and restarts with `--import`; the new process waits for the old one to go
and puts the files in place before it reads any. It first writes a backup of
what is there, and after an error half-way it puts that back. A backup is a
plain zip, unpacked by the updater's own reader with the same checks on
names, and only the files on the list in `src/backup.rs` are taken from it.
The last-seen Windows pins stay this PC's own: with another PC's list, every
difference would look like something pinned or unpinned just now.

## Languages

`src/lang.rs`, `src/lang_file.rs`, `build.rs`, `assets/languages/`,
`src/win/locale.rs`

**The English text is the key.** It stays where it is used, so the code reads
as before, and a text without a translation shows in English. `build.rs`
finds the marked texts and makes one block of text per language, with a table
of where each begins. The blocks are constant data in the exe: Windows loads
only the pages that are looked at, so the languages not in use take room in
the file and none in memory, and no file is needed beside the exe.

**The language changes without a restart.** Texts are looked up as they are
drawn. A change makes the fonts again, since Japanese and Chinese have one of
their own, and lays everything out afresh.

**Reasons for a failure are kept twice,** in English for the log and in the
user's language for the window, so that a log can be read by whoever helps.

**Dates follow the region, not the language.** The clock takes its form from
Windows' region, as Windows' own clock does, and the calendar under it takes
the month's and days' names and the first day of the week from the same
place. Someone who reads English in Germany has a German clock and a week
that starts on Monday. Where a region counts other months (Hijri, Hebrew,
Persian), the names come from the language in use, since the panel shows
the Gregorian month.

**Alt+Tab and Task View are windows of one class,** told apart by their
title, which is in Windows' language. NimbleBar reads that title from the
same file Explorer does (`twinui.pcshell.dll`), and takes a window that comes
to the front with Alt held for Alt+Tab as well. The numbers of the texts in
that file aren't documented.

## Installing and updating

`src/update.rs`, `src/zip.rs`, `src/win/update.rs`, `src/win/winhttp.rs`,
`src/win/setup.rs`, `dev/installer.iss`

**The updater asks for nothing by itself.** `look` and `fetch` are the
settings window's two buttons. `daily` is called on the clock's tick: it does
nothing unless the automatic check is on, looks at most once a day, and only
puts a button on the bar, and only when the first or second number of the
version went up: small releases can be frequent without disturbing anyone.
How far an update has come is kept in
`win/update.rs` and not in the window, which may be closed meanwhile. The
restart into a new version saves the settings window first, since a restart
closes it, and a restart that can't start the new process leaves the bar.

**Everything is checked before anything is replaced.** The zip and its list
of checksums come from the project's releases on GitHub, over HTTPS, and
from no other address. The zip must match its checksum, every name in it must
stay inside NimbleBar's folder, and both programs must match checksums of
their own. Then the new `nimblebar.exe` is started once with `--self-check`,
which answers whether it is the version expected and leaves: that finds a
program Windows or an antivirus won't run. The checksums come from the same
place as the zip, so they catch a damaged download, not a release made by
someone who has taken over the project's account.

**The programs are swapped while they run.** Windows doesn't let a running
program be overwritten, but it can be renamed. The old pair moves to
`nimblebar-update\previous` and the new pair takes its names; if any rename
fails, all are undone. After the restart, the new version deletes the old
pair (`finish`), but first puts back a program that is missing beside it:
an update cut short may have left the only copy there. Documents are replaced, example scripts are only added,
since the user may have changed them, and nothing in `settings` and `data` is
replaced.

**The installer holds the zip's files and nothing else.** It installs for
one user in a folder NimbleBar can write to, so the same update works for
both downloads. Before it replaces or removes the programs it runs
`nimblebar.exe --close-for-setup`, which quits the NimbleBar of that folder,
shows Windows' taskbar and ends the guardian, whose file would otherwise be
in use for another 30 seconds.

It installs only into a folder that is new, empty or already NimbleBar's.
Uninstalling deletes `docs` and `licenses` whole, since an update may have
added files the installer never knew of, so neither may be somebody else's.
Settings, and the scripts a user may have edited, stay unless the user says
to delete them.

## Live icons

`src/live_icon.rs`, `src/win/live_icon.rs`, `src/win/values.rs`,
`src/win/sysmon.rs`

A live icon is drawn from numbers that change. Its values come from three
places:

- **Home Assistant**, over the connection that already exists. This works
  with the smart home buttons turned off.
- **The `live-values` folder.** Any program that can write a text file can
  feed a live icon with `name = 42` lines. NimbleBar waits for Windows to
  say the folder changed. It does not fetch web addresses or run commands
  on a timer itself: a script does that better, and NimbleBar stays free of
  a timer, network code and a parser for every service.
- **This PC**: CPU, memory, GPU and disk. Windows gives these only when
  asked, so they are read every two seconds, and only while a live icon
  uses one.

For a new install live icons are off, and nothing is read or drawn for
them.

## Limits that come from Windows

- A program from outside the Microsoft Store can't read notifications, so
  the notifications button opens Windows' own notification centre.
- Focus sessions can be started only by programs Microsoft has given a key
  to, so that row opens Windows' page.
- The unread counts of Microsoft Store apps (`BadgeUpdateManager`) go through
  Windows' notification service to Explorer, and no interface gives them to
  another program.
- Windows has no standard way to read fan speeds and temperatures, so live
  icons don't offer them.

## Windows interfaces, by part

| Part | Interfaces |
|---|---|
| Bar window, full-screen signal | `SHAppBarMessage` (`ABM_NEW`, `ABM_SETPOS`, `ABM_SETSTATE`, `ABM_REMOVE`), `ABN_FULLSCREENAPP`, `TrackMouseEvent` |
| Hiding Windows' taskbar | `FindWindow("Shell_TrayWnd")`, `Shell_SecondaryTrayWnd`, `ShowWindow`, `RegisterWindowMessage("TaskbarCreated")`, `SetWinEventHook` (`EVENT_OBJECT_SHOW`, `EVENT_OBJECT_HIDE`) |
| Task list | `RegisterShellHookWindow` and `RegisterWindowMessage("SHELLHOOK")`, `DwmGetWindowAttribute(DWMWA_CLOAKED)`, `SHGetPropertyStoreForWindow` (the window's app id and relaunch details), `GetApplicationUserModelId`, `DwmRegisterThumbnail` |
| Tray | A window of class `Shell_TrayWnd`, `WM_COPYDATA` carrying `NOTIFYICONDATA`, `NIM_SETVERSION` click rules, `AllowSetForegroundWindow` |
| Names, badges, progress, buttons | `SHCreateItemFromParsingName` on `shell:AppsFolder`, the `TaskbandHWND` property and the messages `ITaskbarList3` sends (not documented), `SHLockShared`, `ImageList_Read`, `THBN_CLICKED`, `RegisterWindowMessage("TaskbarButtonCreated")` |
| Jump lists | The `.customDestinations-ms` and `.automaticDestinations-ms` files (not documented), `IShellLink`, `StgOpenStorage`, `SHAssocEnumHandlers`, `ShellExecuteEx`, `IApplicationDestinations`; `IAutomaticDestinationList` (not documented) to pin |
| Volume | `IMMDeviceEnumerator`, `IAudioSessionManager2`, `IAudioSessionControl2`, `ISimpleAudioVolume`, `IAudioSessionNotification`, `IAudioSessionEvents`, `IAudioEndpointVolume`, `IAudioMeterInformation`; `IPolicyConfig` (not documented by Microsoft) to switch the default device |
| Now playing | `GlobalSystemMediaTransportControlsSessionManager` (WinRT) |
| Network | `NotifyIpInterfaceChange`, `NotifyRouteChange2`, `NotifyNetworkConnectivityHintChange`, `GetIfTable2`, `GetIpForwardTable2` |
| Wi-Fi and Bluetooth | `Windows.Devices.Radios` (WinRT), the Native Wi-Fi API (`Wlan*`), `KSPROPSETID_BtAudio` |
| Night light, do not disturb | The `bluelightreductionstate` registry value and `RegNotifyChangeKeyValue`; `ToastNotificationManagerForUser` to read and `QuietHoursSettings` to switch (the value and the last one not documented) |
| Batteries | The device property Windows' Bluetooth settings show, `BluetoothLEAdvertisementWatcher` (AirPods), `HidD_SetFeature` and `HidD_GetFeature` (Razer), `GetSystemPowerStatus` |
| Screen readers | UI Automation providers (`IRawElementProviderFragmentRoot`, `UiaReturnRawElementProvider`, `UiaRaiseAutomationEvent`, `UiaRaiseNotificationEvent`), `MSAAMENUINFO`, `IAccPropServices` for the names of text boxes |
| Languages and dates | `GetUserPreferredUILanguages`, `GetLocaleInfoEx`, `GetDateFormatEx`, `GetTimeFormatEx`; texts 1513 and 13012 of `twinui.pcshell.dll` (not documented) |
| Contrast themes | `SystemParametersInfo(SPI_GETHIGHCONTRAST)`, `GetSysColor` |
| Keyboard | `SetWindowsHookEx(WH_KEYBOARD_LL)` for the Windows key; `ITipInvocation` (not documented) for the touch keyboard |
| Home Assistant | Its websocket API: `auth`, `subscribe_entities`, `call_service`, `ping`; for `wss://`, `WinHttpWebSocketCompleteUpgrade`, `WinHttpWebSocketSend`, `WinHttpWebSocketReceive` |
| Philips Hue | The bridge's local API over HTTP, and an mDNS question to find the bridge |
| Updating | GitHub's releases API, `WinHttpSendRequest`, `BCryptHash` (SHA-256) |

Several of these are not documented by Microsoft, and a Windows update can
change them. That is the main way a part of NimbleBar can stop working.

The projects that worked out much of this are credited in
[THIRD-PARTY-NOTICES.md](../../licenses/THIRD-PARTY-NOTICES.md).
