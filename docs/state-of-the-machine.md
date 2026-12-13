<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Where the machine stands

## Library sweep and new readings, December 5, 2026

Thirty-four disc images were run headless with the pad pressed; 33 run
without the core stopping and one image file is damaged. Getting there
added the 3x3 multiply with divide (Alone in the Dark's polygons), the 4x4
multiply (BattleSport), the CLIO noise read, MARIA cels and packed lines
that run out of data (Starblade), DOVER 01 (Shock Wave), BPP code 0 (Super
Street Fighter II Turbo, Syndicate) and the S forms of MOVS PC and LDM in
User mode (Star Fighter). Several of these are readings of silent
documents. `tools/library-sweep.sh` repeats the run.

## Killing Time intro decoding, November 29, 2026

The DSPP input register returns the word already held in EIRAM. The FIFO
can refill that slot after the DSP reads it. WO 94/16383 pp.22–24 describes
this handoff. Killing Time primes four channels with one discarded read
each before loading its codebook or decoding any pixels. Returning the
next FIFO word on those priming reads discarded the first word of every
source parcel and displaced the entire lookup table by one word.

The project's CHD reader matched all three compressed parcels for each
of 117 complete movie frames in the corrected replay to the retail disc.
The first frame starts at LBA 495,
byte 116. Input channels 2 and 1 carry 6,144 bytes apiece, and channel 0
carries 1,536 bytes. Each four-bit index expands high nibble first to one
16-bit word through the guest's codebook. Its alternating entries serve
the two luma outputs and the chroma output. Across the first 45 frames
of the baseline, all 1,243,620 overlapping output words matched the
independent decode after shifting both the source and the codebook by one
word. With the EIRAM hold corrected, all 3,234,816 output words matched
the independent decode from their first word onward, using both original
codebook lanes.

An 18-second Original replay used a Panasonic FZ-1 BIOS, the USA RE1 CHD
and a copied NVRAM seed. Native frames 180 and 240 show the sea and
castle. Frames 300 and 360 show the portrait, map and aircraft with the
reconstructed colours. The same replay delivered 793,861 stereo frames,
with 429,810 nonzero. The stereo waveform aligned to the baseline with
a two-sample delay and per-channel correlation above 0.9999999998. The
fixture-free machine test uploads a small DSPP
program through CLIO and primes two distinct DMA inputs before interleaving
them into one OMA output. It reproduces the discarded first words on
`ebe0ae0` and transfers them in the corrected execution.
[DSPP input refill brief](../agents/briefs/087-dspp-eiram-refill.md)

## Stock-clock release performance, November 29, 2026

The corrected Original release was built with a native CPU target and a
profile trained on Road Rash, Killing Time and Need for Speed. The Road
Rash headless benchmark measured guest seconds 25–49 at the stock
12.5 MHz clock. CPU time is user plus system time.

| Release and run | Wall seconds | CPU seconds | Guest seconds per wall second |
| --- | ---: | ---: | ---: |
| Plain release | 30.122 | 29.06 | 0.797× |
| Profile-guided release, run A | 24.289 | 24.15 | 0.988× |
| Profile-guided release, run B | 22.730 | 22.62 | 1.056× |

The 50-second headless fidelity comparison matched 2,634 native and
presented field records, all 2,205,003 stereo sample frames (aggregate
PCM hash `d6713beeaf2ebf00`), final guest state and counters. The separately
measured visible desktop race took 25.817 wall seconds for the same
24 guest seconds (0.930×) while reading back the egui viewport twice per
wall second. The app drew 683 latest fields during the interval (26.46 per
wall second). That count measures app draws, and the capture run leaves
the uncaptured desktop interval unmeasured on this release.
Over the same 25.817 seconds, SDL's queue was nonempty at all 1,442
pre-submit checks, and the PipeWire monitor recorded zero exactly silent
stereo samples. Other forms of audio distortion remain unmeasured.
[Build recipe](two-products.md#stock-release-build-with-profile-guided-optimisation)

## Road Rash intermittent blackout investigation, November 29, 2026

The reported blackout affected the game picture while the menus and
desktop stayed visible. In a separate saved desktop capture at guest
cycle 476,519,167, exact black also covered the app menu and status area.
The app census recorded continued field publication and a picture draw.
The crop covers a desktop region and leaves the failing render stage
unidentified. Two other replays at that marker show the race.

The FZ-1 headless replay used the same guest-time steering rules. At
cycle 476,519,166 all 153,600 pixels had nonzero RGB in both the native
and host-ready picture. Extending the throttle and alternating steering
to 180 seconds produced 9,291 fields per representation across guest
seconds 25–180. The HUD-free scene, sky and road areas never reached 90%
of pixels at luma ≤16/255 in either representation. Peak shares were
20.82% in the scene, 16.33% in the sky band and 19.70% in the road band.
All 94 sampled app readbacks in the visible desktop replay had lit
centres. Four captures in a separate headless Gamescope GUI run were
also lit. These runs did not reproduce the reported game-only blackout.

## Road Rash desktop pacing experiment, November 29, 2026

The installed binaries come from `9dc3c37`. The experimental branch
`research/road-rash-field-pacing-20261129` adds deadline-based script
wakeups at `04c6f59` and a bounded frontend worker at `2e2ab46`. The
worker advances one stock-clock emulation quantum while the normal GUI
submits the preceding field. Both modes use the same emulated ARM60 and DSPP.

The comparison used the regular Original-profile GUI, a private Gamescope
display and SDL's dummy audio device. In guest seconds 25–40 both modes
drew all 899 fields. Returning to the GUI after each field on the main
thread reached 37.55 draws per wall second at 62.72% of stock speed. The
worker reached 56.00 at 93.52%. Over guest seconds 25–49, the worker drew
all 1,439 fields at 56.61 per wall second and 94.51% of stock speed.
All 1,780 sampled pre-submit audio queues contained data. One submission
gap lasted 386 ms. An earlier run with continuous script wakeups reached
60.13 draws per wall second. Sustained 60 FPS and physical-display playback
with this worker remain unverified.

The NAS archive `emulator/diagnostics/2026-11-29-road-rash-field-pacing`
contains the experiment sources, timings and a 20-second clip from the
installed build's visible race. The clip pairs the emulator's recorded
stereo stream with two viewport pictures per second. Two further DSP
experiments preserved the field and PCM hashes but gave inconsistent
timing gains in repeat runs. Their patches and benchmark records are
archived there.

## Road Rash desktop audio under load, November 29, 2026

The Original race's direct playback submitted continuous signed stereo at
44.1 kHz. In a diagnostic run, all 2,455,888 stereo frames in the common guest
DAC and accepted SDL capture matched exactly after conversion to float32.
During guest seconds 25–49, the submitted stream had no simultaneous zero
samples or adjacent-sample jumps above 0.5 full scale. The PipeWire stream
monitor contained 17.29% digital silence, 1,056 silent spans of at least
1 ms and 18 jumps above 0.5. SDL's input queue was empty before 1,144 of
2,878 submissions. The recording samples the app's stream on the desktop.

The same diagnostic executable with pitch preservation enabled completed
that interval in 37.49 wall seconds, compared with 32.56 for direct
playback. All 1,636 SDL submissions found queued input. The monitor had
zero digital silence and zero jumps above 0.5. Exact grain matches on the
same guest DAC clock put native field completion about 62 guest ms ahead
of audio with pitch preservation and about 16 ms ahead with direct
playback. These estimates use the recorder launch time and precede
compositor and display scanout delay.
Both runs primed with about 80 ms of guest PCM. A heavily loaded adaptive
run advanced 24 guest seconds in 53.83 wall seconds and still had gaps.

The direct replay exited 708 of 753 Playing repaints at the host budget and
45 at its deadline. The adaptive replay exited 210 of 928 repaints after
one field was ready near the deadline. It delivered 886 newest fields
and coalesced 555 earlier fields, compared with 753 and 685 for direct
playback. Field delivery and guest progress therefore measured different
effects of this playback change.

Regular desktop playback now enables pitch preservation by default in
both profiles. An explicit `pitch_fallback = false` selects unmodified
PCM. At sustainable speed the default also uses direct PCM. The adaptive
path stretches the sound on the desktop after the DAC when the guest
falls behind, keeping the guest clock and generated samples intact. The
host tests cover settings migration, raw playback and recovery, and audio
reset on profile and speed changes. The synthetic Runner replay matches
five field boundaries, both picture paths and all stereo samples when
host batch sizes and drain schedules differ.

Two runs of the final release used the same FZ-1 BIOS, CHD, NVRAM seed,
guest-time steering script and 960 × 720 window in Original. With direct
PCM selected, guest seconds 25–49 took 33.70 wall seconds. The default
with the setting absent took 33.79. Monitor silence went from 19.62% to
0.047%. Silent spans of at least 1 ms fell from 1,146 to one, and the
largest remaining span was 15.87 ms. Jumps above 0.5 fell from 34 to zero.
Empty SDL input checks fell from 1,205 of 2,878 to one of 1,507. The
desktop drew 820 newest fields with the default, up from 769, and
coalesced 619 earlier fields, down from 669.
[Audio and repaint test brief](../agents/briefs/085-road-rash-desktop-audio.md)

## Road Rash DSPP throughput, November 29, 2026

The DSPP skips barrel-shifter work when the effective selection is zero
after applying the operand latch and its mask. It keeps the 20-bit ALU
result and flags. The directed test changes the barrel operand and then
masks its reload. WO 94/16383, Figure 3 and Appendix II pp.61–64, document
the barrel shift and its relationship to the ALU status.

Two CPU-pinned headless Original pairs compared the same Road Rash race
against `2458fee`. Process CPU over guest seconds 25–49 fell from 29.96 to
27.86 seconds and from 31.11 to 29.35 in reverse order. The separate
50-second fidelity run matched all 2,634 native and presented frame hash
records, the bit hash of 2,205,003 stereo DAC frames, and final counters,
PC and NVRAM. Adding operand-route changes lowered retired instructions
but failed to improve CPU time across the paired measurements.
[DSPP zero-shift brief](../agents/briefs/086-dspp-zero-shift.md)

## Need for Speed road rendering, November 29, 2026

The MADAM PIXC mode correction in `48178f1` clears the documented road
speckles in the Original cockpit replay. A headless run of `30b2caf`
used the FZ-1 BIOS, the USA/Europe CHD, the seeded NVRAM and the same A/Play
sequence as the archived replay. At frames 420 and 540, native RGB and the
host presentation picture were byte-identical for two consecutive field
publications. In the road crop (x 156–204, y 180–219), all 980 corresponding
line-pair pixels matched. The crop had 2 high-contrast pixels per frame at
one sample per pair, down from 78 in each archived frame. High contrast here
means at least 30 RGB-mean levels above the local 5 × 5 median on the 240-line
grid.

For a diagnostic run, reversing only the PIXC half selection and its
matching cache classification on `30b2caf` reproduced both archived
320 × 480 frames byte for byte. At native position (175, 170), the same
6-bit source PIN `0x0a` wrote VRAM word `0x6739` with the reversed halves
and `0x318c` with the corrected halves. CLIO fetched that word for both
parities under the same display control. The bright pixel was already in
VRAM before CLIO colour conversion, field reconstruction and Vulkan.
The replay sampled a stationary cockpit. A moving race and comparison to
physical FZ-1 footage remain open.
[PIXC mode selection](#road-rash-city-scenery-and-scrolling-credits-november-29-2026)

## Road Rash motion and presented FPS, November 29, 2026

The desktop now uses the newly scanned field for recognised 240-line
framebuffer layouts in both profiles. It learns a layout when both parities
fetch the same addresses with matching controls and every active row has
vertical interpolation enabled. It can retain both draw buffers when the
game flips on successive fields. Independent
interlaced layouts and 480-line bands keep their separate field detail.
Machine inspection still exposes the native weave. The Playing view reports
successful distinct field uploads per second of wall time as presented FPS.
In the matched Original race, 1,135 of 1,678 sampled native weaves contained
different rows in a field pair. The presented pictures had zero such pairs.
The 2,634 native frame records and generated stereo hash matched the base
build. The unskipped intro matched all 4,432 native records. From guest
seconds 12 through 78, 1,002 of 4,016 native weaves had differing rows in
a field pair. The presented pictures had zero. Rewriting the same 240-line
layout for intentionally different fields remains ambiguous without another
cue.

The internal CEL pass now reuses source-only shades and fills contiguous
raster spans. Background seeding reads paired RAM words by row and reuses
the surface allocation where possible. In a headless release replay at 2×
internal resolution, the interval from guest seconds 21 to 49 of Road Rash
took 48.276 seconds on `6c3797b` and 38.546 seconds on the CEL candidate.
That is 20.2% less time. Both replays used the FZ-1 BIOS, the same Road Rash
USA CHD and NVRAM seed, A/Play to enter The City and B held for the marked
interval. The runs used separate pinned logical CPUs on a Ryzen 7 3700X,
with host pacing, GPU and audio device excluded. The candidate reached
72.6% of the stock guest clock in this interval.

The race comparison matched the sampled native and Optimised RGB hashes,
all 2,161,300 generated stereo frames, 612,613,634 executed cycles and
180,199,528 native CEL writes.

The desktop steering checks measured 24.024 guest seconds between the first
field records at or after guest seconds 25 and 49. It recorded each game's
PipeWire stream from guest seconds 33 to 43. The paced Optimised comparison
enabled pitch-preserving audio, and the Original runs used direct PCM.

When the host is behind or needs more audio, Regular catch-up checks a
host budget of about 33 ms in Original and 17 ms in Optimised. A
fixed-size Original trial of the 17 ms limit showed about 39 presented FPS
at the two unobstructed capture points. It reduced stock-clock progress
from 74.30% to 63.91% and recorded eight silent spans of at least 20 ms,
compared with three under the earlier schedule. The selected 33 ms budget
reached 70.36% of stock speed and 22.4–23.7 presented FPS, compared with
12.9–14.0 FPS in the control. Digital silence covered 28.33% of the final
Original recording versus 24.18% in the control. The number of spans at
least 20 ms long fell from three to one. Each schedule was sampled once
in a window of about 960 × 720 pixels.

| Desktop run | Wall seconds | Stock clock | Presented FPS at 25 / 38 / 49 s | PCM capture | Silent spans ≥20 ms |
|---|---:|---:|---|---:|---:|
| Previous Optimised 2× | 43.479 | 55.25% | — | 19.319 s | 120 |
| Final Original 1× | 34.146 | 70.36% | 23.6 / 23.7 / 22.4 | 12.632 s | 1 |
| Optimised 2×, paced and stretched | 41.030 | 58.55% | 38.9 / 32.6 / 33.9 | 16.347 s | 1 |

At Optimised 2×, exact digital silence fell from 49.54% of recorded
stereo frames to 0.44%. The longest silent span in the final run was
67.48 ms. Running submissions that found zero SDL input bytes fell from
1,577 to two. Window sizes varied across these runs. The timed headless
comparison above isolates core throughput from the desktop workload. A
separate fixed 960 × 720 Optimised smoke reached the race and showed the
counter, with host stalls of 10.2 and 8.1 seconds in its field trace. Its
timing is excluded from the paced comparison.
Sustained stock-speed play remains open. The NAS diagnostics directory
`2026-11-29-road-rash-motion-fps` holds the release measurements and gate log.

A stock ARM60 experiment gave instruction fetches a separate fast path for
linear DRAM, leaving ROM and mapped accesses on the ordinary bus path. The
moving race replay matched native video and stereo PCM. Process CPU time
increased from 29.27 to 29.77 seconds, so the experiment was left out.
A DSPP shortcut for identity and non-overflowing barrel shifts passed 37
tests and matched 1,675 native frame records and the DAC samples. Its
reverse-order pinned run took 28.157 process CPU seconds against 28.148
for the existing code. The release keeps the existing DSPP path.

## Road Rash desktop audio continuity, November 29, 2026

The desktop GUI keeps the SDL device running when its input queue empties,
including when a late repaint resets the host deadline. The queue measures
unprocessed input. The stream still waits for 75 ms of guest PCM at power-on
and after an explicit reset. [SDL input queue](https://wiki.libsdl.org/SDL3/SDL_GetAudioStreamQueued)

The desktop release candidate following `63b9caa` replayed The City in
Original using the same FZ-1 BIOS, initial NVRAM and button sequence as
`63b9caa`. The same 24.024 guest seconds took 30.813 wall seconds on the
candidate (77.97% of stock speed), compared with 31.687 (75.82%). SDL
re-primes fell from 87 to zero.

In equal 8.173-second PipeWire captures, gaps of at least 20 ms fell from
21 to one and the longest gap fell from 127.1 ms to 22.1 ms. Digitally
silent frames fell from 22.96% to 19.60%. Continuous stock-speed sound
during this race remains open. The NAS diagnostics directory
`2026-11-29-road-rash-audio-device` holds the release measurements and
gate log.

## Road Rash race speed and sound, November 29, 2026

In Original, 24.02 guest seconds of riding through The City took 38.66 wall
seconds on build `48178f1` and 31.69 after the MADAM and DSPP changes. On
this Ryzen 7 3700X desktop that is 62.1% rising to 75.8% of the stock guest
clock. The sky, hills, water, roofs and shop fronts remain visible on the ride.
The 44.1 kHz SDL stream paused when the input queue emptied 132 times before
and 87 times after. An isolated PipeWire capture contains gaps reaching
127 ms with that playback policy. Continuous stock-speed sound during this
race remains open.

Both builds ran the FZ-1 BIOS with the same NVRAM seed. A 50-second
deterministic replay matched all 2,634 native field records and all
2,205,003 generated stereo frames, including the transitions into the race.
The NAS diagnostics directory `2026-11-29-road-rash-race-speed` contains the
replay, live clock and audio measurements, skyline capture and gate log.

## Road Rash city scenery and scrolling credits, November 29, 2026

In Original, the city race had a lit road and rider next to nearly black
buildings. The automatic title-screen credit roll showed holes and coloured
background detail inside the letters. MADAM selected the opposite half of the
PIXC control word for each pixel. Opera Hardware Specification §3.6.2 gives
the low half to mode 0 and the high half to mode 1. The same selection drives
framebuffer reads and colour arithmetic. [Graphics Programmer’s Guide](https://ext.3dodev.com/3DO/Portfolio_2.5/OnLineDoc/DevDocs/ppgfldr/ggsfldr/gpgfldr/5gpgc.html)

Two Original runs replayed the same FZ-1 BIOS, disc and NVRAM seed on build
`539557eb5670` and the correction. One entered The City with identical
A/Play presses. At field 924 the buildings show brick fronts, window frames
and shop doors. The same 39 × 36 patch on a building changed from mean
RGB (7, 3, 3) to (99, 94, 98). The second replay let the intro and credits
run unattended. At field 5564 the same title card has solid, legible white
lettering. Both comparisons use native 320 × 480 output.

All 3,956 sampled intro-movie fields from guest seconds 12 through 78
matched the previous build. The first picture change in the unattended replay
arrived at guest second 91.72. Field timings and PCM hashes matched in both
the 102-second title replay (4,498,293 stereo frames) and the 100-second city
replay (4,410,005 stereo frames). The NAS diagnostics
directory `2026-11-29-road-rash-pixel-modes` holds the matched pictures,
replay measurements and test log.

## Original profile at regular speed, November 29, 2026

Normal NTSC scanout reads 320 visible pixels. A wider framebuffer changes the
address of the next row pair. A two-band VDL regression checks the picture
across a 320-to-384 pitch switch and a separate test checks the fetch addresses
for all five supported pitches. MADAM now implements selector 3 for the blue
low bit of a packed CEL or framebuffer input. A packed CEL test checks both
sources at the written framebuffer words. The authorities are the Opera
Hardware Specification §§3.5.2–3.5.4, 3.6.2, 3.15.5 and 3.15.9, and the
first-party SDK hardware header. [CLIO](modules/clio.md) · [MADAM](modules/madam.md)

Three 18-second Original replays used the FZ-1 BIOS, the same NVRAM seed
and the previous build `d7f095bad8ba` as the comparison. All per-picture
hashes matched (Road Rash 716 records, Need for Speed 715, Killing Time
795), as did the 793,861 stereo frames per title, final DRAM, VRAM and DSP
program. In a separate Need for Speed race, captures 420 and 540 matched
the earlier race replay byte for byte. This checkpoint still showed road
speckles and Killing Time movie corruption.
[Later road rendering comparison](#need-for-speed-road-rendering-november-29-2026)

An undrained 4 KiB diagnostic pipe stopped Road Rash after 5.41 wall seconds
on the previous build. With frame tracing disabled by default, the same
18 guest seconds completed without a frame-log write. An explicit
`RETRO3DO_TRACE_FRAMES=1` enables the old per-frame stderr trace.

Road Rash was also driven through the desktop scheduler with nominal 60 Hz
callbacks and missed wakes skipped. Each run converted completed pictures
for display and submitted stereo PCM to a muted PipeWire stream. No game
input or host stall was injected.

| Run order | Build | Wall seconds for 26 guest seconds | Updates delivered for fields 201–1100 | Empty queues after startup | Peak queued PCM while playing |
|---|---|---:|---:|---:|---:|
| First pair, first | Revised | 26.57 | 279 | 7 | 92 ms |
| First pair, second | Previous | 28.40 | 246 | 16 | 174 ms |
| Second pair, first | Previous | 26.19 | 255 | 3 | 126 ms |
| Second pair, second | Revised | 26.40 | 279 | 6 | 92 ms |

Both revised runs delivered more field updates in the sampled interval.
Queue drains varied with each run and audio continuity is still open.
The field count measures pictures returned to the host, which may contain
repeated movie content. Audible output and monitor presentation have separate
timing. Measurements and the gate log are in the NAS diagnostics directory
`2026-11-29-original-playback`.

## Retail playback, November 29, 2026

The Optimised Road Rash replay corrected all 14 mixed-picture transitions
in a 56-field movie sample. Three 18-second comparisons preserved native
pictures and stereo audio for Road Rash, Need for Speed and Killing Time.
That build used re-priming after each of three forced stalls. The
[desktop audio continuity change](#road-rash-desktop-audio-continuity-november-29-2026)
supersedes that policy.
Killing Time’s movie picture at frame 300 already contains coloured blocks
with all 76,800 odd/even pixel pairs identical. The corruption is present
before desktop field reconstruction. The Need for Speed race at this
checkpoint showed road speckling. [Movie field and audio measurements](two-products.md#road-rash-movie-fields-and-playback-november-29) · [Later road rendering comparison](#need-for-speed-road-rendering-november-29-2026)

## Retail checkpoint, November 28, 2026

Source commit `978879d60a33`. The retail probes used Original profile.
The desktop measurements used the library GUI, the FZ-1 BIOS and the NAS
disc images. The project gate passed 531 tests, with one manual probe ignored.

| Title | Reached on this build | Limits observed on this build |
|---|---|---|
| Road Rash | Moving motorcycle footage and stereo sound. The desktop GUI ran 16.35 guest seconds in 16.41 wall seconds. All 1,960 observed submissions found audio queued. | Field completion intervals reached 36 ms in that segment. Longer races and sessions need measurement. |
| Need for Speed | Full-height intro and a race with road, cars, dashboard and wheel. Centred and left input produce different wheel positions. | The road surface showed speckles at this checkpoint. [Correction verified on `30b2caf`](#need-for-speed-road-rendering-november-29-2026). |
| Killing Time | The 18-second FZ-1 probe produced 793,861 stereo sample frames, including 429,810 with signal. The first movie luma transfer reaches output DMA channel 18. | The luma buffers contained data and the movie showed colour noise at this checkpoint. [Later FIFO and movie comparison](#killing-time-intro-decoding-november-29-2026). |

The separate bundled-ROM run regressed from PASS on `bc050ff` to audio/DSP
FAIL `08` on this core. A test ROM that reset the DSP before enabling it
passed all five checks. [Diagnostic comparison](modules/harness.md#bundled-rom-audio-check-on-november-29)

The chronology gives the symptom, cause and verification at each step. The
desktop report records the BIOS, guest-cycle budget, field and audio
measurements. Full-library acceptance and comparison with physical FZ-1
output remain open. [Development history](journey.md#retail-playback-and-input) ·
[Race and playback measurements](madam-av-2026-11-28.md) ·
[Compatibility criteria](compatibility.md)

## Earlier twelve-disc survey

The following sections preserve observations from builds through
`bc050ff` on November 27. Their freezes, empty luma planes, audio counts
and throughput figures describe those runs. The three rows above give
the subsequent measurements for November 28.

700 frames each, Original profile, FZ-1 BIOS (`panafz1.bin`). "Distinct
frames" counts how many of the captured frames after 150 differ from one
another — a title that has stopped shows 1.

| Disc | Distinct frames | What it does |
|---|---|---|
| BattleSport | 484 | title logo, then its arena movie |
| Alone in the Dark 2 | 415 | the animated Interplay sequence |
| Wing Commander III d1 | 387 | its intro |
| Alone in the Dark | 370 | the Interplay sequence, then its NVRAM dialog |
| Killing Time | 336 | title screen, then **colour noise**: its own luma plane is empty |
| PGA Tour 96 | 121 | its title screen |
| Battle Chess | 106 | title screen, and **gameplay** on a button press |
| Road Rash | 55 | 3DO/EA logos, then its intro movie |
| Flashback | 40 | its opening scene: sky, cloud and the bunker |
| Need for Speed | 1, or **7** with a battery | stopped at its own NVRAM warning; see below |
| Doom | — | **the file is not a disc image** |
| Wing Commander III d2 | — | **the file is truncated** |

Nine of the ten mountable discs now put moving pictures on the screen.

### What changed, and why

Four of these were black after the BIOS logo and are not any more:
BattleSport, both Alone in the Dark titles and Flashback. Road Rash was
frozen on one frame from about frame 700 and now runs on.

None of them had a rendering fault. They were waiting, and [AUDLOCK](
investigations.md) was what they were waiting on: with the DSPP asleep
after seven instructions for a whole run, nothing that depends on the
audio folio's clock could make progress. One fix, grounded in
WO 94/16383 pp.19-20 and the Opera Hardware Specification §3.13.1,
released the lot.

Two useful things came out of chasing it the wrong way first. BattleSport
writes 12.8M pixels into VRAM, and finding its rendered "CYCLONE STUDIOS"
logo at VRAM `0xb3800` while the display fetched `0xfe800` looked exactly
like a scanout reading the wrong buffer. It is not: the title double
buffers, both buffers hold real content, and the flip is followed
correctly — the capture that said otherwise was taken before the fix.
And Alone in the Dark's last frame is the system's own NVRAM dialog,
"There is only enough space on your 3DO system to save N games", which
is the same subsystem Need for Speed stops on.

## Two of the files are damaged

Not a core fault. `Doom (USA).chd` has no `MComprHD` header at all —
102,431,719 bytes of headerless data, so it is not a CHD. `Wing Commander
III … (Disc 2).chd` has an intact header whose hunk map starts at offset
545,367,610, in a file of 71,778,047 bytes: truncated to about an eighth.
Both need re-acquiring. `front.image` reports which of the two it is
rather than `invalid data`.

## Expansion polling in the earlier survey

Alone in the Dark (both), BattleSport, Flashback and Need for Speed settle
into a poll loop on the CLIO expansion window. Over 4,000 quanta:

| | bus cycles | device selections | cycles per selection |
|---|---|---|---|
| Battle Chess (draws) | 104,494 | 11,281 | 9 |
| Flashback (black) | 756,825 | 24,040 | 31 |
| Need for Speed (banner) | 937,797 | 5,475 | 171 |

While it polls, the drive holds no command and both FIFOs are empty,
medium reads have stopped, the CEL engine is idle, and only two cycles in
a whole run were denied — so this is not device enumeration. The DSP runs
and `VINT1` keeps firing, so the kernel is alive and idling on something
the drive path never delivers. `INT0` bit 2 (`EXINT`, expansion bus, level
sensitive) is enabled by the title but never asserts, because the
endpoint's per-FIFO interrupt enables (host poll D0–D2) are never set.
Whether that is the cause or another symptom is not yet settled.

The three counts are in the debug window (F10) as they happen:
transactions, device selections, denied cycles, and the ratio.

## Audio

AUDLOCK was missing and is now implemented. A title that uses the audio
folio writes AUDLOCK (DSPP `3EBh`, MSB sets) and zeroes its reload
register, which disables its own down counter — "if the value in reload
register 336 is zero, cycling is disabled" (WO 94/16383 pp.19‑20) — because
it has selected the other cyclic reset, "an externally supplied AUDWS
signal… known as audlock", which the Opera Hardware Specification §3.13.1
p.73 names as the audio left/right clock edge. Only the down counter was
implemented, so the DSPP ran its program once, slept, and never woke:
**seven instructions for a whole run**. With the edge wired, the same run
executes 19,534,588.

### And then it made a sound

With AUDLOCK in place the machine was still silent, and the counts said
why. Over 2,500 quanta:

| | DSPP ins | channel reads | non-zero | audio writes | non-zero |
|---|---|---|---|---|---|
| Battle Chess | 19.5M | **0** | 0 | 1,441,510 | **0** |
| Road Rash | 40.5M | **0** | 0 | 1,251,664 | **0** |
| Killing Time | 69.9M | 2,905,684 | **507,426** | **2,500** | 0 |

Two titles reached the output latches every sample without ever reading an
input FIFO, so they had nothing to mix.

The reason was the **EI FIFO status words at `0D0h - 0DEh`**, which were
not implemented. `Dsp::classify` returned `None` for that window, reads
fell through to the dead `eti` array, and the DSPP got back zero. A voice
asks the status word how many words its channel holds before it fetches
one; told "none", it skipped its decode block and mixed silence. The
channels were being fed the whole time — channel 4 takes **1,056,509** DMA
words over a Killing Time boot, and every one of them was discarded
unread.

WO 94/16383 printed p.16 names the window ("0D0h - 0DE  EIFIFO status
words") and p.23 the flag it carries ("A FIFO underflow bit is also set in
the FIFO status word"); Opera Hardware Addresses printed p.30 gives the
bit positions — "bit 0 ->3  Count(0->3)", "bit 4->  Under flow(EI)". The
join between the two documents is recorded as an inference in the ledger
entry `dsp.fifo_status`, along with what the corpus does not settle: what
clears the underflow flag, and End-Of-Data at bit 5.

With the status words answering, channel 4's data port at `0x0f4` is read
**7,367** times in a boot where it was read **zero** times before, and the
library has sound:

| | non-zero samples | peak |
|---|---|---|
| BattleSport | 310,045 | 0.9140 |
| Road Rash | 96,901 | 0.5038 |
| Alone in the Dark | 63,530 | 0.7046 |
| Wing Commander III d1 | 51,354 | 0.9816 |
| Killing Time | 13,733 | 0.7869 |
| Battle Chess | 0 | — |

Battle Chess stays silent and that is correct: it links no instrument.

`examples/dsp_probe` reports every count here, and dumps the loaded
program.

### The sequencer is not dropping branches

Worth recording because it looked like a fault for a while. Counting the
whole redirect lifecycle over a Killing Time boot: **7,445,081** armed,
**7,443,304** taken, **1,777** thrown away by a reset that landed while
one was armed, **nothing** unexplained. Those 1,777 are the specified
behaviour — AUDLOCK resets the sequencer on the AUDOUT L/R edge, and
WO 94/16383 pp.19-21 says "All sequential logic will be zeroed and the DSP
program will start afresh".

## Picture faults in the earlier captures

- **Road Rash froze in this baseline replay.** Frames 700,
  760, 820 and 900 are byte-identical, so the movie stops at about frame
  700; what looks like smearing is one frozen motion-blurred frame. Driven
  for 3,500 frames with A and C pressed every two seconds, the capture
  holds **one single distinct frame from 700 onwards** — it never reaches a
  race. The CPU keeps running throughout (740M instructions) and the drive
  stops at 16.4 MB.
- **Killing Time's intro garbles** into colour noise, and the cause is now
  in the title's own data rather than in the display. Frames 104-107 are a
  correct title screen, 108-110 are black, and from 111 the picture is flat
  4x4 blocks of saturated colour. The display path was checked rather than
  assumed: both colour-table banks hold the identity ramp
  `CLUT[i] = i * 255 / 31`, every colour in the capture inverts exactly onto
  a frame-buffer pen, and rendering the raw VRAM dump as a 320x240 LRFORM
  image reproduces the captured frame. The title draws this screen with the
  CPU — no cel-engine command at all in 1,600 quanta — converting a planar
  luma/chroma image into pens four pixels at a time. **Its luma source is
  23 KB of zeros that no instruction ever writes**, and no decoded luma
  plane exists anywhere in DRAM, so only the chroma reaches the screen.
  [The investigation](investigations.md) has the loop, the eliminations and
  the three things that would settle what should have filled that buffer.
- **A colour fault was suspected and is not established.** Road Rash's
  frozen frame reads magenta (mean R 125.7, G 54.5, B 143.8), but green
  carries its full 8-bit range across 249 distinct values to 255, so no
  channel is truncated, and every other title measures balanced or
  legitimately warm. The corpus cannot say what a movie should look like,
  and comparing against another emulator is not allowed.

## Need for Speed stopped at its own NVRAM warning

It drew a red "NVRAM Full: Configuration not saved!" band and stopped: one
distinct frame after 150, over 2,500 frames. The reason was measurable and
is now fixed. The machine had no battery. Its non-volatile store started
blank on every run, nothing in a disc boot writes a filesystem into it, and
the title's read-only probe of it — 132 bytes at byte 0 and 132 at byte 225
— returned the same verdict for every fill tried.

The store does get written, by the machine's own software, when the ROM
runs with an **empty drawer**: it puts 41 bytes of its own into the part,
`nvram` in ASCII among them. Handed that store, the title reaches the
Electronic Arts screen, its own title card and its attract art, and writes
3,328 bytes of configuration back:

| | blank store | the machine's own store |
|---|---|---|
| distinct frames after 150, of 2,500 | 1 | 7 |
| drive reads | 660 | 8,320 |
| disc bytes | 1,525,760 | 34,357,248 |

`crates/front/src/battery.rs` is the cell: `--nvram PATH` on the command
line, `nvram.bin` in the window's saves directory. The remaining gap is
that `--disc` is still required, so only `examples/nvram_probe <rom> -`
can reach the empty-drawer boot that formats a store. The seven frames are
also not yet a moving picture: it changes at frames 1319, 1472, 1745,
1816, 1977 and 2216. [The investigation](investigations.md) has the
numbers.

## Earlier disc-by-disc speed measurements

Frames per second of the emulator's **own CPU time**, 300 frames each,
Original profile. CPU time rather than wall clock because this machine
runs other work: wall clock reported Road Rash at 13 fps one minute and
27 the next, depending on what else was running.

The real-time comparison for this table is about 30 woven picture pairs
per second, made from about 60 NTSC fields. This historical probe times
CPU consumption for completed pairs. The later desktop race timings
measure end-to-end wall time with rendering and audio playback active.

| Disc | fps | | Disc | fps |
|---|---|---|---|---|
| Battle Chess | 40.3 | | Alone in the Dark | 29.5 |
| PGA Tour 96 | 34.7 | | Need for Speed | 28.0 |
| Alone in the Dark 2 | 33.3 | | Road Rash | 27.3 |
| Wing Commander III d1 | 31.8 | | Flashback | 27.0 |
| BattleSport | 29.0 | | Killing Time | 26.1 |

Four discs exceed the 30-pair-per-second CPU-time mark. The other six,
including Road Rash at 27.3, fall short in the sampled runs. The present-day
GUI FPS reading counts pictures submitted after field deliveries, so its
units differ from the woven-pair figures here.

Three optimisations have landed, none of which changes what the hardware
does:

- The DSPP's share of a cycle was inlined into the per-cycle path, whose
  stack frame it grew to 504 bytes — paid on every cycle whether the DSPP
  was running or not. Out of line, `Board::advance` fell from 34% of the
  profile to 7%, and Wing Commander III gained a fifth.
- `MemoryMap::resolve` walked seventeen windows on every memory access,
  including every instruction fetch. It indexes a page table now and is
  under 2%.
- The expansion-DMA and audio-DMA services are a cheap question asked
  every cycle and a transfer that is rare. The question is inlined and
  the transfer is cold, which is worth 4-6%.

What is left is spread thin rather than concentrated: the ARM step loop,
the DSPP's own execution (Killing Time runs 69.9M DSPP instructions, and
that cost is real work rather than overhead), the bus access path and the
scanline interpolator. The obvious remaining trick — batching peripheral
service across several cycles — is not available here, because §1.6
allows an optimisation to change how the work is done and never what the
hardware does, and peripheral timing is visible to the program.

## Earlier headless and windowed speed measurements

The core sustains real time. Headless, 300 frames of Battle Chess take
7.2 s — 41 emulated frames per second against the 30 a 3DO produces, about
138% of real time. Road Rash, driven with a pad script for 3,500 frames,
takes 105.1 s: 33.3 frames per second, 111% of real time — though that
figure is a machine whose picture is frozen (see below), so it is a
measure of the emulator keeping up rather than of a game running. In the window the debug readout shows 12,686,632
cycles per second against a nominal 12.5 MHz, so roughly 101%: real time
with little headroom, which is why the picture judders when the machine is
busy with something else.

## The two faults this page has already corrected

Both were found by measuring rather than reading, and both are worth
knowing about before trusting a counter:

- A program's moves to the DSPP's EO registers go through
  `<Dsp as DataMemory>::write`, not the arithmetic `DspDataPort`. An audio
  counter placed in the latter reports zero no matter what the program
  does.
- Two readings that looked like core faults were the documented hardware,
  and were left alone: an arithmetic instruction in a branch latency slot
  is discarded (WO 94/16383 p.31), and the CPU's DSPP windows really do
  stop short of their nominal ranges — Opera Hardware Addresses p.33
  annotates each one, "only 1800-1BFF have mem" and its kin.
