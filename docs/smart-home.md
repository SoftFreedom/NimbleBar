# Smart home: Home Assistant and Philips Hue

NimbleBar can put buttons for your lights, switches and scenes on the bar,
with brightness and colour-temperature sliders for a main light. It's off
until you turn it on, and it connects to nothing until you set a system up.
It only ever talks to the Home Assistant and the Hue bridge whose addresses
you give it.

## What is and isn't protected

Read this before you set it up.

- **The Home Assistant token is kept as plain text**, in `ha-token.txt` in
  the `data` folder next to `nimblebar.exe`. The Hue bridge's key is kept the same
  way, in `hue-key.txt`. Neither is encrypted or locked to your Windows
  account. Any program you run, anyone who can open your files, and any
  backup or sync of that folder (OneDrive, if the folder is under
  Documents) can read them.
- **With an `http://` address the token crosses your network unencrypted**,
  as readable text, each time NimbleBar connects. With an `https://` address
  the connection is encrypted. **The Hue key is never encrypted**: it is part
  of every request to the bridge, over plain `http://`. Someone who can watch
  the traffic on your network can read what isn't encrypted.
- **Whoever has the token can control your Home Assistant** as you can,
  until you delete that token in Home Assistant. Whoever has the Hue key
  can control the lights on that bridge.
- So: use `http://` and Hue on a home network you trust. Reach a Home
  Assistant over the internet only with an `https://` address.
- **Removing NimbleBar doesn't cancel them.** Delete the token in Home
  Assistant (your profile, **Security**, **Long-lived access tokens**) when
  you stop using it. The Hue bridge keeps NimbleBar's key until it is
  removed on the bridge.

The log (`nimblebar.log`) never holds the token or the key.

## Turn it on

Open NimbleBar settings (right-click an empty part of the bar, then
**NimbleBar settings**). On the **Behaviour** page, under Features, turn on
**Smart home buttons and light sliders**. A **Smart home** page appears in
the list on the left.

## Home Assistant

You need Home Assistant's address and a long-lived access token.

1. In Home Assistant, open your profile (your name, bottom left), then
   **Security**, then **Long-lived access tokens**, and create one. Copy it.
2. On NimbleBar's **Smart home** page, type the address you open Home
   Assistant with in your browser, like `http://homeassistant.local:8123` or
   `https://ha.example.org` ([more about the address](#the-address)).
3. Paste the token into **Token**. NimbleBar keeps it, as plain text, in
   `data\ha-token.txt`, never in `nimblebar.ini`, so you can share your
   `settings` folder without it.
4. Press **Save and exit**. NimbleBar restarts and connects; the log
   (`nimblebar.log`) says "Home Assistant connected".

### The address

Any of these works, copied from the browser with whatever page it was on:

| You type | NimbleBar connects |
|---|---|
| `http://homeassistant.local:8123` | to that port, not encrypted |
| `https://ha.example.org` | to port 443, encrypted |
| `homeassistant.local` or `192.168.1.20` | to port 8123, not encrypted |
| `ws://...` or `wss://...` | as for `http://` and `https://` |

NimbleBar adds `/api/websocket` itself. If your Home Assistant is in a folder
of its own on the server, type the whole address, like
`https://example.org/home/api/websocket`.

### If your Home Assistant uses https

NimbleBar connects only if Windows accepts the certificate. There is no
setting to skip that: someone in between could then read the token. The log
says what is wrong:

- **"Windows doesn't know who issued it"**: you made the certificate
  yourself, or your own authority did. Install that certificate in Windows
  (below).
- **"it is for another name than the one in the address"**: type the name the
  certificate was made for. An IP address works only if the certificate
  lists it.
- **"it has expired or isn't valid yet"**: renew it on the server, and check
  this PC's date.
- **"it may not use https on this port"**: what answers there doesn't speak
  https. Try `http://`.

To have Windows accept a certificate of your own:

1. Get the certificate as a `.crt` or `.cer` file: the one of your own
   authority if you have one, or else the server's own self-signed one.
   Never the private key (`.key`).
2. Double-click it and choose **Install Certificate**, **Current User**.
3. Choose **Place all certificates in the following store**, **Browse**,
   **Trusted Root Certification Authorities**, and finish. Windows asks once
   more, because from then on it trusts everything that certificate has
   signed: do this only with one you made.
4. Restart NimbleBar.

To take it back: Win+R, `certmgr.msc`, **Trusted Root Certification
Authorities**, **Certificates**, and delete it there.

The encrypted connection has been tried with a stand-in for Home Assistant
and with public test servers, not yet with a real Home Assistant behind
https, and these steps for a certificate of your own have not been tried
with NimbleBar yet.

### Buttons

Under **Buttons**, add a button for each light, switch, script or scene,
and press **Pick** beside **Entity** to choose it from a list of what your
Home Assistant has; type any part of a name to narrow the list. Picking one
fills in the label and the mode too. (An entity can also be typed, like
`light.desk_lamp`.)

The icon is one from the built-in set (Material Design Icons, without the
logos of companies and products: a name like `mdi:spotify` that works in
Home Assistant draws a plain bulb here) or a picture of your own, a logo
included: drop it in the [`icons` folder](icons.md) and it shows under
**Your pictures**. The button's **mode** decides what a click does: **Toggle** turns
it on and off (the button is lit while it's on), **Script** runs it, and
**Scene** turns it on and flashes the button.

A light's button can also open brightness and colour-temperature sliders on
hover or right-click: put the light in **Right-click**. **Extra data** is
JSON added to the call to Home Assistant, for anything unusual; most
buttons leave it empty.

### Main light

The **Main light** gets two sliders right on the bar: brightness above,
colour temperature below. Press **Pick** to choose it.

### Your phone's battery

With the Home Assistant phone app, **Pick** its battery sensor in **Phone
battery** and, if you want, a home/away sensor in **Phone at home**. The level shows on the bar when it's
low, greyed while the phone is away.

## Philips Hue

No Home Assistant needed: NimbleBar talks to the Hue bridge directly.

**Not yet tried on a real bridge.** This part was written from Philips'
published description of the bridge's local interface. It may not work. If
you try it, a report either way helps.

1. On the **Smart home** page, press **Find** to look for the bridge on
   your network (or type its address).
2. Press **Pair**, then press the round button on top of the bridge within
   30 seconds. NimbleBar keeps the bridge's key, as plain text, in
   `data\hue-key.txt`.
3. Use **Pick** to choose lights, rooms and scenes for buttons and the main
   light.

Hue and Home Assistant can be used together.

## Live icons from Home Assistant

Any Home Assistant sensor that reads a number can drive a [live
icon](live-icons.md): a ring that fills as the number grows, like a usage
limit or a battery. Live icons keep the connection even with the smart home
buttons turned off.

## If it doesn't connect

- Check `data\nimblebar.log` next to `nimblebar.exe`: it says why (wrong
  address, token refused, the bridge not answering).
- Open the address in a browser on the same PC. If Home Assistant doesn't
  come up there, it won't in NimbleBar.
- With an `https://` address, see [above](#if-your-home-assistant-uses-https).
- A token that was deleted in Home Assistant is refused: make a new one and
  press **Replace** beside **Token**.
