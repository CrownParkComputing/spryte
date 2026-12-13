#!/bin/bash
# Run every disc in the library headless with the pad mashed and report
# anything the core stopped on or could not answer. One line a disc:
# speed, stop reason, refused cels, unanswered maths commands.
#   tools/library-sweep.sh [advances] [probe]
# The probe defaults to the profile-guided build's av_probe. Results go to
# target/sweep/<disc>/; the exit status is the number of discs that failed.
cd "$(dirname "$0")/.."
L=${RETRO3DO_LIBRARY:-$HOME/3do-library}
N=${1:-12000}
P=${2:-target/pgo/x86_64-unknown-linux-gnu/release/examples/av_probe}
O=$PWD/target/sweep; rm -rf "$O"; mkdir -p "$O"
# A, Play and Up in turn from 15 guest seconds on, to leave attract loops.
pad=''
for t in $(seq 15 6 170); do pad="$pad$t:$t.3:a,$((t+2)):$((t+2)).3:play,$((t+4)):$((t+4)).3:up,"; done
n=0
for f in "$L"/games/*.chd; do
  g=$(basename "$f" .chd)
  (
    o=$O/$(echo "$g" | tr -c 'A-Za-z0-9\n' _); mkdir -p "$o"
    RETRO3DO_AV_BENCH=1 RETRO3DO_NVRAM_SEED_FILE=$PWD/crates/front/src/blank-nvram.bin \
      RETRO3DO_AV_PAD="${pad%,}" "$P" "$L/bios/panafz1.bin" "$f" "$N" "$o" original >"$o/out.txt" 2>"$o/err.txt"
    line=$(grep -ho 'realtime=[0-9.]*\|stopped: [A-Z][A-Za-z]*\|cel_refusals=[0-9]* maths_unimplemented=[0-9]*' "$o/out.txt" | tr '\n' ' ')
    error=$(grep -h '^Error' "$o/err.txt")
    if [ -z "$error" ] && echo "$line" | grep -q 'stopped: None cel_refusals=0 maths_unimplemented=0'; then s=ok; else s=FAIL; fi
    echo "$s | $g | $line$error" >"$o/summary.txt"
  ) &
  n=$((n+1)); [ $((n % 6)) = 0 ] && wait
done
wait
cat "$O"/*/summary.txt
exit "$(cat "$O"/*/summary.txt | grep -c '^FAIL')"
