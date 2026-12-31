"""Makes the pictures of the readme and of the web page, in every language they are in.

    python assets/pictures.py

The program draws its own panel (examples/shots.rs), so the pictures are always what people
get. They are plain on purpose: the panel in the greys of Windows and nothing around it.
Needs Python with Pillow.
"""
import concurrent.futures
import pathlib
import subprocess
import tempfile
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).parent.parent
OUT = ROOT / "docs" / "images"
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


def framed(panel, scale):
    """The panel with the round corners, the thin edge and the shadow that Windows gives it."""
    margin, radius = 22 * scale, 8 * scale
    size = (panel.width + 2 * margin, panel.height + 2 * margin)
    mask = rounded(panel.size, radius)
    shadow = Image.new("L", size)
    shadow.paste(90, (margin, margin + 5 * scale), mask)
    picture = Image.new("RGBA", size)
    picture.putalpha(shadow.filter(ImageFilter.GaussianBlur(8 * scale)))
    edge = Image.new("RGBA", panel.size, (67, 67, 67, 255))
    inside = Image.new("L", panel.size)
    inside.paste(rounded((panel.width - 2 * scale, panel.height - 2 * scale), radius - scale), (scale, scale))
    edge.paste(panel, (0, 0), inside)
    picture.paste(edge, (margin, margin), mask)
    return picture


def grid(lines, scale):
    """Panels in lines, each one next to the other."""
    lines = [[framed(panel, scale) for panel in line] for line in lines]
    size = (max(sum(p.width for p in line) for line in lines), sum(max(p.height for p in line) for line in lines))
    picture, y = Image.new("RGBA", size), 0
    for line in lines:
        x = 0
        for panel in line:
            picture.alpha_composite(panel, (x, y))
            x += panel.width
        y += max(p.height for p in line)
    return picture


def font(size, bold=False):
    return ImageFont.truetype("seguisb.ttf" if bold else "segoeui.ttf", size)


def social(panel, title, subtitle):
    picture = Image.new("RGBA", (1280, 640), (24, 24, 24, 255))
    logo = Image.open(ROOT / "assets" / "logo.png").resize((112, 112), Image.LANCZOS)
    picture.alpha_composite(logo, (72, 96))
    draw = ImageDraw.Draw(picture)
    draw.text((206, 108), "AnyBattery", font=font(66, True), fill="white")
    draw.multiline_text((72, 262), title, font=font(36), fill="white", spacing=10)
    draw.text((72, 520), subtitle, font=font(23), fill=(255, 255, 255, 190))
    panel = framed(panel, 2).resize((560, round(560 * (panel.height + 88) / (panel.width + 88))), Image.LANCZOS)
    picture.alpha_composite(panel, (1280 - panel.width - 24, (640 - panel.height) // 2))
    return picture.convert("RGB")


def save(picture, name):
    path = OUT / name
    picture.save(path, optimize=True)
    print(f"{path.relative_to(ROOT)}  {picture.width} x {picture.height}  {path.stat().st_size // 1024} KB")


def shots(language, scale):
    """Every picture of the example, by name."""
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run([ROOT / "target" / "debug" / "examples" / "shots.exe", folder, language, str(scale)], check=True)
        return {path.stem: load(path) for path in pathlib.Path(folder).glob("*.raw")}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    subprocess.run(["cargo", "build", "--quiet", "--example", "shots"], cwd=ROOT, check=True)
    with concurrent.futures.ThreadPoolExecutor() as pool:
        drawn = {(language, scale): pool.submit(shots, language, scale) for language in TEXT for scale in (3, 2)}
    for language, (title, subtitle) in TEXT.items():
        save(framed(drawn[language, 3].result()["cover"], 3), f"panel-{language}.png")
        shot = drawn[language, 2].result()
        styles = [["bars", "rings", "batteries"], ["fill", "numbers", "compact"]]
        save(grid([[shot[f"grey-{name}"] for name in line] for line in styles], 2), f"styles-{language}.png")
        save(grid([[shot[f"grey-settings-{tab}"] for tab in (0, 3, 1)]], 2), f"settings-{language}.png")
        save(social(shot["cover"], title, subtitle), f"social-{language}.png")


main()
