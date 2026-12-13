#!/usr/bin/env bash
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
#
# C5 evidence run: boot a title from its own disc image, headless, and report
# what the machine actually did.
#
#   tools/c5-title-boot.sh <rom> <disc> <outdir> [frames] [profile] [keep]
#
# The launcher runs the caller's BIOS and disc with no intervention; the
# analysis then reports where the captured sequence stopped changing and
# keeps that frame, if there is one. Nothing here reads or names the ROM or
# disc contents: the report is the machine's own observations.
#
# The output directory must not exist: the launcher never overwrites a
# captured frame, so a stale capture is removed by the caller, not by a
# script that guesses.
set -euo pipefail

REPO=$(cd "$(dirname "$0")/.." && pwd)
cd "$REPO"

ROM=${1:?usage: c5-title-boot.sh <rom> <disc> <outdir> [frames] [profile] [keep]}
DISC=${2:?usage: c5-title-boot.sh <rom> <disc> <outdir> [frames] [profile] [keep]}
OUT=${3:?usage: c5-title-boot.sh <rom> <disc> <outdir> [frames] [profile] [keep]}
FRAMES=${4:-600}
PROFILE=${5:-original}
KEEP=${6:-}

if [ -e "$OUT" ]; then
  echo "c5-title-boot: $OUT already exists; remove it or choose another" >&2
  exit 2
fi
mkdir -p "$OUT"

echo "== boot: rom $ROM; disc $DISC; profile $PROFILE; frames $FRAMES"
# A machine that stops is an outcome, not a script error: the frames it
# captured are still the evidence, so the analysis runs either way.
launch=0
cargo run -q -p retro3do-front --bin retro3do-front -- \
  --rom "$ROM" --disc "$DISC" --profile "$PROFILE" --speed faster \
  --headless "$OUT" --frames "$FRAMES" || launch=$?
echo "== launcher exit: $launch"

echo "== captured frames: $OUT"
if [ -n "$KEEP" ]; then
  cargo run -q -p retro3do-harness --example c5-title-boot -- --dir "$OUT" --copy "$KEEP"
else
  cargo run -q -p retro3do-harness --example c5-title-boot -- --dir "$OUT"
fi
