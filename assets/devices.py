"""Writes DEVICES.md, the list of models, from the names in the drivers.

    python assets/devices.py
"""
import pathlib
import re
from collections import defaultdict

ROOT = pathlib.Path(__file__).parent.parent
DRIVERS = ROOT / "src" / "drivers"
# Series that people know without the name of the brand, and names that only a computer would use.
SERIES = {
    "SteelSeries": "Arctis Aerox Rival Apex Prime".split(), "ASUS": "ROG TUF TX TX75 ProArt SmartO ASUS".split(),
    "Royal Kludge": ["Royal", "RK"], "Microsoft": ["Xbox"], "Valve": ["Steam"], "Sony": ["Sony", "PULSE"], "Langtu": ["Langtu", "LANGTU"],
    "GANSS": ["GANSS", "GS3104T-PRO", "GS3108T-PRO", "GS3075T"], "WEIKAV": ["WEIKAV", "NUT75"], "ASTRO": ["ASTRO"],
}
TWO_WORDS = ["Turtle Beach", "Attack Shark", "Dark Project", "Red Square", "Endgame Gear", "Cooler Master", "Press Play", "Arbiter Studio",
    "Fractal Design", "BIGBIG WON", "Lethal Gaming Gear", "Dark Shark"]
SKIP = re.compile(r"2\.4G|receiver|dongle|^USB|^Wireless|^Instant|wireless mouse$|ROG (mouse|keyboard|headset)$|battery|^MINI60HE|^F108Pro|^X66|^Cyberlynx|^LINGBAO|keyboard$", re.I)
HEAD = """# Supported devices

Made from the code by `assets/devices.py`. Besides these, AnyBattery shows:

- every Logitech mouse and keyboard paired with a Unifying, Bolt or LIGHTSPEED receiver,
- every bluetooth device whose battery Windows knows, of any brand,
- USB devices that tell their battery the standard way, and the battery of the laptop.

Some models are here because they share the receiver or the way of talking with others that people have
confirmed. Those only appear in the panel once they have given a level.

"""


def names():
    for file in DRIVERS.rglob("*.rs"):
        text = re.split(r"#\[cfg\(test\)\]\s*(?:pub )?mod \w+", file.read_text(encoding="utf-8"))[0]
        text = "\n".join(re.sub(r"(?<!:)//.*", "", line) for line in text.split("\n"))
        for name in re.findall(r'"((?:[^"\\]|\\.)*)"', text):
            if re.fullmatch(r"[A-Z0-9i][\w.\-+&|/' ()%]+", name) and " " in name and len(name) < 70 and not SKIP.search(name):
                yield name


def main():
    brands = defaultdict(dict)
    for name in names():
        first = name.split()[0]
        brand = next((b for b, series in SERIES.items() if first in series), None)
        brand = brand or next((b for b in TWO_WORDS if name.startswith(b + " ")), first)
        model = name.removeprefix(brand).strip()
        brands[brand].setdefault(model.lower(), model)
    natural = lambda text: [int(p) if p.isdigit() else p.lower() for p in re.split(r"(\d+)", text)]
    lines = [f"**{brand}** — {', '.join(sorted(models.values(), key=natural))}\n" for brand, models in sorted(brands.items(), key=lambda b: b[0].lower())]
    (ROOT / "DEVICES.md").write_text(HEAD + "\n".join(lines), encoding="utf-8", newline="\n")
    print(sum(map(len, brands.values())), "models of", len(brands), "brands:", ", ".join(f"{b} {len(m)}" for b, m in sorted(brands.items(), key=lambda b: -len(b[1]))))


main()
