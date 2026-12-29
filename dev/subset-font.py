"""Make NimbleBar's icon font from the Material Design Icons webfont.

    python dev/subset-font.py <path to materialdesignicons-webfont.ttf>

The font NimbleBar builds in, assets/mdi/materialdesignicons-subset.ttf, is
the Material Design Icons webfont 7.4.47 without the icons named in
assets/mdi/removed-icons.txt (other companies' logos). This script makes it
again from the original, which is in the npm package @mdi/font 7.4.47 as
fonts/materialdesignicons-webfont.ttf. The same original and the same
fontTools give the same bytes; assets/mdi/README.md records the checksums.

It needs Python 3 and fontTools (pip install fonttools). The build needs
neither: the subset font is kept in the repository.
"""
import hashlib
import re
import sys
from pathlib import Path

from fontTools import subset, version as fonttools_version
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._c_m_a_p import CmapSubtable

ROOT = Path(__file__).resolve().parent.parent
MDI = ROOT / "assets" / "mdi"
ORIGINAL_SHA256 = "61e8aba5a4e981fe22cf7c8e8bcdbea00476e75c62c37f01bf7ee33361d68428"
OUT = MDI / "materialdesignicons-subset.ttf"


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    original = Path(sys.argv[1])
    if sha256(original) != ORIGINAL_SHA256:
        sys.exit(f"{original} is not the 7.4.47 webfont this was made from (its SHA-256 differs).")

    # Every icon's name and code point, from the font's own list.
    icons = dict(re.findall(r'^\s*"([a-z0-9-]+)":\s*([0-9A-F]+),?\s*$', (MDI / "_variables.scss").read_text(encoding="utf-8"), re.M))
    removed = [l.strip() for l in (MDI / "removed-icons.txt").read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")]
    unknown = [n for n in removed if n not in icons]
    if unknown:
        sys.exit(f"removed-icons.txt names icons the font doesn't have: {unknown}")
    keep = sorted(int(cp, 16) for name, cp in icons.items() if name not in set(removed))

    options = subset.Options()
    options.layout_features = []        # the icons are drawn one code point at a time
    options.name_IDs = ["*"]            # keep the family name the program asks for
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.glyph_names = False
    options.recalc_timestamp = False    # the same input gives the same bytes
    # Nothing is worked out again on saving: the original's glyph boxes are
    # not the outlines' true boxes, and Windows places each icon by them.
    font = TTFont(original, recalcTimestamp=False, recalcBBoxes=False)
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=keep)
    subsetter.subset(font)
    # The original has empty 16-bit character maps beside the full ones, and
    # the subsetter drops empty maps. Windows refuses to load the font
    # without the (3, 1) one, so they go back as they were.
    for platform, encoding in ((0, 3), (3, 1)):
        table = CmapSubtable.newSubtable(4)
        table.platformID, table.platEncID, table.language, table.cmap = platform, encoding, 0, {}
        font["cmap"].tables.append(table)
    font["cmap"].tables.sort(key=lambda t: (t.platformID, t.platEncID))
    font.save(OUT)

    made = TTFont(OUT)
    cmap = made.getBestCmap()
    gone = [n for n in removed if int(icons[n], 16) in cmap]
    missing = [cp for cp in keep if cp not in cmap]
    if gone or missing:
        sys.exit(f"the subset is wrong: {len(gone)} removed icons still there, {len(missing)} kept icons missing")
    print(f"fontTools {fonttools_version}")
    print(f"{OUT.relative_to(ROOT).as_posix()}: {len(keep)} icons kept, {len(removed)} left out, {OUT.stat().st_size} bytes")
    print(f"SHA-256 {sha256(OUT)}")


if __name__ == "__main__":
    main()
