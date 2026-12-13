#!/usr/bin/env bash
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
# C4 evidence: mount real .chd titles, resolve their root-level "LaunchMe"
# entry and execute that entry's own first instruction.
#
#   tools/c4-title-probe.sh [title.chd ...]
#
# With no arguments every convertible title in ~/3do-library/games is probed.
# The log is written to target/c4/title-probe.log.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p target/c4
log=target/c4/title-probe.log
: >"$log"

probe() {
    local path=$1
    printf '=== %s ===\n' "$path" | tee -a "$log"
    timeout 600 cargo run --offline -q -p retro3do-front --example title_probe -- "$path" 2>&1 |
        tee -a "$log"
    if [ "${PIPESTATUS[0]}" -ne 0 ]; then
        printf 'FAILED: %s\n' "$path" | tee -a "$log"
    fi
}

if [ "$#" -gt 0 ]; then
    for path in "$@"; do probe "$path"; done
else
    for path in "$HOME"/3do-library/games/*.chd; do
        [ -e "$path" ] || continue
        probe "$path"
    done
fi
echo "log: $log"
