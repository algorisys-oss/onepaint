#!/usr/bin/env python3
"""Make the app icons in packaging/icons from site/icon.svg.

    scripts/icons.py

Needs Inkscape and Pillow. The results are committed: run this only when the
drawing changes.
"""

import subprocess
import tempfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "packaging/icons"
PNG_SIZES = (32, 48, 64, 128, 256, 512)
ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    # Next to the repo's files: a snap Inkscape cannot write to /tmp.
    with tempfile.TemporaryDirectory(dir=OUT) as tmp:
        big = Path(tmp) / "big.png"
        subprocess.run(
            ["inkscape", str(ROOT / "site/icon.svg"), "-w", "1024", "-h", "1024", "-o", str(big)], check=True
        )
        art = Image.open(big).convert("RGBA")
    for size in PNG_SIZES:
        art.resize((size, size), Image.Resampling.LANCZOS).save(OUT / f"onepaint-{size}.png", optimize=True)
    art.save(OUT / "onepaint.ico", sizes=[(s, s) for s in ICO_SIZES], bitmap_format="bmp")
    # macOS icons keep a margin round the tile (824 of 1024 px).
    mac = Image.new("RGBA", (1024, 1024))
    mac.paste(art.resize((824, 824), Image.Resampling.LANCZOS), (100, 100))
    mac.save(OUT / "onepaint.icns")
    print(f"icons: {OUT}")


if __name__ == "__main__":
    main()
