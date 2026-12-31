"""Draws assets/app.ico and assets/logo.png from assets/logo.svg. Needs Python with Pillow, and Chrome.

    python assets/icon.py "C:/Program Files/Google/Chrome/Application/chrome.exe"

The small sizes have their own drawing, on whole pixels: a big logo made small is always blurry.
"""
import pathlib
import subprocess
import sys
import tempfile
from PIL import Image

HERE = pathlib.Path(__file__).parent
DARK, WHITE, PURPLE = "#1C1C1C", "#FFFFFF", "#B524FE"

# size: corner of the tile, body (left, top, width, height), line, gap, charge, terminal (left, top, width, height)
SMALL = {
    16: (3, (2, 4, 10, 8), 1, 1, 4, (13, 7, 1, 2)),
    20: (4, (2, 5, 13, 10), 1, 2, 5, (16, 8, 2, 4)),
    24: (5, (3, 6, 15, 12), 2, 1, 6, (19, 10, 2, 4)),
    32: (6, (4, 8, 20, 16), 2, 2, 8, (26, 13, 2, 6)),
}


def small(size):
    corner, (x, y, w, h), line, gap, charge, (tx, ty, tw, th) = SMALL[size]
    half, inside = line / 2, line + gap
    radius = size / 9
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}">
<rect width="{size}" height="{size}" rx="{corner}" fill="{DARK}"/>
<rect x="{x + half}" y="{y + half}" width="{w - line}" height="{h - line}" rx="{radius}" fill="none" stroke="{WHITE}" stroke-width="{line}"/>
<rect x="{x + inside}" y="{y + inside}" width="{charge}" height="{h - 2 * inside}" rx="{size / 40}" fill="{PURPLE}"/>
<rect x="{tx}" y="{ty}" width="{tw}" height="{th}" rx="{tw / 2.5}" fill="{WHITE}"/></svg>"""


def main(chrome):
    logo = (HERE / "logo.svg").read_text(encoding="utf-8")
    drawings = {size: small(size) for size in SMALL}
    drawings.update({size: logo.replace("<svg ", f'<svg width="{size}" height="{size}" ', 1) for size in (40, 48, 64, 128, 256, 512)})
    left, places, body = 0, {}, ""
    for size, svg in drawings.items():
        places[size] = left
        body += f'<div style="position:absolute;top:0;left:{left}px;line-height:0">{svg}</div>'
        left += size + 8
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        page, shot = pathlib.Path(folder, "page.html"), pathlib.Path(folder, "shot.png")
        page.write_text(f'<body style="margin:0;background:transparent">{body}', encoding="utf-8")
        subprocess.run(
            [chrome, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--default-background-color=00000000",
             "--force-device-scale-factor=1", f"--user-data-dir={folder}/profile", f"--window-size={left},520",
             f"--screenshot={shot}", page.as_uri()],
            stderr=subprocess.DEVNULL, timeout=50, check=True)
        sheet = Image.open(shot).convert("RGBA")
    pictures = {size: sheet.crop((x, 0, x + size, size)) for size, x in places.items()}
    pictures.pop(512).save(HERE / "logo.png", optimize=True)
    *rest, largest = pictures.values()
    largest.save(HERE / "app.ico", sizes=[(s, s) for s in pictures], append_images=rest)


main(sys.argv[1])
