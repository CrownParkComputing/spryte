#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
"""Emit the library listing rows of spec/compatibility.toml.

The list of titles that shipped is not written from memory: it is taken from
the public listing of 3DO software, section "Commercially released games".
This script fetches that page, cleans the wiki markup out of the table and
prints the [[title]] blocks, so that the vendored rows in the manifest can be
checked against the source rather than trusted.

    python3 tools/library-listing.py            # print the rows
    python3 tools/library-listing.py --count    # print the number of titles

It is not part of check.sh: the gate must not depend on the network. What the
gate checks is the manifest itself, and the manifest records where the list
came from and when it was taken.
"""
import re
import sys
import urllib.request

URL = "https://en.wikipedia.org/w/index.php?title=List_of_3DO_games&action=raw"
SECTION = "Commercially released games"
USER_AGENT = "cleanroom-3do-library/0.1 (compatibility table)"


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read().decode("utf-8")


def clean(cell):
    """The cell as plain text: no wiki markup, no links, no dates as templates."""
    cell = cell.strip()
    cell = re.sub(r"^\|\s*", "", cell)
    cell = re.sub(r'^(id="[^"]*"\s*)?', "", cell)
    cell = re.sub(r'^(style="[^"]*";?\s*)?', "", cell)
    cell = re.sub(r"^\|\s*", "", cell)
    cell = re.sub(r"\{\{sort\|[^|]*\|([^}]*)\}\}", r"\1", cell)
    cell = re.sub(r"\{\{dts\|([^}]*)\}\}", lambda m: m.group(1).replace("|", "-"), cell)
    cell = cell.replace("{{Unreleased}}", "Unreleased")
    cell = re.sub(r"<ref[^>]*/>", "", cell)
    cell = re.sub(r"<ref[^>]*>.*?</ref>", "", cell, flags=re.S)
    cell = re.sub(r"<sup>.*?</sup>", "", cell)
    cell = re.sub(r"\{\{small\|([^}]*)\}\}", r"\1", cell)
    cell = re.sub(r"<br\s*/?>", "; ", cell)
    cell = re.sub(r"\[\[([^\]|]*)\|([^\]]*)\]\]", r"\2", cell)
    cell = re.sub(r"\[\[([^\]]*)\]\]", r"\1", cell)
    cell = cell.replace("''", "").replace("'''", "")
    cell = re.sub(r"\{\{[^{}]*\}\}", "", cell)
    cell = re.sub(r"<[^>]+>", "", cell)
    cell = re.sub(r"\s+", " ", cell).strip().strip(";").strip()
    return cell


def date(text):
    """A release date as YYYY-MM-DD, or as much of it as the listing gives."""
    if text == "Unreleased":
        return None
    parts = text.split("-")
    try:
        if len(parts) == 3:
            return "%04d-%02d-%02d" % (int(parts[0]), int(parts[1]), int(parts[2]))
        if len(parts) == 2:
            return "%04d-%02d" % (int(parts[0]), int(parts[1]))
    except ValueError:
        pass
    return text


def rows(raw):
    """The listing's table rows, as dictionaries."""
    start = raw.find("== " + SECTION)
    end = raw.find("== ", start + 3)
    section = raw[start:end]
    out = []
    for chunk in section.split("|-"):
        cells = [line.strip() for line in chunk.split("\n") if line.strip().startswith("|")]
        if len(cells) != 7:
            continue
        fields = [clean(cell) for cell in cells]
        if not fields[0]:
            continue
        out.append(
            {
                "title": fields[0],
                "developer": fields[1],
                "publisher": fields[2],
                "released": date(fields[3]),
                "regions": [
                    name
                    for name, value in zip(("NA", "JP", "PAL"), fields[4:7])
                    if value != "Unreleased"
                ],
            }
        )
    return out


def toml_string(text):
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return '"%s"' % escaped


def emit(entries):
    for entry in entries:
        print("[[title]]")
        print("name = %s" % toml_string(entry["title"]))
        print("developer = %s" % toml_string(entry["developer"]))
        print("publisher = %s" % toml_string(entry["publisher"]))
        print("released = %s" % toml_string(entry["released"] or ""))
        print("regions = [%s]" % ", ".join(toml_string(r) for r in entry["regions"]))
        print('source = "listing"')
        print()


def main():
    entries = rows(fetch(URL))
    if "--count" in sys.argv:
        print(len(entries))
        return 0
    emit(entries)
    return 0


if __name__ == "__main__":
    sys.exit(main())
