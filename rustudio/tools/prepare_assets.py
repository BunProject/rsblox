#!/usr/bin/env python3
"""Prepare optional original fonts locally; never bundle them into the executable."""
import argparse
import hashlib
import io
import json
from pathlib import Path
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DEPLOYMENT = "version-2c6fd5e09aaf4cfa"
FONTS = {
    "content/fonts/BuilderSans-Regular.otf": "BuilderSans-Regular.otf",
    "content/fonts/BuilderSans-Bold.otf": "BuilderSans-Bold.otf",
    "content/fonts/BuilderSans-Medium.otf": "BuilderSans-Medium.otf",
    "content/fonts/BuilderSans-ExtraBold.otf": "BuilderSans-ExtraBold.otf",
    "ExtraContent/luapackages/Packages/_Index/BuilderIcons/BuilderIcons/Font/BuilderIcons-Regular.ttf": "BuilderIcons-Regular.ttf",
    "ExtraContent/luapackages/Packages/_Index/BuilderIcons/BuilderIcons/Font/BuilderIcons-Filled.ttf": "BuilderIcons-Filled.ttf",
}
PACKAGES = [
    ("content-fonts.zip", "21f2759a5148c427118911ae402be2a2def56f29bedbd33ace3ed2ed714422fb", "content/fonts/"),
    ("extracontent-luapackages.zip", "90cade7d69c9970a107f6df19cbf5a9115c3fe63fbd0d4065d534aca83c32883", "ExtraContent/luapackages/"),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path, help="An already assembled official client ZIP")
    parser.add_argument("--download-reference", action="store_true", help="Fetch the two checksum-pinned official 0.748 font packages")
    parser.add_argument("--output", type=Path, default=ROOT / ".rsblox/fonts", help="Flat font directory, such as .rsblox/fonts beside rsblox.exe")
    args = parser.parse_args()
    if args.archive is None and not args.download_reference:
        parser.error("Specify an archive or --download-reference")
    if args.archive is not None and args.download_reference:
        parser.error("Use an archive or --download-reference, not both")
    fonts = {}
    source = {}
    if args.archive is not None:
        with zipfile.ZipFile(args.archive) as archive:
            fonts = {filename: archive.read(path) for path, filename in FONTS.items()}
        source = {"archive": args.archive.name}
    if args.download_reference:
        source = {"deployment": DEPLOYMENT, "packages": []}
        for package, expected_hash, prefix in PACKAGES:
            address = f"https://setup.rbxcdn.com/{DEPLOYMENT}-{package}"
            with urlopen(address, timeout=30) as response:
                data = response.read()
            observed_hash = hashlib.sha256(data).hexdigest()
            if observed_hash != expected_hash:
                raise ValueError(f"Reference package checksum mismatch: {package}")
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                entries = {entry.filename.replace("\\", "/"): entry for entry in archive.infolist()}
                for path, filename in FONTS.items():
                    if path.startswith(prefix):
                        fonts[filename] = archive.read(entries[path.removeprefix(prefix)])
            source["packages"].append({"url": address, "sha256": observed_hash})
    args.output.mkdir(parents=True, exist_ok=True)
    for filename, data in fonts.items():
        destination = args.output / filename
        destination.write_bytes(data)
        print(f"Extracted {destination} ({len(data):,} bytes)")
    manifest = {"source": source, "fonts": {name: hashlib.sha256(data).hexdigest() for name, data in fonts.items()}}
    (args.output / "font-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
