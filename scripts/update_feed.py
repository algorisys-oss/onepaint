#!/usr/bin/env python3
"""Write latest.json, the self-update feed, for a release.

    scripts/update_feed.py DIST VERSION REPO

DIST holds the release files and their .minisig signatures (made by the
release job). Every download must be there and signed, or this
fails: a feed that offers an unsigned download would be refused by every
app anyway. The app reads the feed at
https://github.com/REPO/releases/latest/download/latest.json
(apps/onepaint/src/update.rs).
"""

import json
import pathlib
import sys

# Feed key -> how the build job names that download. Each copy asks for the
# kind it was installed from (`Install` in update.rs). The first three are what
# versions up to 0.1.6 ask for: keep them, or those copies stop updating.
PLATFORMS = {
    "linux-x86_64": "-linux-x86_64.tar.gz",
    "windows-x86_64": "-windows-x86_64.zip",
    "macos-universal": "-macos-universal.zip",
    "linux-x86_64-appimage": "-linux-x86_64.AppImage",
    "linux-x86_64-deb": "-linux-x86_64.deb",
    "linux-x86_64-rpm": "-linux-x86_64.rpm",
    "windows-x86_64-setup": "-windows-x86_64-setup.exe",
}


def main(dist: str, version: str, repo: str) -> int:
    root = pathlib.Path(dist)
    platforms = {}
    for key, suffix in PLATFORMS.items():
        name = f"onepaint-{version}{suffix}"
        archive, sig = root / name, root / f"{name}.minisig"
        if not archive.is_file() or not sig.is_file():
            print(f"update_feed: {name} or its signature is missing", file=sys.stderr)
            return 1
        platforms[key] = {
            "url": f"https://github.com/{repo}/releases/download/v{version}/{name}",
            "signature": sig.read_text(),
        }
    feed = {
        "version": version,
        "notes": f"https://github.com/{repo}/releases/tag/v{version}",
        "platforms": platforms,
    }
    (root / "latest.json").write_text(json.dumps(feed, indent=2) + "\n")
    print(f"update_feed: wrote {root / 'latest.json'} for {', '.join(platforms)}")
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 4:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    sys.exit(main(*sys.argv[1:]))
