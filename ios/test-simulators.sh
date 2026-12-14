#!/bin/bash
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
#
# Capture App Store screenshots and the preview video on one simulator.
#
# The app drives itself with RETRO3DO_SCRIPT and captures its own viewport:
# egui has no UIKit accessibility tree, and XCTest's screenshots are of the
# springboard rather than the scene this app draws. simctl still records the
# preview from the real display. Nothing here asserts anything about what is
# on screen: the pictures and film are the evidence and a person looks at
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

rotate_device() {
    local udid="$1" orientation="$2" flow="$3"
    # devicectl's simulator rotation spends minutes reaching its own timeout
    # on the Xcode 26 runners and then fails. Maestro's first driver startup
    # is slow but deterministic.
    echo "Rotating $udid to $orientation"
    maestro --udid "$udid" test "ios/tests/$flow"
}

launch_script() {
    local udid="$1" script="$2" shot_dir="$3" log="$4"
    xcrun simctl terminate "$udid" "$bundle_id" >/dev/null 2>&1 || true
    if ! env \
        SIMCTL_CHILD_RETRO3DO_SCRIPT="$script" \
        SIMCTL_CHILD_RETRO3DO_SHOT_DIR="$shot_dir" \
        xcrun simctl launch --terminate-running-process \
        --stdout="$shot_dir/$(basename "$log").stdout" \
        --stderr="$shot_dir/$(basename "$log").stderr" \
        "$udid" "$bundle_id" >"$log" 2>&1; then
        cat "$log"
        echo "::error::could not launch $bundle_id on $udid"
        return 1
    fi
    cat "$log"
}

collect_unified_log() {
    local udid="$1" path="$2"
    xcrun simctl spawn "$udid" log show --style compact --last 4m \
        --predicate 'process == "Spryte"' >"$path" 2>&1 || true
}

copy_shots() {
    local prefix="$1" shot_dir="$2"
    mkdir -p "shots/$prefix-inapp"
    cp "$shot_dir"/*.png "shots/$prefix-inapp/" 2>/dev/null || true
    cp "$shot_dir"/*.stdout "$shot_dir"/*.stderr shots/ 2>/dev/null || true
    ls -la "shots/$prefix-inapp"
}

capture_landscape() {
    local udid="$1" prefix="$2" data="$3"
    local shot_dir="$data/Documents/shots"
    mkdir -p "$shot_dir"
    rm -f "$shot_dir"/*.png 2>/dev/null || true
    rotate_device "$udid" landscapeLeft orient-landscape.yaml

    # The console's opening show ends into the shelf; the case, the demo's
    # drawer load, play with the pad, and settings follow on the script clock.
    local script='7:shot:01-shelf;7.8:case:Aurora;10:shot:02-case;11:load:Demo;19.5:shot:03-demo;20.2:pad:Right;21.2:release;22:shot:04-pad;23:settings:controller;25:shot:05-settings;26:close'
    launch_script "$udid" "$script" "$shot_dir" "shots/$prefix-launch.log"
    ( sleep 20; xcrun simctl io "$udid" screenshot "shots/$prefix-external.png" >/dev/null 2>&1 || true ) &
    local outside=$!
    sleep 28
    xcrun simctl terminate "$udid" "$bundle_id" >/dev/null 2>&1 || true
    collect_unified_log "$udid" "shots/$prefix-launch.unified"
    wait "$outside" 2>/dev/null || true
    copy_shots "$prefix" "$shot_dir"
}

capture_ipad_portrait() {
    local udid="$1" prefix="$2" data="$3"
    local shot_dir="$data/Documents/shots"
    mkdir -p "$shot_dir"
    rm -f "$shot_dir"/*.png 2>/dev/null || true
    rotate_device "$udid" portrait orient-portrait.yaml

    local script='7:shot:06-portrait-shelf;8:load:Demo;17.5:shot:07-portrait-demo;18.5:close'
    launch_script "$udid" "$script" "$shot_dir" "shots/$prefix-portrait-launch.log"
    sleep 20
    xcrun simctl terminate "$udid" "$bundle_id" >/dev/null 2>&1 || true
    collect_unified_log "$udid" "shots/$prefix-portrait-launch.unified"
    copy_shots "$prefix" "$shot_dir"
}

# The App Store preview video.
#
# Recorded in its own pass, after the screenshot captures, and never alongside
# them: a still taken while recordVideo is running can come back a two-colour
# frame. Length is not controlled exactly here. simctl writes the file when it
# is interrupted, so the result is trimmed to Apple's 15-30s window afterwards.
record_preview() {
    local udid="$1" prefix="$2" data="$3"
    local shot_dir="$data/Documents/shots"
    mkdir -p previews "$shot_dir"
    rm -f "previews/$prefix.mov"
    echo "Recording preview on $prefix"
    # Bash starts non-interactive background jobs with SIGINT ignored, and
    # simctl only finalises the movie on SIGINT. Reset the disposition in the
    # child or the kill below is a no-op and this step never finishes.
    ( trap - INT; exec xcrun simctl io "$udid" recordVideo --codec h264 --force "previews/$prefix.mov" ) &
    local recorder=$!
    sleep 3                      # let the recorder attach before anything moves

    # Shelf and machine first, then the demo going in, movement on the d-pad,
    # and A, B and C. The pad actions latch until release.
    local script='6.8:load:Demo;16.5:pad:Right;19.5:release;20:pad:A;22:release;22.5:pad:B;24:release;24.5:pad:C;26:release;27:close'
    launch_script "$udid" "$script" "$shot_dir" "shots/$prefix-preview-launch.log" || true
    sleep 29
    xcrun simctl terminate "$udid" "$bundle_id" >/dev/null 2>&1 || true
    collect_unified_log "$udid" "shots/$prefix-preview-launch.unified"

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

    if [ "$prefix" = ipad-13in ]; then
        capture_ipad_portrait "$udid" "$prefix" "$data"
    fi
    capture_landscape "$udid" "$prefix" "$data"
    record_preview "$udid" "$prefix" "$data"
    xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true
}

if [ "$#" = 0 ]; then devices=(iphone-6.9in ipad-13in); else devices=("$@"); fi
for device in "${devices[@]}"; do
    case "$device" in
        iphone-6.9in) test_device 'iPhone 17 Pro Max' "$device" ;;
        ipad-13in) test_device 'iPad Pro 13-inch' "$device" ;;
        *) echo "Unknown device: $device" >&2; exit 1 ;;
    esac
done

# Export PNG pixels in the orientation their capture metadata records.
"${SHOT_PYTHON:-python3}" ios/tests/normalise_shots.py shots "${devices[@]}"
