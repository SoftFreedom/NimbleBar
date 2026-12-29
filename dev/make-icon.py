"""Draw NimbleBar's icon, assets/nimblebar.ico: an N with the mark of a
running app under it.

    python dev/make-icon.py

It is drawn once for each size Windows uses, not shrunk from the largest,
so the small ones stay clear. It needs Python 3 and Pillow. The build needs
neither: the icon is kept in the repository. To give your own version
another icon, replace the .ico file.
"""
import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw

SIZES = (16, 20, 24, 32, 40, 48, 64, 256)
FINER = 8  # drawn this many times larger, then smoothed down
TOP, BOTTOM = (38, 42, 58), (18, 20, 30)
LETTER, MARK = (240, 243, 255), (124, 156, 255)


def draw(n):
    big = n * FINER
    icon = Image.new("RGBA", (1, big))
    for y in range(big):
        icon.putpixel((0, y), tuple(round(a + (b - a) * y / big) for a, b in zip(TOP, BOTTOM)) + (255,))
    icon = icon.resize((big, big))
    corners = Image.new("L", (big, big), 0)
    ImageDraw.Draw(corners).rounded_rectangle((0, 0, big - 1, big - 1), 0.22 * big, fill=255)
    icon.putalpha(corners)
    d = ImageDraw.Draw(icon)

    pen = round(max(1.5, 0.1 * n) * FINER)
    points = [(x * big, y * big) for x, y in ((0.36, 0.57), (0.36, 0.26), (0.64, 0.57), (0.64, 0.26))]
    d.line(points, fill=LETTER, width=pen, joint="curve")
    for x, y in points:
        d.ellipse((x - pen / 2, y - pen / 2, x + pen / 2, y + pen / 2), fill=LETTER)

    # On whole pixels, so its edges are sharp.
    left, top, right, bottom = (round(v * n) * FINER for v in (0.19, 0.73, 0.81, 0.85))
    d.rounded_rectangle((left, top, right - 1, bottom - 1), 0.06 * big, fill=MARK)
    return icon.resize((n, n), Image.LANCZOS)


pictures = []
for n in SIZES:
    png = io.BytesIO()
    draw(n).save(png, "PNG", optimize=True)
    pictures.append(png.getvalue())
out = struct.pack("<3H", 0, 1, len(SIZES))
at = 6 + 16 * len(SIZES)
for n, png in zip(SIZES, pictures):
    out += struct.pack("<4B2H2I", n % 256, n % 256, 0, 0, 1, 32, len(png), at)
    at += len(png)
to = Path(__file__).parent.parent / "assets" / "nimblebar.ico"
to.write_bytes(out + b"".join(pictures))
print(to, to.stat().st_size, "bytes")
