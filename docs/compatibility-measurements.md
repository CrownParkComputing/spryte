<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# The library, measured

The [compatibility table](compatibility.md) records the outcomes of the
held-library batch. This page gives the build, BIOS, frame budget and
per-disc observations used to produce those records.

The checked-in batch records describe their original builds. The later
November 28 retail probes reached the Road Rash intro, a steerable Need
for Speed race and Killing Time’s corrupted movie with sound. Those
bounded Original-profile runs belong to the playback report. The formal
table draws its verdicts from the dated per-title records in both profiles.
[Current observations](state-of-the-machine.md) · [Playback evidence](madam-av-2026-11-28.md)

Nothing here is an expectation. Every number below comes out of a run, and
every run leaves a record behind in
[`assets/compat/records`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records), in the shape
[`crates/library/src/record.rs`](https://github.com/CrownParkComputing/spryte/blob/main/crates/library/src/record.rs) parses. The
table is rendered from those records by `compat-gen`, so a cell in the table
is a measurement or it is nothing at all.

## What was run

| | |
|---|---|
| The machine | The launcher's board: RED CLIO and MADAM, 2 MiB DRAM, 1 MiB VRAM, a big-endian ARM, the machine's own picture delivery. |
| The BIOS | `panafz1.bin`, the Panasonic FZ-1 BIOS. The bytes are opaque to the machine; nothing reads them. |
| The budget | 600 frames in each profile — ten seconds of video — the same budget [brief 055](hardware/brief-055-bus.txt) measured Road Rash with. |
| The tool | `cargo run -p retro3do-front --bin compat-measure` |

The 2026-11-23 batch used core `7427012` and BIOS SHA-256
`41b5b8e7c44e55eaf5cfd4f2a58df42f4a1bbc776723368fb25bf118dd631b1b`.
Ten images mounted in both profiles. Two failed before execution. The
command for one title:

```sh
cargo run -p retro3do-front --bin compat-measure -- \
    --rom ~/3do-library/bios/panafz1.bin \
    --disc "$HOME/3do-library/games/Road Rash (USA).chd" \
    --title "Road Rash" --slug road-rash --bios panafz1.bin \
    --out assets/compat --frames 600 --scale 2
```

## What the machine did

| Title | Image | Frames | Instructions | Disc bytes read | Expansion-bus accesses | Boots |
|---|---|---|---|---|---|---|
| Alone in the Dark 2 | `Alone in the Dark 2 (USA).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Alone in the Dark | `Alone in the Dark (USA).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Battle Chess | `Battle Chess (USA).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| BattleSport | `BattleSport (USA).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Doom | `Doom (USA).chd` |  |  |  | not measured | no |
| Flashback | `Flashback - The Quest for Identity (USA) (En,Fr).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Killing Time | `Killing Time (USA) (RE1).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Road & Track Presents - The Need for Speed | `Road & Track Presents - The Need for Speed (USA, Europe).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| PGA Tour 96 | `PGA Tour 96 (USA) (RE-1).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Road Rash | `Road Rash (USA).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Wing Commander III - Heart of the Tiger (Disc 1) | `Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 1).chd` | 600 | 128146784 | 0 | select 0 poll 0 command 0 data 0 control 0 | no |
| Wing Commander III - Heart of the Tiger (Disc 2) | `Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd` |  |  |  | not measured | no |

| Title | Two profiles | Optimised presentation | Record |
|---|---|---|---|
| Alone in the Dark 2 | the same picture | the declared transform | [`alone-in-the-dark-2.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/alone-in-the-dark-2.toml) |
| Alone in the Dark | the same picture | the declared transform | [`alone-in-the-dark.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/alone-in-the-dark.toml) |
| Battle Chess | the same picture | the declared transform | [`battle-chess.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/battle-chess.toml) |
| BattleSport | the same picture | the declared transform | [`battlesport.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/battlesport.toml) |
| Doom |  |  | [`doom.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/doom.toml) |
| Flashback | the same picture | the declared transform | [`flashback.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/flashback.toml) |
| Killing Time | the same picture | the declared transform | [`killing-time.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/killing-time.toml) |
| Road & Track Presents - The Need for Speed | the same picture | the declared transform | [`need-for-speed.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/need-for-speed.toml) |
| PGA Tour 96 | the same picture | the declared transform | [`pga-tour-96.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/pga-tour-96.toml) |
| Road Rash | the same picture | the declared transform | [`road-rash.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/road-rash.toml) |
| Wing Commander III - Heart of the Tiger (Disc 1) | the same picture | the declared transform | [`wing-commander-iii-disc-1.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/wing-commander-iii-disc-1.toml) |
| Wing Commander III - Heart of the Tiger (Disc 2) |  |  | [`wing-commander-iii-disc-2.toml`](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/records/wing-commander-iii-disc-2.toml) |

