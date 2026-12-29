# The icon font

`materialdesignicons-subset.ttf` is the Material Design Icons webfont,
version 7.4.47, by [Pictogrammers](https://pictogrammers.com/library/mdi/),
**changed by NimbleBar**: 272 of its 7,447 icons are left out. Nothing else
is changed. The 7,175 icons that remain have the same outlines, sizes and
code points as in the original. Each of them was drawn from both fonts
through the Windows calls NimbleBar uses, at one size, and came out the
same pixel for pixel.

## What is left out, and why

The icons named in `removed-icons.txt`. 259 of them are the logos of
companies, products and projects (GitHub, Spotify, Windows, Home Assistant
and so on). Pictogrammers mark exactly these as deprecated in version 7.4.47
and are taking them out of the set, because a logo belongs to its owner and
the icon set's licence can't grant its use. NimbleBar follows their list,
and leaves out 13 more of the same kind: a few products, and things from
games and films.

A few marks are still in the font, among them the Bluetooth and USB symbols.

## Want one of them on your own bar?

Go ahead. The list is about the copy NimbleBar gives to everyone, not about
what you do on your own PC. The easy way needs no building: put a picture in
the `icons` folder next to `nimblebar.exe` (`docs/icons.md`).

To have an icon itself back in your own build, take its name out of
`removed-icons.txt`, make the font again (below) and build. The test
`other_companies_logos_are_not_offered` then fails, as it should: change it
to match. If you give your build to others, check that you may use the
logos in it. To leave out more, add names instead.

A smart home button that names an icon that was left out (`icon = github`)
is drawn with a plain bulb, or with its own `.ico` picture if it has one.

## How it was made

```
python dev/subset-font.py <path to the original materialdesignicons-webfont.ttf>
```

with Python 3 and fontTools 4.60.1. The script checks that the original is
the right file, writes the subset, and prints its checksum. The same
original and the same fontTools give the same bytes.

| File | SHA-256 |
|---|---|
| The original, `fonts/materialdesignicons-webfont.ttf` in the npm package `@mdi/font` 7.4.47 | `61e8aba5a4e981fe22cf7c8e8bcdbea00476e75c62c37f01bf7ee33361d68428` |
| `materialdesignicons-subset.ttf` | `f4d1a278f5387e6c6e792f8254aaeb32d8cecdd034002e8c3bd70edbe6aa4a6e` |

Building NimbleBar needs neither Python nor fontTools: the subset font is
in the repository, and `build.rs` only reads `_variables.scss` (the font's
own list of names, unchanged) and `removed-icons.txt`.

## Licence

The font is under the Apache License 2.0, as `LICENSE` here says
(Pictogrammers' own licence file). That licence asks that a changed file
says it was changed: this page is that notice.
