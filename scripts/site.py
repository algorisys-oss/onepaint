#!/usr/bin/env python3
"""Build the website (GitHub Pages) into a folder.

    scripts/site.py OUT VERSION

Copies site/, fills in the version and download links, copies the fonts and
turns the in-app manual (apps/onepaint/assets/manual.md) into manual.html.
VERSION is the published release whose files the page links to.
"""

import html
import re
import shutil
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/algorisys-oss/onepaint"
FONTS = ROOT / "crates/ui_kit/assets/fonts"


def inline(text: str) -> str:
    """`code` and **bold**, the only inline marks the manual uses."""
    out = []
    for part in re.split(r"(`[^`]+`)", text):
        if len(part) > 2 and part[0] == part[-1] == "`":
            out.append(f"<code>{html.escape(part[1:-1])}</code>")
        else:
            out.append(html.escape(part, quote=False))
    # Bold may span code, so it is matched after the pieces are joined.
    return re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", "".join(out))


def manual_sections(source: str) -> list[tuple[str, str]]:
    """(title, body HTML) per `##` heading; same rules as src/manual.rs."""
    sections: list[tuple[str, list[str]]] = []
    para: list[str] = []
    items: list[str] = []

    def flush() -> None:
        body = sections[-1][1] if sections else []
        if para:
            body.append(f"<p>{inline(' '.join(para))}</p>")
        if items:
            body.append("<ul>" + "".join(f"<li>{inline(i)}</li>" for i in items) + "</ul>")
        para.clear()
        items.clear()

    for line in source.splitlines():
        if line.startswith("## "):
            flush()
            sections.append((line[3:].strip(), []))
        elif line.startswith("# "):
            continue
        elif line.startswith("- "):
            if para:
                flush()
            items.append(line[2:].strip())
        elif not line.strip():
            flush()
        elif items:
            items[-1] += " " + line.strip()
        else:
            para.append(line.strip())
    flush()
    return [(title, "\n".join(body)) for title, body in sections]


def slug(title: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")


def png_size(path: Path) -> tuple[int, int]:
    return struct.unpack(">II", path.read_bytes()[16:24])


def fill(text: str, values: dict[str, str]) -> str:
    text = re.sub(r"\{\{([\w.]+)\}\}", lambda m: values[m[1]], text)
    return text


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    out, version = Path(sys.argv[1]), sys.argv[2].removeprefix("v")
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[\w.]+)?", version):
        sys.exit(f"site: not a version: {version!r}")

    site = ROOT / "site"
    shutil.copytree(site, out, dirs_exist_ok=True)
    (out / "fonts").mkdir(exist_ok=True)
    for name in ("Inter-Regular.ttf", "Inter-SemiBold.ttf", "OFL-Inter.txt"):
        shutil.copy(FONTS / name, out / "fonts" / name)

    values = {
        "repo": REPO,
        "version": version,
        "download": f"{REPO}/releases/download/v{version}/onepaint-{version}",
    }
    for img in (site / "img").glob("*.png"):
        w, h = png_size(img)
        values |= {f"{img.stem}.w": str(w), f"{img.stem}.h": str(h)}

    sections = manual_sections((ROOT / "apps/onepaint/assets/manual.md").read_text("utf-8"))
    values["contents"] = "\n".join(f'<li><a href="#{slug(t)}">{html.escape(t)}</a></li>' for t, _ in sections)
    values["sections"] = "\n".join(
        f'<section id="{slug(t)}">\n<h2>{html.escape(t)}</h2>\n{body}\n</section>' for t, body in sections
    )
    for page in ("index.html", "manual.html"):
        (out / page).write_text(fill((site / page).read_text("utf-8"), values), "utf-8")
    print(f"site: {out} for {version}, {len(sections)} manual sections")


if __name__ == "__main__":
    main()