For each mounted disc, `compat-measure` counted 128,146,784 instructions
and 253,002,381 cycles through its final scheduling quantum. Each record
links a lossless PNG of its own final native frame. The headless launcher's
frame sequence held that same picture from frames 2 through 600 in both
profiles. [Frame captures](https://github.com/CrownParkComputing/spryte/blob/main/assets/compat/frames)

## Where the boot stops

Every title that could be run stops in the same place, and it stops in the
same place brief 055 found for Road Rash: **the FZ-1 BIOS never goes looking
for the disc.**

The measurement says so three ways, and all three are in the records:

- **No byte of the disc reached the program.** The medium counts what is read
  from it, and the count is zero for every title, in both profiles.
- **The program never touched the expansion bus.** The CLIO's expansion
  windows are where the drive lives — the device select at `0x03400500`, the
  poll register at `0x03400540`, the command register at `0x03400580` and
  the data register at `0x034005c0`, with the expansion control at
  `0x03400400`. The tally over the whole run is zero for all of them, in
  both profiles. The BIOS never selected the drive, never polled it, and
  never wrote a command to it.
- **The last thing the machine does is acknowledge an interrupt.** The final
  bus access of every run is a write to `0x03400044` — the CLIO's interrupt
  clear — and after that the machine does nothing but wait.

That is the shape of a program waiting for an event that never arrives. The
corpus says the device has to report a media change at reset, and the CLIO
then has to raise `DIPIR1` and its interrupt bit
(*Opera Hardware Specification*, §3.22; *Panasonic FZ-1 Technical Guide*,
§4-2). The BIOS enables `VINT1` — `SetInt0EnBits` ← 2 is **bit 1** of
interrupt word 0, not bit 2 — and acknowledges it once per field; it never
enables the expansion-bus source, which the corpus puts in interrupt word
0 bit 2 as `EXINT`, and it puts the disk-inserted report itself in
interrupt **word 1, bit 1**, `DIPIR`.

The picture it draws while it waits is the BIOS's own logo screen, captured
in [`assets/boot_animation.ppm`](https://github.com/CrownParkComputing/spryte/blob/main/assets/boot_animation.ppm): the three
shapes over the word *3DO*, on black. Frame 2 and every frame after it are
that picture, byte for byte.

These runs locate the stall before the first expansion-bus access. They
cannot identify which event the BIOS was waiting for.

## The two profiles

The two profile runs agree for all ten mounted images:

- **The same source picture.** The picture the machine drew under
  `Optimised` is identical, pixel for pixel, to the picture it drew under
  `Original`. The profile changes the timing, and the program cannot see it.
- **The declared presentation, and nothing else.** The picture `Optimised`
  presents is exactly `enhance.present`'s transform of `Original`'s picture:
  the same pixels, reconstructed at the chosen scale with centred bilinear
  filtering and clamped edges, then the display's own correction. Nothing
  else differs. The measurement compares the presented frame with the
  transform recomputed from the original frame and finds them equal.

The two profiles also execute the same number of instructions to the same
cycle count, because nothing the program can read differs.

This is the whole of what the `Optimised` column can mean for a title that
does not run: the profiles are indistinguishable on the frames the machine
did produce, and there is no title picture to compare. The column stays
`not measured` for every title here, because the question it asks — *does this title
behave the same in both profiles* — has not been reached.

## The images that could not be opened

Two of the images in the library are not readable:

| Image | What happened |
|---|---|
| `Doom (USA).chd` | The file does not carry a CHD header, so there is nothing to open: the container reader refuses it with `invalid data`. |
| `Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd` | The v5 hunk map starts at byte 545,367,610 in a 71,778,047-byte file. Mount returned `read error`. |

Their records say so, in the same shape as every other record. That is a
measured fact about the image, not about the machine, and it is kept apart
from the machine's own verdicts so the two are not confused.

## What the table says because of this

- `Boots` — **no**, for every title: the title's own boot code never ran.
  Ten final frames and two pre-frame mount diagnostics supply the evidence.
- `Runs` — **no**: a title that never started never played.
- `Matches` — **not measured**: the title never reached the hardware path,
  and no FZ-1 capture of any title in the library exists yet. A match is a
  trace, and there is no trace.
- `Optimised` — **not measured**: there is no title picture to compare,
  although the two profiles are indistinguishable on the frames that were
  drawn. A column that says "differs" would be a false claim: nothing
  differs, because no title picture exists.

The cells are filled from the records, not from this document. When the
drive reports a disc and the BIOS starts a title, the measurement is run
again and the cells change; until then, they say what was measured.

## 2026-11-26 Road Rash FMV measurement (`wip/regression-hunt`)

Two fixes are measured together here:

1. `Chips::sport_access` gates the SPORT SC shutdown correctly: video SC is
   MCTL bit 14 (VSCTXEN, mirrored from VDL bit 21) and H-time SlipStream SC
   requires both MCTL bit 17 (SLIPXEN) and VDL bit 22.
2. The machine loop no longer resets DSPP execution at a host-fixed 44.1 kHz
   cadence. Commit `9585ac9` had added that reset alongside the AUDOUT sample
   latch; it fired in addition to the documented down-counter cyclic reset
   (WO 94/16383, pp.19-20) and restarted the DSPP program mid-pass, which
   stalled Road Rash's audio-clocked intro stream at a black screen. The
   documented restart source is a selection between the DSPP down counter and
   the AUDOUT left/right clock edge made by AUDLOCK (DSPP address 3EBh, Opera
   Hardware Specification section 3.13.1; Opera Hardware Addresses section
   2.4, p.22). AUDLOCK is not implemented, so no L/R-edge reset is issued.
   Regression test: `machine::tests::audout_enable_alone_does_not_reset_dspp_execution`
   (fails with the host-cadence reset present, passes without it).

Measurement with both fixes in the tree
(`cargo run -p retro3do-front --bin compat-measure -- --rom panafz1.bin
--disc "Road Rash (USA).chd" --frames 600 --scale 2`):

- **`compat-measure`** (`assets/compat/records/road-rash.toml`): 600/600
  frames presented in both profiles, `stop` none, 1,714 drive reads
  (6,957,056 bytes). The harness advance budget now scales with the
  requested frame count (`advance_budget`); the previous fixed 1,600-quantum
  budget capped any measurement short of 600 frames regardless of what the
  machine did. The table verdicts remain conservative (`Boots = no`,
  `Runs = no`, `Matches = unmeasured`): the tool records measurements and
  never promotes them to verdicts on its own.
- **Frame evidence**: `assets/compat/frames/road-rash-original-native.ppm`
  (frame 600, 320x480) is non-blank FMV picture (12,318 distinct RGB
  triplets). Per-frame headless captures in the same build show the intro
  FMV rendering continuously from about frame 140 through frame 600
  (10,000-46,000 distinct colours per frame; previously every frame after
  ~120 was a uniform near-black 22-colour field).
- **Scope of claim**: Road Rash boots past the BIOS logo and draws live
  intro FMV frames in both profiles. Per `docs/compatibility.md`, this does
  **not** prove that Road Rash fully `Runs` (interactive gameplay),
  `Matches` real FZ-1 hardware, or is `Stable`.

## 2026-11-26 Need for Speed CEL-error recheck (`wip/regression-hunt`)

The launcher reports a machine stop as `machine stopped: {reason:?}`
(`crates/front/src/shell.rs::running`), so a CEL refusal would read
`machine stopped: Cel("<reason>")`. No verbatim string from the operator's
original launch was retained in the board, repository, scratch logs or AI
Deck memory, so `~/ai-scratch/cleanroom-3do/nfs-cel-error.log` records that
gap rather than inventing one.

The current tree was measured through the same `Runner` path the launcher
uses, with the real BIOS and disc:

| Run | Advances | Frames | Instructions | Disc reads | Disc bytes | Stop |
|---|---|---|---|---|---|---|
| `bootfail_probe` | 3,000 | 47 | 189,272,663 | 660 | 1,525,760 | `None` |

There were zero `ADVANCE_ERR` lines and no `Stop::Cel`
(`~/ai-scratch/cleanroom-3do/nfs-bootfail-probe.log`). The focused regression
test `crates/front/tests/need_for_speed.rs` (800 advances, 47 frames,
1,390,592 disc bytes) passes and fails if `advance()` returns the launcher's
CEL error (`~/ai-scratch/cleanroom-3do/nfs-test.log`).

The title is **not** booting: at frame 47 the guest spins in an unconditional
loop at PC `0x2063c–0x20648` (`ldr r0,[sp]; lsl r0,r0,#1; str r0,[sp]; b
0x2063c`) beside `operator: unable to decode own AIF header` at `0x20684`
(`nfs-stall-probe.log`, `nfs-dram-peek.log`). The frame is still the FZ-1
logo (`need-for-speed-after.png`), and the library sweep records 47/600
frames at 0.39 fps in both profiles (`regression-table.md`). That is a guest
software hang, not a documented MADAM CEL refusal; the table verdicts stay
`Boots = no`, `Runs = no`, `Matches = unmeasured`, `Optimised = unmeasured`.

### Post-LRFORM recheck (`madam.raster_paired_source`)

After `madam.raster_paired_source` split LRFORM vertical pixel pairs into
consecutive rows at the unpacker (`Opera Hardware Specification`, 1993-08-18,
§3.7.11, pp.63–64; `WO 94/10643`, Table 1.6), Need for Speed advances past
frame 47 with zero `Stop::Cel` errors and zero MADAM refusals:

- `cargo test -p retro3do-front --test need_for_speed` (`need_for_speed_boot_does_not_stop_on_a_cel_error`):
  900 advances, 74 complete frames, 1,525,760 disc bytes, `stop = None`.
- `nfs_paired_probe` (scale 1 and scale 2): 3,000 advances, 599 complete
  frames, `stop = None`.
- `compat-measure` (`--bios panafz1.bin --frames 600 --scale 2`): 249 frames
  in 1,600 quanta in both `Original` and `Optimised` profiles (94,568,745
  instructions, 178,325,372 cycles, 660 disc reads, 1,525,760 disc bytes,
  `stop = None`), drawing the title's own red `NVRAM Full: Configuration not
  saved!` banner (`assets/compat/frames/need-for-speed-original-native.ppm`,
  `~/ai-scratch/cleanroom-3do/need-for-speed-boot.png`).
- `counters_probe` (2,000 quanta): 65 cels, 17,232 pixels, 0 MADAM refusals
  across all refusal categories.
