#!/bin/bash
# Profile-guided release build of the GUI and CLI front ends. A plain
# release build runs the Road Rash race at about 0.8x real time; this one
# holds 60 presented fields a second. Trains on three titles from the
# library, then builds into target/pgo. Install from
# target/pgo/x86_64-unknown-linux-gnu/release/.
set -e
cd "$(dirname "$0")/.."
L=${RETRO3DO_LIBRARY:-$HOME/3do-library}
W=$PWD/target/pgo; P=$W/profiles; mkdir -p $P $W/out; rm -f $P/*.profraw
R=$W/x86_64-unknown-linux-gnu/release
CARGO_TARGET_DIR=$W RUSTFLAGS='-Ctarget-cpu=native -Ctarget-feature=-avx -Cprofile-generate' cargo build --offline --release --target x86_64-unknown-linux-gnu -p retro3do-front --example av_probe 2>&1 | tail -1
i=0
for spec in 'Road Rash (USA)|18000' 'Killing Time (USA) (RE1)|1800' 'Road & Track Presents - The Need for Speed (USA, Europe)|2500'; do
  t=${spec%|*}; n=${spec#*|}; i=$((i+1))
  LLVM_PROFILE_FILE="$P/t$i-%m.profraw" RETRO3DO_AV_BENCH=1 "$R/examples/av_probe" "$L/bios/panafz1.bin" "$L/games/$t.chd" $n "$W/out/t$i" original 2>&1 | tail -2
  echo "trained $t"
done
# The attract run above never leaves Road Rash's movie and credits; the
# race is the heavy part. Play and A alternately through the title and
# menus start one, B rides it (times are guest seconds).
race=''
for t in 12 16 20 24 28 32; do race="$race$t:$t.4:play,$((t+2)):$((t+2)).4:a,"; done
LLVM_PROFILE_FILE="$P/race-%m.profraw" RETRO3DO_AV_BENCH=1 RETRO3DO_AV_PAD="${race}44:9999:b" "$R/examples/av_probe" "$L/bios/panafz1.bin" "$L/games/Road Rash (USA).chd" 12000 "$W/out/race" original 2>&1 | tail -1
echo "trained Road Rash race"
llvm-profdata merge --failure-mode=any -o $W/merged.profdata $P
CARGO_TARGET_DIR=$W RUSTFLAGS="-Ctarget-cpu=native -Ctarget-feature=-avx -Cprofile-use=$W/merged.profdata" cargo build --offline --release --target x86_64-unknown-linux-gnu -p retro3do-front --bin retro3do-gui --bin retro3do-front --example av_probe 2>&1 | tail -1
ls -la $R/retro3do-gui $R/retro3do-front
echo PGO-DONE
