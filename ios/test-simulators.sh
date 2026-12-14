#!/bin/bash
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
#
# Capture App Store screenshots and the preview video on one simulator.
#
# The app is egui, which exposes no UIKit accessibility, so the flows in
# ios/tests drive it by tapping points. Nothing here asserts anything about
# what is on screen: the pictures are the evidence and a person looks at
# them.
set -euo pipefail
cd "$(dirname "$0")/.."

app="${APP_PATH:-}"
bundle_id="${BUNDLE_ID:-com.crownparkcomputing.spryte}"
if [ -z "$app" ]; then
    app=$(find ios/build build /tmp/spryte-simulator -maxdepth 8 -name 'Spryte.app' -type d -print -quit 2>/dev/null || true)
fi
test -n "$app"
mkdir -p shots previews
maestro --version

find_device() {
    xcrun simctl list devices available --json | python3 -c '
import json, re, subprocess, sys
pattern = sys.argv[1]
devices = json.load(sys.stdin)["devices"]
for runtime in sorted(devices, reverse=True):
    for device in devices[runtime]:
        if re.search(pattern, device["name"]):
            print(device["udid"])
            sys.exit(0)
types = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "devicetypes", "--json"]))["devicetypes"]
device_type = next(t for t in types if re.search(pattern, t["name"]))
runtimes = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "runtimes", "--json"]))["runtimes"]
runtime = max((r for r in runtimes if r.get("isAvailable") and ".iOS-" in r["identifier"]),
              key=lambda r: tuple(int(x) for x in r["version"].split(".")))
print(subprocess.check_output(["xcrun", "simctl", "create", "Spryte-" + pattern,
                               device_type["identifier"], runtime["identifier"]], text=True).strip())
' "$1"
}

# The App Store preview video.
#
# Recorded in its own pass, after the screenshot flows, and never alongside
# them: a still taken while recordVideo is running comes back a two-colour
# frame, which passes every automatic check and is useless.
#
# Length is not controlled here. simctl writes the file when it is
# interrupted, so this records however long the flow takes and the result is
# trimmed to Apple's 15-30s window afterwards.
record_preview() {
    local udid="$1" prefix="$2"
    echo "Recording preview on $prefix"
    xcrun simctl io "$udid" recordVideo --codec h264 --force "previews/$prefix.mov" &
    local recorder=$!
    sleep 3                      # let the recorder attach before anything moves
    maestro --udid "$udid" test ios/tests/preview-video.yaml || \
        echo "::warning::preview flow failed on $prefix; keeping whatever was recorded"
    sleep 2
    # SIGINT, not SIGKILL: simctl finalises the movie on interrupt and leaves
    # a truncated, unplayable file on anything harsher.
    kill -INT "$recorder" 2>/dev/null || true
    wait "$recorder" 2>/dev/null || true
    ls -la "previews/$prefix.mov" || echo "::warning::no preview recorded for $prefix"
}

test_device() {
    local udid; udid=$(find_device "$1")
    local prefix="$2"
    echo "Testing $prefix on $udid"
    xcrun simctl boot "$udid" >/dev/null 2>&1 || true
    xcrun simctl bootstatus "$udid" -b
    xcrun simctl status_bar "$udid" override --time '9:41' --batteryState charged --batteryLevel 100
    xcrun simctl install "$udid" "$app"

    # A fresh simulator would open the first-run walkthrough, and real game
    # titles or artwork do not belong in a store listing. Seed the container
    # with invented, unplayable titles for the shelf and with the one setting
    # that says the walkthrough has been answered. Only the built-in demo is
    # ever booted.
    local data
    data=$(xcrun simctl get_app_container "$udid" "$bundle_id" data)
    mkdir -p "$data/Documents/games" "$data/Library/Application Support/Spryte"
    for title in \
        "Aurora Speedway (World)" \
        "Crystal Castle (World)" \
        "Orbital Garden (World)" \
        "Starlight Rescue (World)"; do
        : > "$data/Documents/games/$title.chd"
    done
    printf 'library = %s\n' "$data/Documents" > "$data/Library/Application Support/Spryte/launcher.conf"

    maestro --udid "$udid" test --test-output-dir "shots/$prefix-shots" \
        --format junit --output "shots/$prefix-shots.xml" ios/tests/store-shots.yaml

    if [ "$prefix" = ipad-13in ]; then
        maestro --udid "$udid" test --test-output-dir "shots/$prefix-portrait" \
            --format junit --output "shots/$prefix-portrait.xml" ios/tests/ipad-portrait.yaml
    fi

    record_preview "$udid" "$prefix"
    xcrun simctl shutdown "$udid"
}

if [ "$#" = 0 ]; then devices=(iphone-6.9in ipad-13in); else devices=("$@"); fi
for device in "${devices[@]}"; do
    case "$device" in
        iphone-6.9in) test_device 'iPhone 16 Pro Max' "$device" ;;
        ipad-13in) test_device 'iPad Pro 13-inch' "$device" ;;
        *) echo "Unknown device: $device" >&2; exit 1 ;;
    esac
done

# Export PNG pixels in the orientation XCTest records in their metadata.
"${SHOT_PYTHON:-python3}" ios/tests/normalise_shots.py shots "${devices[@]}"
