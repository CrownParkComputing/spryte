#!/usr/bin/env bash
# Refresh the documentation the in-app Wiki embeds.
#
# crates/front/src/gui/wiki.rs include_str!s a set of the emulation core's
# documents so that what the app says and what the book says cannot drift.
# The documents are written and kept in the spryte-core repository; this
# copies the embedded set from a checkout of it into this tree (docs/ and
# CLEAN-ROOM.md), where wiki.rs finds them.
#
#   tools/sync-core-docs.sh [path-to-spryte-core]    default ../spryte-core
set -euo pipefail
cd "$(dirname "$0")/.."
core="${1:-../spryte-core}"
[ -d "$core/docs" ] || { echo "no spryte-core checkout at $core" >&2; exit 1; }
# The paths wiki.rs embeds, taken from wiki.rs itself.
grep -o 'include_str!("\.\./\.\./\.\./\.\./[^"]*")' crates/front/src/gui/wiki.rs |
  sed 's|.*\.\./\.\./\.\./\.\./||; s|")$||' | sort -u |
  while read -r f; do
    mkdir -p "$(dirname "$f")"
    cp "$core/$f" "$f"
  done
echo "synced $(grep -c 'include_str!' crates/front/src/gui/wiki.rs) embedded documents from $core"
