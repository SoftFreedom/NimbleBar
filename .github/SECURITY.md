# Security

## Which versions get fixes

Only the latest release.

## Reporting a problem

Please don't open a public issue for a security problem. Use **Report a
vulnerability** on this repository's **Security** tab, which reaches the
maintainer privately. An answer can take a while.

## What is worth reporting

Anything that lets another device on the network, a file, or a program
running as a different user make NimbleBar run code, read or write files it
shouldn't, or send the Home Assistant token or the Hue key somewhere you
didn't choose.

## What is by design

These are how NimbleBar is built, and the README and guides say so:

- The Home Assistant token and the Hue key are kept as plain text files in
  NimbleBar's `data` folder. The Hue key is sent unencrypted, and so is the
  token unless Home Assistant's address is an `https://` or `wss://` one.
- An update is checked against checksums from the same release. They catch a
  damaged download, not a release made by someone who has taken over the
  project's GitHub account.
- With **NimbleBar's own Start menu** or **Win+1 to 9** turned on, a
  low-level keyboard hook watches the Windows key.
- The programs are not signed.
- NimbleBar runs the command lines written in its settings file, as you.
  Anyone who can write to NimbleBar's folder can make it run a program, so
  keep the folder where only you can write.
- `nimblebar.log` records every click on the bar and the names of apps and
  devices. It stays on the PC.

## Outside what NimbleBar defends against

- **Programs already running under your Windows account.** One of them can
  crash NimbleBar, or run code inside it, by sending its windows messages.
  It gains nothing by that: it already has the same rights. After a crash
  Windows' taskbar comes back.
- **The Home Assistant address you gave.** Whatever answers there can fill
  `nimblebar.log` with its own lines, and so push out the older ones.
- **Running as administrator.** NimbleBar doesn't need it and doesn't warn
  about it, and everything it starts would then run as administrator too.
