"""Makes the pictures of the readme and of the web page, in every language they are in.

    python assets/pictures.py

The program draws its own panel (examples/shots.rs), so the pictures are always what people
get. Needs Python with Pillow.
"""
import pathlib
import subprocess
import tempfile
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).parent.parent
OUT = ROOT / "docs" / "images"
SCALE = 2
TEXT = {
    "en": ("The battery of all your wireless\ndevices, next to the clock", "Windows 10 and 11  ·  free, no account needed"),
    "es": ("La batería de todos tus aparatos\ninalámbricos, junto al reloj", "Windows 10 y 11  ·  gratis y sin cuentas"),
}


def load(path):
    with open(path, "rb") as file:
        size = tuple(map(int, file.readline().split()))
        return Image.frombuffer("RGBA", size, file.read(), "raw", "BGRA", 0, 1).convert("RGBA")


def rounded(size, radius):
    mask = Image.new("L", (size[0] * 4, size[1] * 4))
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size[0] * 4 - 1, size[1] * 4 - 1), radius * 4, fill=255)
    return mask.resize(size, Image.LANCZOS)


def background(size, radius=0):
    """Diagonal gradient, from dark blue to dark purple."""
    small = Image.new("RGB", (64, 64))
    for y in range(64):
        for x in range(64):
            t = (x + y) / 126
            small.putpixel((x, y), tuple(round(a + (b - a) * t) for a, b in zip((25, 32, 54), (66, 38, 96))))
    picture = small.resize(size, Image.BICUBIC).convert("RGBA")
    if radius:
        picture.putalpha(rounded(size, radius))
    return picture


def place(picture, panel, x, y):
    """Paste a panel with round corners and a soft shadow, as Windows shows it."""
    mask = rounded(panel.size, 8 * SCALE)
    shadow = Image.new("RGBA", picture.size)
    shadow.paste((0, 0, 0, 150), (x, y + 10 * SCALE), mask)
    alpha = picture.getchannel("A")
    picture.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(14 * SCALE)))
    picture.paste(panel, (x, y), mask)
    picture.putalpha(alpha)


def row(panels, gap=26, margin=44):
    gap, margin = gap * SCALE, margin * SCALE
    size = (sum(p.width for p in panels) + gap * (len(panels) - 1) + 2 * margin, max(p.height for p in panels) + 2 * margin)
    picture = background(size, 16 * SCALE)
    x = margin
    for panel in panels:
        place(picture, panel, x, margin)
        x += panel.width + gap
    return picture


def font(size, bold=False):
    return ImageFont.truetype("seguisb.ttf" if bold else "segoeui.ttf", size)


def social(panel, title, subtitle):
    picture = background((1280, 640))
    logo = Image.open(ROOT / "assets" / "logo.png").resize((112, 112), Image.LANCZOS)
    picture.alpha_composite(logo, (72, 96))
    draw = ImageDraw.Draw(picture)
    draw.text((206, 108), "AnyBattery", font=font(66, True), fill="white")
    draw.multiline_text((72, 262), title, font=font(36), fill="white", spacing=10)
    draw.text((72, 520), subtitle, font=font(23), fill=(255, 255, 255, 190))
    place(picture, panel, 1280 - panel.width - 40, (640 - panel.height) // 2)
    return picture.convert("RGB")


def save(picture, name):
    path = OUT / name
    picture.save(path, optimize=True)
    print(f"{path.relative_to(ROOT)}  {picture.width} x {picture.height}  {path.stat().st_size // 1024} KB")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for language, (title, subtitle) in TEXT.items():
        with tempfile.TemporaryDirectory() as folder:
            subprocess.run(["cargo", "run", "--quiet", "--example", "shots", "--", folder, language, str(SCALE)], cwd=ROOT, check=True)
            shot = lambda name: load(pathlib.Path(folder, name + ".raw"))
            save(row([shot("bars-dark"), shot("rings-light"), shot("batteries-midnight")]), f"panel-{language}.png")
            styles = [shot(n) for n in ("compact-dark", "fill-plum", "numbers-sand")]
            save(row(styles), f"styles-{language}.png")
            save(row([shot("settings-0-dark"), shot("settings-3-dark"), shot("settings-1-light")]), f"settings-{language}.png")
            save(social(shot("bars-dark").resize((522, round(522 * shot("bars-dark").height / 696)), Image.LANCZOS), title, subtitle), f"social-{language}.png")


main()
