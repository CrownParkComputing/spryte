# The two machines

One codebase, two products.

| | The standard 3DO | The enhanced 3DO |
|---|---|---|
| What it is | the machine the 3DO Company built | the same machine, as if it had been built today |
| What it is built from | the 3DO Company's own documents: the patents, the SDK headers, the address and hardware documents | the same corpus, plus this project's own presentation policy |
| What it runs | the original games | the original games, unchanged |
| What it shows | the picture the hardware drew | the same picture, larger and reconstructed for a modern display |
| How fast | as fast as the hardware was | as fast as the host allows, without changing anything the software can read |

## The rule

> The emulated hardware's behaviour is fixed. An optimisation may change how
> the work is done; it may never change what the hardware does.

The two profiles are one implementation of the machine. The **original**
profile performs every instruction and every cycle as the hardware does.
The **optimised** profile may skip work whose result no program can
observe, may run faster, and may present a larger, reconstructed picture.

## Comparing the desktop profiles

Road Rash, Need for Speed and Killing Time use the same disc and BIOS in both
profiles. In the NAS library frontend choose **Machine → Original** for
native-resolution cel detail. Choose **Machine → Optimised** to render supported MADAM
cels at 2×–4× their original pitch. At 1×, the desktop uses native cel detail,
applies field reconstruction when eligible and scales the picture for display. Settings → Video controls the same
saved choice. A profile switch applies to the running machine. Selecting a
rendering profile leaves host playback speed under its separate control.
The speed and picture choices behind it — overclock, frame generation,
fast forward and the 3D resolution — are in [Speed and picture settings](video-settings.md).

