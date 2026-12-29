# Your own icons

Any app button and any tray icon can show an icon of your choosing: one you
make in NimbleBar from letters or an emoji, a picture file, or a [live
icon](live-icons.md) drawn from changing numbers.

## The icons folder

The quickest way: drop a picture in the `settings\icons` folder next
to `nimblebar.exe`, named after the app. `spotify.png` becomes Spotify's icon
at once, with nothing to set. The name is the app's program file
(`chrome.exe`: `chrome.png`) or its pinned shortcut's name; capitals, spaces
and dashes don't matter. An icon you chose for an app yourself comes first,
and **Use the app's own icon** (below) turns the picture down for that app.

A picture with any other name is there to choose: **Change icon...**,
**Choose a picture...** shows every one of them.

PNG, ICO, JPG, BMP and GIF work, at any size, and WebP if Windows can open
it on your PC. Any picture is fine here, logos too: the folder is yours,
and NimbleBar sends nothing anywhere.

## An app button

Right-click the app's button on the bar and choose **Change icon...**:

- **Make an icon...** opens the icon maker (below).
- **Choose a picture...** shows the pictures in your `icons` folder. Click
  one and the button has it at once. **Open the icons folder** is there to
  drop more in, and **Choose a file...** takes a picture from anywhere else:
  it's copied to `chosen` in that folder, so you can delete the original.
- **Live: name** shows one of your [live icons](live-icons.md).
- **Its tray icon in the corner** keeps the app's own icon and adds its tray
  icon's current picture in the corner. Useful for apps whose tray icon
  shows a state, like Discord when you're muted or deafened in a call.
- **Use the app's own icon** puts it back.

The choice is saved under `[app_icons]` in `nimblebar.ini`, by the app's id
(the one Windows uses to tell apps apart), so it stays after restarts.

## A tray icon

**Shift+right-click** the tray icon (a plain right-click still goes to the
app). You get the same choices, and, when you run several copies of an app
that each have a tray icon (one per account, say), **Change this
one's icon**, named after that copy's window, beside **Change the icon for
every** copy.

NimbleBar tells copies apart by what stays the same when they restart: the
app id their windows carry, or else how they were started (their command
line). If nothing differs between them, the icon goes on all of them, and
the icon maker says so.

The **Tray icons** page in settings has the same under each row's **Icon**
menu, with dimming.

## The icon maker

- **Letters or emoji**: up to four letters read best. Press **Win+.** in
  the box for Windows' emoji panel, or click one of the emoji below it.
- **Background**: a circle, a rounded square, or none.
- **Colour**: one of the theme's colours, or type `#RRGGBB`. Letters take
  whichever of light or dark text stands out more.

It shows the icon large and at the bar's size. **Use this icon** saves it
as a picture in the `settings\tray-icons` folder next to `nimblebar.exe` (with a
small `.txt` beside it, so it opens again in the maker as you made it).
