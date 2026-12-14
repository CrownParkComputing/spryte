#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
"""Export the actual displayed orientation of simulator PNGs for App Store.

The sizes Apple accepts come from the device, not from the app: 2868x1320
for the 6.9-inch iPhone and 2752x2064 for the 13-inch iPad. A shot taken
sideways has exactly the right pixel count and passes every automatic
check, so the orientation is taken from the file's own metadata and never
inferred from its dimensions.
"""
import argparse
import pathlib

from PIL import Image, ImageOps

LANDSCAPE = {"iphone": (2868, 1320), "ipad": (2752, 2064)}

# The shots each device family is expected to produce, in the order they
# are taken.
SHOTS = {
    "iphone": ["01-shelf", "02-case", "03-demo", "04-pad", "05-settings"],
    "ipad": [
        "01-shelf",
        "02-case",
        "03-demo",
        "04-pad",
        "05-settings",
        "06-portrait-shelf",
        "07-portrait-demo",
    ],
}


def family(prefix):
    return "iphone" if prefix.startswith("iphone") else "ipad"


def export(root, prefixes):
    for prefix in prefixes:
        kind = family(prefix)
        landscape = LANDSCAPE[kind]
        destination = root / "store" / prefix
        destination.mkdir(parents=True, exist_ok=True)
        for name in SHOTS[kind]:
            candidates = [
                p for p in root.rglob(name + ".png")
                if p.relative_to(root).parts[0].startswith(prefix)
            ]
            assert len(candidates) == 1, (prefix, name, candidates)
            with Image.open(candidates[0]) as source:
                image = ImageOps.exif_transpose(source).convert("RGB")
                expected = landscape[::-1] if "portrait" in name else landscape
                assert image.size == expected, (candidates[0], image.size, expected)
                image.save(destination / (name + ".png"), format="PNG")
                print(prefix, name, image.size)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=pathlib.Path)
    parser.add_argument("prefixes", nargs="+")
    args = parser.parse_args()
    export(args.root, args.prefixes)