Both profiles reconstruct recognised shared 240-line framebuffer layouts
for display. The native weave remains available to capture tools through
`Machine::picture`. In the Playing view, presented FPS measures successful
distinct picture uploads per second of wall time. [Race checkpoint](state-of-the-machine.md#road-rash-motion-and-presented-fps-november-29-2026)

Both profiles use the guest's direct PCM at steady full speed. Regular
desktop playback can preserve pitch when the SDL input reserve runs low
during sustained slowdown. **Settings → System → Audio** can select direct
PCM for all speeds. [Desktop audio measurements](state-of-the-machine.md#road-rash-desktop-audio-under-load-november-29-2026)

In Playing view, Optimised reconstructs the picture at the physical size of
the 4:3 game area. For example, a 1920×1080 area has a 1440×1080 game image.
The cel scale controls source detail. The window controls output resolution.
For prerecorded movies, enlargement uses the decoded pixels on the disc.
Killing Time's sampled intro uses the corrected shared DSPP decode path.
[Retail evidence](state-of-the-machine.md#killing-time-intro-decoding-november-29-2026)

The Opera display interpolator generated subpixels from framebuffer data and
neighbouring pixel positions. The Optimised cel surface and modern display
size are host rendering choices. [Original display-interpolation patent](https://3dodev.com/_media/documentation/patents/wo09410679a1_-_resolution_enhancement_for_video_display_using_multi-line_interpolation.pdf)

### Original Vulkan upload checkpoint, November 29

Original keeps the CPU-visible framebuffer and native scanout authoritative.
The desktop Vulkan path uploads one row of each verified identical pair and
draws with nearest sampling at the full logical 4:3 size. True interlace,
mixed fields, other backends and the CPU texture fallback use full-height
images. The architecture comparison used this project's local PSX-Core
README and `hw.rs`. The implementation comes from this project's existing
3DO presenter and Vulkan upload path.

In a 52-second Road Rash replay, 2,745 of 2,754 fields qualified. The
320×480 upload fell from 614,400 to 307,200 bytes per qualifying field and
the replay's upload total fell 49.8%. RTX 3060 Vulkan readback matched
the full-height draw byte for byte for two Road Rash frames and synthetic
patterns at 11 viewport and DPI combinations, including odd viewport sizes.
SwiftShader also matched. The GUI presentation path kept the logical size
and pixels through seven changes between full and compact uploads.

The fixed-array converter cut median steady-state full-height RGB-to-RGBA
packing from 140 to 29 microseconds at 320×480. Equal-workload RTX offscreen
upload and draw in a development build took a median 841 microseconds with
the full texture and 807 microseconds with the compact texture. Those
measurements cover the host conversion and offscreen draw.

Both matched 960×720 desktop runs completed 52 guest seconds in Original at
1× with stock audio, and during race seconds 25–49 the control ran at
77.99% of stock clock and the updated build at 78.96%. The screenshots at
25, 38 and 49 guest seconds read 24.8, 23.9 and 23.5 presented FPS for the
control and 25.1, 24.9 and 23.8 for the update. The SDL counts measure
running submissions that found zero input bytes queued, 957 of 2,880 for
the control and 912 of 2,880 for the update. The 3DO cleanroom replay
traces and screenshots are archived on the NAS under
`emulator/diagnostics/2026-11-29-vulkan-stock-rendering`.

#### Per-repaint diagnostics

Set `RETRO3DO_REPAINT_CENSUS` to a new CSV path before launching the GUI to
sample regular-speed repaints. Divide `guest_cycles_after` by 12,500,000 to
select a guest-time interval. Filter on `view=Playing` when interpreting
presentation records. `fields_completed` counts every publication in
the repaint, and `presented_latest_field` is filled only when a new latest
field was uploaded and drawn. `publication_reset` marks a restarted counter.

`catch_up_us` measures the catch-up loop and audio service. `elapsed_us`
covers the application repaint callback. A `host_budget` exit means the
budget was reached after a quantum with a field ready, so the measured time
can exceed the budget. `queued_audio_bytes` samples SDL input bytes at the
end of a repaint and is blank when the stream is unavailable. A separate
pre-submit trace is needed to observe an empty queue before submission.

### Stock release build with profile-guided optimisation

Build from the source named in the diagnostics `source-commit.txt`.
In a disposable checkout, copy the archived `pgo/bench_dsp.rs` to
`crates/front/examples/bench_dsp.rs`. The inputs directory needs the FZ-1
BIOS under `bios/`, the three CHDs under `games/`, and the replay's
`nvram-seed.bin`. The recorded toolchain was rustc 1.99.1 with LLVM
23.1.1 and `llvm-profdata` 23.1.5. Use the same target directory and
native CPU setting for the instrumented and optimised builds.

```sh
pgo_work=/path/to/private/stock-pgo
pgo_assets=/path/to/local/3do-inputs
pgo_build="$pgo_work/build"
pgo_profiles="$pgo_work/profiles-final"
pgo_profile="$pgo_work/three-title.profdata"
pgo_release="$pgo_build/x86_64-unknown-linux-gnu/release"
mkdir -p "$pgo_profiles"

CARGO_TARGET_DIR="$pgo_build" RUSTFLAGS='-Ctarget-cpu=native -Cprofile-generate' \
  cargo build --release --target x86_64-unknown-linux-gnu -p retro3do-front \
  --example bench_dsp --example av_probe

LLVM_PROFILE_FILE="$pgo_profiles/race-%m.profraw" \
  "$pgo_release/examples/bench_dsp" "$pgo_work/results/train-race/timing-only" \
  race 50 "$pgo_assets"
for pgo_title in 'Killing Time (USA) (RE1)' 'Road & Track Presents - The Need for Speed (USA, Europe)'; do
  LLVM_PROFILE_FILE="$pgo_profiles/$pgo_title-%m.profraw" RETRO3DO_AV_BENCH=1 \
    RETRO3DO_NVRAM_SEED_FILE="$pgo_assets/nvram-seed.bin" \
    "$pgo_release/examples/av_probe" "$pgo_assets/bios/panafz1.bin" \
    "$pgo_assets/games/$pgo_title.chd" 1800 "$pgo_work/results/$pgo_title" original
done

llvm-profdata merge --failure-mode=any -o "$pgo_profile" "$pgo_profiles"
CARGO_TARGET_DIR="$pgo_build" RUSTFLAGS="-Ctarget-cpu=native -Cprofile-use=$pgo_profile" \
  cargo build --release --target x86_64-unknown-linux-gnu -p retro3do-front \
  --bin retro3do-gui --bin retro3do-front
```

The November 29 headless comparison reached 0.988× and 1.056× real time
in the Road Rash race interval. The visible replay with app capture
enabled reached 0.930×. [Measurements and guest comparison](state-of-the-machine.md#stock-clock-release-performance-november-29-2026)

### Road Rash replay, November 29

An 18-second headless comparison ran Original, Optimised at 1× and Optimised
at 2× with the FZ-1 BIOS, Road Rash disc and archived NVRAM seed. All three reached
225,017,355 CPU cycles. The 716 native field records, final DRAM and VRAM,
DSP program and 793,861 stereo PCM frames matched byte for byte. Of the
PCM frames, 352,983 had signal. This compares guest outputs and timing.
On this host the three headless runs took 11.90, 12.10 and 12.06 seconds
respectively. At that checkpoint, moving edges in the movie showed horizontal combing.

To repeat, run each profile from the checkout with a separate output
directory. The probe records native scanout for comparison. The GUI
shows the reconstructed output.

```sh
library=<library>
export RETRO3DO_NVRAM_SEED_FILE="$library/emulator/diagnostics/2026-11-28/nvram-seed.bin"
mkdir -p target
out=$(mktemp -d "$PWD/target/profile-comparison.XXXXXX")
for run in original-1 optimised-1 optimised-2; do
  RETRO3DO_AV_STATE=1 cargo run --offline --release -p retro3do-front --example av_probe -- \
    "$library/bios/panafz1.bin" "$library/games/Road Rash (USA).chd" 1800 "$out/$run" "${run%-*}" "${run#*-}"
done
for run in optimised-1 optimised-2; do
  for file in frames.csv audio.wav dram.bin vram.bin dspp-program.bin; do
    cmp "$out/original-1/$file" "$out/$run/$file" || exit 1
  done
done
```

### Road Rash movie fields and playback, November 29

Fields 356–411 of the Road Rash replay contained 14 transitions with alternate
rows from different movie pictures. Each new field matched both parities of
the next delivery exactly. The movie changed every four NTSC field periods
in this passage, about 15 source pictures per second.

In that build, Optimised repeated the newly scanned rows when the immediately preceding
delivery contained identical paired rows and the surface, geometry and field
sequence agree. It preserves all subrows contributed by internally scaled cels.
A 480-line band in either field disables the operation. Successive unpaired
fields retain their separate detail. Two interlaced 240-line buffers can also
follow a flat picture, so that first transition is ambiguous. Original displayed
the native weave in that comparison. The later race checkpoint tracks scanout
layouts in both profiles. The Opera Specification §§3.5.3–3.5.4 and
§3.15.5 describe the two field-storage methods. Table II of the original
display-list patent documents the per-band control.
[Display-list patent](https://patents.google.com/patent/US5502462A/en)

In the same 56 deliveries, Optimised corrected all 14 split pictures. Each
matched the following complete picture byte for byte. The other 42 deliveries
and all 56 Original pictures matched the previous build. Capture both surfaces
by prefixing the probe command above with `RETRO3DO_AV_FIELDS=356:411`.
Compare `host-00358.ppm` with `native-00359.ppm` for the first transition.

Each 18-second replay produced 793,861 stereo frames at 44,100 Hz. Native
field records (716 Road Rash, 715 Need for Speed, 795 Killing Time), stereo
WAVs, final DRAM, VRAM and DSP program matched the previous Original build
for the same title. Both channels carried signal in all three replays.
Panasonic documents the separate 16.9344 MHz audio crystal and stereo DAC.
[FZ-1 Technical Guide §§1-1, 3-1-8](https://3dodev.com/_media/documentation/manuals/panasonic_fz-1_-_technical_guide_us.pdf)
· [FZ-1 Service Manual §§1–2](https://3dodev.com/_media/documentation/manuals/panasonic_fz-1_-_service_manual_ca_eu.pdf)

Scanout reuses the fetched pixel row and published RGB allocation. It writes
interpolated pixels straight into the working frame. Four capture-free,
CPU-pinned Original runs alternated previous/current/current/previous on the
same 18-second Road Rash input. The previous times were 11.22 and 11.06 s.
The current times were 11.20 and 11.26 s. Throughput was comparable.

A separate capture-free pass measured the current Original and Optimised
2× profiles on the same pinned CPU. The figures are guest seconds per
wall second during the 18-second intros.

| Disc | Original | Optimised 2× |
|---|---:|---:|
| Road Rash | 1.60× | 1.53× |
| Need for Speed | 1.63× | 1.39× |
| Killing Time | 1.27× | 1.30× |

This checkpoint used a 75 ms re-prime when a running SDL input queue
emptied. [The desktop audio continuity change](state-of-the-machine.md#road-rash-desktop-audio-continuity-november-29-2026)
supersedes that playback policy. A paced Road Rash replay inserted three 150 ms sleeps, after PCM
submissions 800, 1400 and 2000. Across the next 26 submissions after each
stall, the old SDL dummy-device run submitted to an empty, running stream
4, 3 and 4 times. The new run paused and refilled each time. The corresponding
counts were 0, 0 and 0. The current regression checks the startup threshold
and that playback stays active after SDL consumes the queued input.
Run it with `SDL_AUDIO_DRIVER=dummy cargo test -p retro3do-front --lib drain_audio_from_runner_and_push_to_sdl3_stream_buffer`.

A second run used the real PipeWire device, muted for this measurement, with
no deliberately inserted stalls. It advanced Road Rash 26.00 guest seconds
in 26.66 wall seconds. After the first second, two empty queues triggered
refills. Among 2,876 submissions made while playing, the median queued audio
was 53.7 ms and the minimum was 8.0 ms. This measured queue delivery. Audible
quality and video-to-audio alignment still need longer in-game checks.

## The invariant

A golden trace captured from a real FZ-1 must replay identically under
both profiles. The optimisation changes the timing; the trace must not
notice. So every optimisation arrives with a trace that passes in both
modes — or it is a divergence, not an optimisation.

Where a difference *is* observable, it is declared: in
[the ledger](ledger.md), and in [the compatibility list](compatibility.md).

## What "as if it was built today" means

The enhanced 3DO is the standard 3DO with a presentation layer, not a
different machine. It may present the picture at an integer multiple of
the hardware's width, reconstruct that larger picture with a filter, and
correct the presented colours for the display they are presented on. It may
not change the picture the program drew, the colours the program chose, the
timing the program sees, or anything else it can read.

## Declared upgrades

Where the hardware forced a compromise — dithering, colour banding, dropped
frames, a low decode rate — the optimised profile is allowed to lift it. Each
lift is declared in the ledger as project policy rather than hardware
behaviour, and each has a row of its own:

| Lift | What it does | Row |
|---|---|---|
| Dither | averages a one-pixel checkerboard out of the decoded native frame | [`enhance.dither`](ledger/enhance.md#enhance.dither) |
| Colour banding | blends a discrete quantised colour step into a gradient | [`enhance.banding`](ledger/enhance.md#enhance.banding) |
| Frame rate | inserts blended frames between the frames the machine produced | [`enhance.framerate`](ledger/enhance.md#enhance.framerate) |
| Video rate | shows a decoded video sequence at a raised rate | [`enhance.videorate`](ledger/enhance.md#enhance.videorate) |

They change the host picture and the host cadence only. What the machine
holds and what a program can read — VRAM, registers, emulated timing — is
unchanged, and the original profile remains the reference the optimised one
is diffed against.

## Neither product looks at another emulator

The standard 3DO is built from the corpus alone. The enhanced 3DO's
presentation is new work by this project, specified in this repository —
in the briefs, in the ledger rows and in the
[clean-room policy](clean-room.md) — not taken from anybody's
implementation. An implementer of an enhancement is held to the same
quarantine as an implementer of a routine.
