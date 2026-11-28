#!/usr/bin/env python3
"""Extract optional reference fonts from an official local Roblox client ZIP.

No proprietary content is bundled into rsblox's source or executable.
"""
import argparse
from pathlib import Path
import zipfile

ROOT = Path(__file__).resolve().parents[1]
FONTS = {
    "content/fonts/BuilderSans-Regular.otf": "BuilderSans-Regular.otf",
    "content/fonts/BuilderSans-Bold.otf": "BuilderSans-Bold.otf",
    "content/fonts/BuilderSans-Medium.otf": "BuilderSans-Medium.otf",
    "content/fonts/BuilderSans-ExtraBold.otf": "BuilderSans-ExtraBold.otf",
    "ExtraContent/luapackages/Packages/_Index/BuilderIcons/BuilderIcons/Font/BuilderIcons-Regular.ttf": "BuilderIcons-Regular.ttf",
    "ExtraContent/luapackages/Packages/_Index/BuilderIcons/BuilderIcons/Font/BuilderIcons-Filled.ttf": "BuilderIcons-Filled.ttf",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    output = ROOT / ".rsblox/fonts"
    with zipfile.ZipFile(args.archive) as archive:
        # Resolve every expected entry before writing anything.
        entries = [(archive.getinfo(source), filename) for source, filename in FONTS.items()]
        output.mkdir(parents=True, exist_ok=True)
        for entry, filename in entries:
            destination = output / filename
            destination.write_bytes(archive.read(entry))
            print(f"Extracted {destination.relative_to(ROOT)} ({entry.file_size:,} bytes)")


if __name__ == "__main__":
    main()
