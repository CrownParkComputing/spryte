<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Compatibility

The standard this project is held to is not "it runs some games". It is
**the library runs**, with the behaviour the hardware shows, measured rather
than asserted.

## What "working" means for a title

| | |
|---|---|
| **Boots** | The title's own boot code runs to its own start screen, with no intervention from the emulator. |
| **Runs** | It plays: input reaches it, it animates, it does not hang or crash. |
| **Matches** | What it draws and what it sounds like is what the FZ-1 does. Where the difference is visible, it is captured as a golden trace. |
| **Stable** | It survives a long session, and it survives being paused, resumed, and run under the profiler. |

A title that boots and runs but draws differently from the hardware is
**not** working. It is running the wrong machine.

## Declared enhanced presentation

[`enhance.internal_surface`](ledger/enhance.md#enhance.internal_surface)
adds an owned host cel rendering at an integer internal pitch (default 2).
It reuses source pixels and shading from the hardware engine, then the
existing CLUT path, before final presentation. Original retains the exact
hardware frame. Unsupported host inputs are explicitly refused; source-B
feedback and stale/out-of-target surfaces are not reconstructed. This has
unit evidence only: no FZ-1 trace, title run or integration is claimed.
See [internal surface policy and limits](modules/enhance.md#enhance.internal_surface).

[`enhance.present`](ledger/enhance.md#enhance.present) changes only the
host image after the hardware frame is complete. Under `Optimised`, its
width and height are multiplied by the same caller-selected positive
integer, reconstructed with centred bilinear filtering and clamped edges,
then corrected through frontend-supplied RGB display lookup tables.
Identity tables are used when no display correction is supplied. Even at
scale 1, supplied correction tables apply only under `Optimised`.
`Original` presents an exact native copy.

This visible difference is project policy, not hardware behaviour. Source
pixels, program-selected colours, VRAM, registers and emulated timing are
unchanged. The [module documentation](modules/enhance.md#enhance.present)
specifies the filter and temporary frame interface. The frame producer
and frontend are not wired here; the routine has unit evidence, with no
claim that any title or real hardware trace has passed through it.

The declared upgrades are the same kind of difference. Where the hardware
forced a compromise, the optimised profile lifts it, and each lift has a
ledger row of its own:

- [`enhance.dither`](ledger/enhance.md#enhance.dither) — a one-pixel
  checkerboard in the decoded native frame is averaged away.
- [`enhance.banding`](ledger/enhance.md#enhance.banding) — a discrete
  quantised colour step is blended into a gradient.
- [`enhance.framerate`](ledger/enhance.md#enhance.framerate) — blended
  frames are inserted between the frames the machine produced.
- [`enhance.videorate`](ledger/enhance.md#enhance.videorate) — a decoded
  video sequence is shown at a raised rate.

They are project policy, not hardware behaviour, and they change the host
picture and the host cadence only: VRAM, registers and emulated timing are
unchanged, and the original profile is the reference the optimised one is
diffed against. None of them is wired to a frame producer yet; each has unit
evidence, with no claim that any title or real hardware trace has passed
through it.

## Bundled diagnostic evidence

| Program | Result | Evidence and scope |
|---|---|---|
| Brief 053 bundled ROM self-test | `RomFail`, failures `08`, passed `17`, phase 6; 13,968,277 instructions, 22,598,241 cycles; example exit 1 | `TMPDIR="$PWD/target/brief-053/tmp" CARGO_TARGET_DIR="$PWD/target" CARGO_NET_OFFLINE=true cargo run --offline -q -p retro3do-harness --example selftest -- target/brief-053/selftest.ppm 16000000`. A separate coverage run measures 1 player transfer (60 pairs), 40,960 PPMP calls and 2 CBR calls (sets 0 and 1). These three rows are `integrated`. The host runner executes once but `harness.selftest` stays `unit`: no machine execution caller. Frame: 320×240, 230,400 RGB bytes, 3 colours, 20,480 non-black pixels. [Commands, caller paths and limits](brief-053.md); logs in `target/brief-053/`. |

The November 29 replay reproduced PASS on `bc050ff` and audio/DSP FAIL
`08` on `978879d60a33` with the same ROM. Reversing two ROM register writes
in an isolated copy restored PASS. [Harness results and command](modules/harness.md#bundled-rom-audio-check-on-november-29)

Brief 053 measured the bundled ROM under Original;
the default empty player chain supplies no verified controller input.
No FZ-1 comparison, commercial title screen, play session or Optimised run
was measured by Brief 053. Commercial-title verdicts below are unchanged.

## The library

**This table is stale.** Its records were made before any title booted and
have not been regenerated. On 5 December 2026, 33 of 34 images ran without
the core stopping; `tools/library-sweep.sh` repeats the run.

The 3DO's commercial library is a few hundred titles. The table below is the
acceptance list: every title that shipped, and what has been measured about
each one here. A title that does not work is a row with a note, not a row
that is missing.

Two profiles are checked against every title: **original** (the hardware as
it is) and **optimised** (the same machine, allowed to be faster and to
render larger). A title must boot and run in both, and the optimised run
must be indistinguishable from the original except where the difference is
declared in the ledger.

The checked-in batch records describe their original builds. The later
November 28 retail probes reached the Road Rash intro, a steerable Need
for Speed race and Killing Time’s corrupted movie with sound. Those
bounded Original-profile runs belong to the playback report. The formal
table draws its verdicts from the dated per-title records in both profiles.
[Current observations](state-of-the-machine.md) · [Playback evidence](madam-av-2026-11-28.md)

### How a cell is filled

The table is generated, and a cell is filled from a measurement or it says
that nothing has been measured. There is no third state.

| State | What it means |
|---|---|
| `yes` | it was measured, and it worked; the measurement is in this repository |
| `no` | it was measured, and it did not work; the reason says where it stopped |
| `not measured` | nobody has looked yet; where a record exists, the reason is in the detail below |

A `yes` carries its evidence in the Notes cell, and the gate enforces what
that evidence has to be:

- a **Matches** claim needs a golden trace under `crates/trace`, because a
  match is a trace and not an opinion;
- a **Boots** claim needs a captured frame under `assets`, because a boot is
  a picture;
- every evidence path has to exist and to be committed to this repository.
  Build output under `target/` is not evidence: it does not survive the
  commit, and a measurement nobody can check is an opinion.

The gate is `cargo run -p compat-gen -- --check`, and it is part of
`./check.sh`. It re-renders the table from the catalogue in
`spec/compatibility.toml` and the measurement records under
`assets/compat/records/`, and it fails if the committed table is not what
they say, or if a cell claims more than the tree can show.

### Where the titles come from

The catalogue carries every title the public listing of 3DO software gives
under "Commercially released games", with its developer, publisher, regions
and first release date, plus four titles this project listed earlier that
the listing does not carry. `tools/library-listing.py` re-derives the
listing's rows from the page, so the vendored list can be checked against it
rather than trusted. The listing is a catalogue of titles: it says what
shipped, and nothing about how the machine behaves.

### The images

The images are not in this repository. They are in the library directory the
catalogue names, and every image a row names is recorded there with its
SHA-256, so an image is identified by its content and not by its file name.
`cargo run -p compat-gen -- --check --images` re-hashes them and compares.

The BIOS is The 3DO Company's program and is not in this repository either.
The BIOS column names the image a title is run with; the ROM that ships
with this repository is the project's own hardware self-test, and not a
BIOS.

<!-- compat-gen:table:start -->
### The titles this project holds

| Title | Dump | BIOS | Boots | Runs | Matches | Optimised | Notes |
|---|---|---|---|---|---|---|---|
| Alone in the Dark | Alone in the Dark (USA).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Alone in the Dark 2 | Alone in the Dark 2 (USA).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Another World | Out of This World (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Battle Chess | Battle Chess (USA).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| BattleSport | BattleSport (USA).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Brain Dead 13 | BrainDead 13 (USA) (Disc 1) (RE-1).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| The Daedalus Encounter | Daedalus Encounter, The (USA) (Disc 1).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Doom | Doom (USA).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: inva…; the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: inva…; the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: inva…; the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: inva… |
| FIFA International Soccer | FIFA International Soccer (USA, Korea).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Flashback: The Quest for Identity | Flashback - The Quest for Identity (USA) (En,Fr).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation. |
| Gex | Gex (USA, Europe).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Icebreaker | Icebreaker (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| The Incredible Machine | Incredible Machine, The (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Iron Angel of the Apocalypse | Iron Angel of the Apocalypse - Tetsujin (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Killing Time | Killing Time (USA) (RE1).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Night Trap | Night Trap (USA) (Disc 1).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| PGA Tour 96 | PGA Tour 96 (USA) (RE-1).chd | panafz1.bin | no | no | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Return Fire | Return Fire (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Road & Track Presents: The Need for Speed | Road & Track Presents - The Need for Speed (USA, Europe).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation. |
| Road Rash | Road Rash (USA).chd | panafz1.bin | no | no | not measured | not measured | Brief 055, 2026-11-23: the FZ-1 BIOS ran 600 frames and never reached the title - the bus trace shows no access to any CLIO expansion-cycle window, so the mounted drive was never read. Frames 2 to 600 are the BIOS logo in `assets/boot_animation.ppm`. Traffic: `docs/hardware/brief-055-bus.txt`; the measurement is written up in `docs/modules/xbus.md`, Brief 054: measured run, 2026-11-22. The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation.; the capture shows no picture past the BIOS's own boot animation: the machine presented 600…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Shock Wave | Shock Wave (USA) (RE2).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Slam 'N Jam '95 | Slam 'n Jam '95 (USA) (Alt).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Space Ace | Space Ace (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Space Hulk: Vengeance of the Blood Angels | Space Hulk - Vengeance of the Blood Angels (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Star Control II | Star Control II (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Star Fighter | Star Fighter (USA, Europe).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Star Wars: Rebel Assault | Star Wars - Rebel Assault (USA, Europe).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Starblade | Starblade (USA, Korea).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Stellar 7: Draxon's Revenge | Stellar 7 - Draxon's Revenge (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Super Street Fighter II Turbo | Super Street Fighter II Turbo (USA) (RE2).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Syndicate | Syndicate (USA).chd | panafz1.bin | not measured | not measured | not measured | not measured | The image's SHA-256 is in the catalogue. First run on 2026-12-05 by `tools/library-sweep.sh`. A cell in the table is filled from a measurement record and never from expectation. |
| Wing Commander III: Heart of the Tiger | Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 1).chd, Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd | panafz1.bin | not measured | not measured | not measured | not measured | Two discs; the second is in a playlist. The image's SHA-256 is in the catalogue, and what was measured from the image is recorded in `docs/modules/disc.md`. A cell in the table is filled from a measurement record and never from expectation. |
| Flashback |  |  | no | no | not measured | not measured | not in the acceptance list; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Road & Track Presents - The Need for Speed |  |  | no | no | not measured | not measured | not in the acceptance list; the capture shows no picture past the BIOS's own boot animation: the machine presented 249…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Wing Commander III - Heart of the Tiger (Disc 1) |  |  | no | no | not measured | not measured | not in the acceptance list; the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of t…; the title never started, so it never played; the title never reached the hardware path, and no FZ-1 capture of this title exists to com…; the title does not run in either profile, so there is no title picture to compare; the two… |
| Wing Commander III - Heart of the Tiger (Disc 2) |  |  | no | no | not measured | not measured | not in the acceptance list; the image could not be opened, so there was nothing to run: open disc Wing Commander III -…; the image could not be opened, so there was nothing to run: open disc Wing Commander III -…; the image could not be opened, so there was nothing to run: open disc Wing Commander III -…; the image could not be opened, so there was nothing to run: open disc Wing Commander III -… |

### Measured detail

#### Alone in the Dark

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### Alone in the Dark 2

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### Battle Chess

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### BattleSport

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### Doom

- boots: no — the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: invalid data
- runs: no — the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: invalid data
- matches: unmeasured — the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: invalid data
- optimised: unmeasured — the image could not be opened, so there was nothing to run: open disc Doom (USA).chd: invalid data

#### Flashback

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### Killing Time

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### PGA Tour 96

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### Road & Track Presents - The Need for Speed

- boots: no — the capture shows no picture past the BIOS's own boot animation: the machine presented 249 frames, read 1525760 bytes of the disc in 660 reads, issued 64 drive command bytes and touched the expansion bus (select 4975, poll 4339, command 4854, data 927744, control 3487 accesses); the machine ran 249 frames without stopping
  - evidence: `assets/compat/frames/need-for-speed-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 249 frames, 94568745 instructions, 178325372 cycles, 1525760 disc bytes, capture `assets/compat/frames/need-for-speed-original-native.ppm`
- optimised profile: 249 frames, 94568745 instructions, 178325372 cycles, 1525760 disc bytes
- difference: the same picture, pixel for pixel

#### Road Rash

- boots: no — the capture shows no picture past the BIOS's own boot animation: the machine presented 600 frames, read 6957056 bytes of the disc in 1714 reads, issued 64 drive command bytes and touched the expansion bus (select 30859, poll 24907, command 6369, data 927744, control 33303 accesses); the machine ran 600 frames without stopping
  - evidence: `assets/compat/frames/road-rash-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 600 frames, 161401952 instructions, 322636523 cycles, 6957056 disc bytes, capture `assets/compat/frames/road-rash-original-native.ppm`
- optimised profile: 600 frames, 161401952 instructions, 322636523 cycles, 6957056 disc bytes
- difference: the same picture, pixel for pixel

#### Wing Commander III - Heart of the Tiger (Disc 1)

- boots: no — the title's own boot code never ran: the FZ-1 BIOS drew its logo screen, read 0 bytes of the disc and issued no command to the drive in 4 frames; it never touched the expansion bus (select 20, poll 5, command 0, data 0, control 2 accesses), so it never went looking for the disc; the machine stopped: ResetHeld
  - evidence: `assets/compat/frames/bios-logo-original-native.ppm`
- runs: no — the title never started, so it never played
- matches: unmeasured — the title never reached the hardware path, and no FZ-1 capture of this title exists to compare it against
- optimised: unmeasured — the title does not run in either profile, so there is no title picture to compare; the two profiles drew the same picture for the frames the machine did produce (true), and the Optimised presentation was the declared transform of the Original picture (true)
- original profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, capture `assets/compat/frames/bios-logo-original-native.ppm`, stopped: ResetHeld
- optimised profile: 4 frames, 3879214 instructions, 7426644 cycles, 0 disc bytes, stopped: ResetHeld
- difference: the same picture, pixel for pixel

#### Wing Commander III - Heart of the Tiger (Disc 2)

- boots: no — the image could not be opened, so there was nothing to run: open disc Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd: read error
- runs: no — the image could not be opened, so there was nothing to run: open disc Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd: read error
- matches: unmeasured — the image could not be opened, so there was nothing to run: open disc Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd: read error
- optimised: unmeasured — the image could not be opened, so there was nothing to run: open disc Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd: read error

### The rest of the library

| Title | Developer | Publisher | Released | Regions | Provenance |
|---|---|---|---|---|---|
| AI Shogi | Taito | Taito | 1995-09-14 | JP | public listing |
| Advanced Dungeons & Dragons: DeathKeep | Lion Entertainment | Strategic Simulations, Inc. | 1995-11-20 | NA, PAL | public listing |
| Advanced Dungeons & Dragons: Slayer | Lion Entertainment | Strategic Simulations, Inc. (NA); Mindscape (PAL); T&E Soft (JP) | 1994-09-08 | NA, JP, PAL | public listing |
| Akagi Tōhaiden | Micronet | Micronet | 1996-01-13 | JP | public listing |
| Alfred Hitchcock Presents | Toyota | Panasonic | 1994 | JP | public listing |
| Aqua World: Umibi Monogatari | Mizuki | Mizuki | 1995-10-13 | JP | public listing |
| Armageddon | GoldStar / LG Electronics | GoldStar / LG Electronics | 1996 | JP | public listing |
| AutoBahn Tokio | Sanai Enterprise, Sanyei Shobou | Panasonic | 1995-12-22 | JP | public listing |
| BC Racers | Core Design | GoldStar / LG Electronics | 1995 | NA, PAL | public listing |
| Bakushō!! All Yoshimoto Quiz-Ou Ketteisen | Tose | Yoshimoto Kogyo | 1995-03-24 | JP | public listing |
| Ballz: The Director's Cut | Cave Logic Studios, PF.Magic | Panasonic; BMG Interactive (JP) | 1995-09-13 | NA, JP, PAL | public listing |
| Battle Blues | Shin's Deco | GoldStar / LG Electronics | 1996 | JP | public listing |
| Battle Pinball | Japan DataWorks | Panasonic | 1994-11-25 | JP | public listing |
| Belzerion | Human Entertainment | Human Entertainment | 1994-12-16 | JP | public listing |
| Blade Force | Studio 3DO | The 3DO Company | 1995-10-02 | NA, JP, PAL | public listing |
| Blood of the Zombies |  |  |  |  | the project's earlier list; the public listing does not carry it |
| Blue Forest Story: Kaze no Fūin | Right Stuff | Panasonic | 1996-04-26 | JP | public listing |
| Bonogurashi | Amuse Productions, Bandai Visual | Amuse Productions | 1995-04-21 | JP | public listing |
| Burning Soldier | Genki | Panasonic; Pack-In-Video (JP) | 1994-06-25 | NA, JP, PAL | public listing |
| Bust-a-Move | Microcabin | Taito (JP); Panasonic (NA) | 1995-11-22 | NA, JP | public listing |
| Cannon Fodder | Sensible Software | Virgin Interactive | 1994 | NA, PAL | public listing |
| Captain Quazar | Cyclone Studios | The 3DO Company | 1996-01-29 | NA, JP, PAL | public listing |
| Carrier: Fortress at Sea | RMG Dentsu USA | Panasonic | 1995-04-04 | NA | public listing |
| Casper | Logicware | Interplay Productions | 1996-09-15 | NA | public listing |
| Chiki Chiki Machine Mō Race | Future Pirates | Future Pirates | 1994-03-20 | JP | public listing |
| Chiki Chiki Machine Mō Race 2: In Space | Future Pirates | Future Pirates | 1995-08-11 | JP | public listing |
| Club 3DO: Station Invasion | Studio 3DO | The 3DO Company | 1994-12-06 | NA, PAL | public listing |
| Corpse Killer | Digital Pictures | Acclaim Distribution (NA); Acclaim Japan (JP) | 1995-03-01 | NA, JP, PAL | public listing |
| Cowboy Casino | The Computer Studio, Intellimedia Sports | IntelliPlay | 1995-07-21 | NA | public listing |
| Crash 'n Burn | Crystal Dynamics | Crystal Dynamics | 1993-10-04 | NA, JP | public listing |
| Crayon Shin-chan: Puzzle Daimaou no Nazo | Tose | Bandai | 1995-03-10 | JP | public listing |
| Creature Shock | Argonaut Software | Virgin Interactive | 1996-03-19 | NA | public listing |
| Crime Patrol | American Laser Games | American Laser Games | 1994-11-15 | NA | public listing |
| Cyberdillo | Pixel Technologies | Panasonic | 1996-04-15 | NA | public listing |
| Cyberia | Xatrix Entertainment | Interplay Productions; Electronic Arts Victor (JP) | 1994-11-01 | NA, JP, PAL | public listing |
| D; •D no Shokutaku: Director's Cut | Warp | Panasonic; Sanei Shobo Publishing (JP) | 1995-04-01 | NA, JP, PAL | public listing |
| Defcon 5 | Millennium Interactive | GoldStar / LG Electronics (PAL); Multisoft (JP) | 1995 | JP, PAL | public listing |
| Demolition Man | Alexandria, Inc. | Virgin Interactive | 1994-11-23 | NA, JP, PAL | public listing |
| DinoPark Tycoon | Manley & Associates | MECC | 1994-12-31 | NA | public listing |
| Doctor Hauzer | Riverhillsoft | Panasonic | 1994-04-29 | JP | public listing |
| Doraemon Yūjō Densetsu | Riverhillsoft | Shogakukan | 1995-04-07 | JP | public listing |
| Dragon Lore: The Legend Begins | Cryo Interactive | Mindscape | 1995-10-30 | NA, PAL | public listing |
| Dragon Tycoon Edge | Sala International | Sanyo | 1995-02-24 | JP | public listing |
| Dragon's Lair | ReadySoft | ReadySoft; T&E Soft (JP) | 1994-03-26 | NA, JP, PAL | public listing |
| Drug Wars | American Laser Games | American Laser Games | 1994 | NA | public listing |
| Eigo de Go! | Gakken | Gakken | 1996-02-16 | JP | public listing |
| Emit Vol. 1: Toki no Maigo | Koei | Koei | 1995-04-14 | JP | public listing |
| Emit Vol. 2: Inochigake no Tabi | Koei | Koei | 1995-07-14 | JP | public listing |
| Emit Vol. 3: Watashi ni Sayonara o | Koei | Koei | 1995-09-14 | JP | public listing |
| Escape from Monster Manor | Studio 3DO | Electronic Arts; Electronic Arts Victor (JP) | 1994-03-15 | NA, JP, PAL | public listing |
| F1GP | Dynamite, Opera House | Pony Canyon | 1995-10-28 | JP | public listing |
| Family Feud | Eurocom | GameTek | 1994-05-06 | NA | public listing |
| Fatty Bear's Birthday Surprise | Humongous Entertainment | Humongous Entertainment (NA); Marubeni, Media Vision (JP) | 1994 | NA, JP | public listing |
| Fatty Bear's Fun Pack | Humongous Entertainment | Humongous Entertainment (NA); Marubeni, Media Vision (JP) | 1994 | NA, JP | public listing |
| Firewall: Man vs. Machine | Visionary Media, Inc. | GoldStar / LG Electronics | 1996 | JP | public listing |
| Flying Nightmares | Life Like Productions, Simis Limited | Domark Software | 1995-09-08 | NA, PAL | public listing |
| Foes of Ali | Gray Matter | EA Sports | 1995-12-15 | NA, PAL | public listing |
| Fun 'n Games | Williams Entertainment | Panasonic (NA); Virgin Interactive (JP) | 1995-02-17 | NA, JP | public listing |
| Furopon World | Warp | Warp | 1995-09-14 | JP | public listing |
| Gakkō no Kowai Uwasa: Hanako-San ga Kita!! | JASPAC | Amuse Productions | 1995-08-11 | JP | public listing |
| Game no Tatsujin | Sunsoft | Sunsoft | 1995-06-09 | JP | public listing |
| Goal FH | JASPAC, NHK | Carrozzeria Japan | 1995-10-13 | JP | public listing |
| Gridders | Tetragon | The 3DO Company | 1994-07-13 | NA, JP, PAL | public listing |
| Guardian War | Microcabin | Panasonic | 1994-09-20 | NA, JP, PAL | public listing |
| Hell: A Cyberpunk Thriller | Take-Two Interactive, Tetragon | GameTek | 1994-12 | NA, PAL | public listing |
| Hello Kitty: Asobi no Omochabako | Mizuki | Mizuki, Sanrio | 1995-06-16 | JP | public listing |
| Ide Yōsuke Meijin no Shin Jissen Mahjong | Capcom | Capcom | 1996-06-28 | JP | public listing |
| Idol Janshi Suchie-Pai Special | Jaleco | Jaleco | 1995-01-12 | JP | public listing |
| Idol Mahjong Final Romance 2: Hyper Edition | Infini Entertainment Technology, Video System | ASK Kodansha | 1996-01-19 | JP | public listing |
| Igo Time Trial: Shikatsu Daihyakka | Ematec | Ematec | 1995-08-11 | JP | public listing |
| Igo Time Trial: Thumego 1 | Ematec | Ematec | 1994-08-06 | JP | public listing |
| Immercenary | Five Miles Out | Electronic Arts; Electronic Arts Victor (JP) | 1995-03-16 | NA, JP, PAL | public listing |
| Insect War | Riverhillsoft | Panasonic | 1994-12-16 | JP | public listing |
| Iron Angel of the Apocalypse: The Return | Synergy, Inc. | Synergy, Inc (JP); Synergy Interactive (NA) | 1995-09-22 | NA, JP | public listing |
| Ishida Yoshio Kudan no Igo Seiha | G.A.M. | Electronic Arts Victor | 1995-01-27 | JP | public listing |
| J.B. Harold: Blue Chicago Blues | Riverhillsoft | Riverhillsoft | 1995-11-22 | JP | public listing |
| J.League Virtual Stadium | JASPAC | Electronic Arts Victor | 1994-11-03 | JP | public listing |
| J.League Virtual Stadium '95 | EA Sports | Electronic Arts Victor | 1995-10-27 | JP | public listing |
| Jammit | GTE Vantage | GTE Entertainment | 1994-11-01 | NA | public listing |
| Jikki Pachi-Slot Simulator Vol. 1 | Nexton | Electronic Arts Victor | 1995-07-21 | JP | public listing |
| John Madden Football | High Score Productions | EA Sports; Electronic Arts Victor (JP) | 1994-05-06 | NA, JP, PAL | public listing |
| Johnny Bazookatone | Arc Developments | U.S. Gold | 1995 | NA, PAL | public listing |
| Jurassic Park Interactive | Studio 3DO | Universal Interactive Studios; Panasonic (JP) | 1994-05-10 | NA, JP, PAL | public listing |
| Kakinoki Shogi | ASCII Corporation | Panasonic | 1994-10-21 | JP | public listing |
| Kero Kero Keroppi to Origami no Tabibito | JASPAC, Mizuki | Mizuki, Sanrio | 1995-06-16 | JP | public listing |
| Konpeki no Kantai | Microcabin | Tokuma Shoten | 1995-04-21 | JP | public listing |
| Kurokishi no Kamen | HummingBirdSoft | Panasonic | 1994-05-28 | JP | public listing |
| Lemmings | DMA Design | Psygnosis (NA); Electronic Arts Victor (JP) | 1994 | NA, JP | public listing |
| Lost Eden | Cryo Interactive | Virgin Interactive | 1995-03-01 | NA | public listing |
| Lucienne's Quest | Microcabin | Panasonic (NA); Microcabin (JP) | 1995-09-14 | NA, JP | public listing |
| Macaroni Hōren Shō Interactive | Future Pirates | Toshiba EMI | 1995-01-13 | JP | public listing |
| Mad Dog II: The Lost Gold | American Laser Games | American Laser Games | 1994-09-01 | NA | public listing |
| Mad Dog McCree | American Laser Games | American Laser Games | 1994-01 | NA | public listing |
| Mahjong Gokū Tenjiku | Chat Noir | ASCII Corporation | 1994-06-25 | JP | public listing |
| Mahjong-kyo Jidai: AV Gal Seifukuhen | Micronet | Micronet | 1994-07-20 | JP | public listing |
| Mahjong-kyo Jidai: Ko Gal Hokagohen | Micronet | Micronet | 1995-10-18 | JP | public listing |
| Masters: Harukanaru Augusta 3 | T&E Soft | T&E Soft | 1994-07-09 | JP | public listing |
| Mazer | American Laser Games | American Laser Games | 1995-07-31 | NA | public listing |
| MegaRace | Cryo Interactive | Mindscape; Multisoft (JP) | 1994-05 | NA, JP, PAL | public listing |
| Microcosm | Psygnosis | Psygnosis (NA); T&E Soft (JP) | 1994-03-14 | NA, JP | public listing |
| Midnight Raiders |  |  |  |  | the project's earlier list; the public listing does not carry it |
| Mind Teazzer | Vivid Interactive | Vivid Interactive | 1994 | NA, PAL | public listing |
| Mirai Shōnen Konan Digital Library | Bandai Visual | Bandai Visual | 1995-10-20 | JP | public listing |
| Monoshiri Koro Yūgaku | Shinko Human Create | Shinko Human Create | 1995-12-15 | JP | public listing |
| Montana Jones | Future Pirates | Future Pirates | 1995-01-20 | JP | public listing |
| Murphy da yo Zenin Shūgō | Vantan International | Vantan International | 1994-10-21 | JP | public listing |
| Myst | Microcabin | Panasonic; Microcabin (JP) | 1995-03-17 | NA, JP, PAL | public listing |
| N.O.B.: Neo Organic Bioform | Octagon Entertainment | Sanyo | 1995-12-15 | JP | public listing |
| Nemurenu Yoru no Chīsana Ohanashi | Amuse Productions | Amuse Productions | 1994-12-16 | JP | public listing |
| NeuroDancer: Journey Into the Neuronet! | Electric Dreams Inc. | PIXIS Interactive | 1994-12-06 | NA | public listing |
| Nice Body All-Star Suiei Taikai | BrainBusters, East Wind Corporation | Fuji Television | 1995-05-19 | JP | public listing |
| Nishimura Kyōtarō Travel Mystery: Akugyaku no Kisetsu - Tokyo~Nanki Shirahama Renzoku Satsujin Jiken | Tose | Pack-In-Video, Panasonic | 1994-11-25 | JP | public listing |
| Nobunaga no Yabō: Haōden | Koei | Koei | 1994-09-16 | JP | public listing |
| Nontan to Issho: Hoshino Okurimono | Victor Entertainment | Panasonic | 1995-05-19 | JP | public listing |
| Nontan to Issho: Nohara de Asobo | Victor Entertainment | Panasonic | 1994-06-11 | JP | public listing |
| Novastorm | Psygnosis | Psygnosis (NA); T&E Soft (JP) | 1994-10-07 | NA, JP | public listing |
| Off-World Interceptor | Crystal Dynamics | Crystal Dynamics; BMG Interactive (JP) | 1994-11-23 | NA, JP, PAL | public listing |
| Olympic Soccer | Silicon Dreams, Tiertex Design Studios | Eidos Interactive, Panasonic, U.S. Gold | 1996-04-12 | NA | public listing |
| Olympic Summer Games | Silicon Dreams, Tiertex Design Studios | Eidos Interactive, Panasonic, U.S. Gold | 1996-06 | NA | public listing |
| Oneesan to Issho! Janken Paradise | V.I.P. Corporation | Intarus | 1994-12-16 | JP | public listing |
| Oneesan to Issho! Kisekae Paradise | B.S.S. Corporation | B.S.S. Corporation | 1995-11-22 | JP | public listing |
| Oyaji Hunter Mahjong | Warp | Warp | 1995-07-14 | JP | public listing |
| PO'ed | Any Channel | Any Channel (NA); The 3DO Company (PAL) | 1995-11-06 | NA, PAL | public listing |
| PaTaank | PF.Magic | PF.Magic; BMG Interactive (JP) | 1994-11-03 | NA, JP, PAL | public listing |
| Panzer General | Strategic Simulations, Inc. | Strategic Simulations, Inc. (NA); Mindscape (PAL) | 1995 | NA, PAL | public listing |
| Pebble Beach Golf Links | T&E Soft | Panasonic; T&E Soft (JP) | 1994-03-15 | NA, JP, PAL | public listing |
| Peter Frankl: Puzzle no Tō | TBS Multimedia | Hamlet | 1995-01-13 | JP | public listing |
| Phoenix 3 | Gray Matter | The 3DO Company | 1995 | NA, PAL | public listing |
| Plumbers Don't Wear Ties | United Pixtures | Kirin Entertainment | 1994-09-30 | NA | public listing |
| Policenauts | Konami | Konami | 1995-09-29 | JP | public listing |
| Pretty Soldier Sailor Moon S | Tose | Bandai | 1995-03-17 | JP | public listing |
| Primal Rage | Probe Entertainment | GoldStar / LG Electronics | 1995-12-15 | NA, PAL | public listing |
| Princess Maker 2 | Gainax | Microcabin | 1995-12-09 | JP | public listing |
| Pro Stadium | Workman | Sanyo | 1995-12-08 | JP | public listing |
| Pro Yakyū Virtual Stadium: Professional Baseball | EA Sports | Electronic Arts Victor | 1995-12-29 | JP | public listing |
| Psychic Detective | Colossal Pictures, Electronic Arts | Electronic Arts | 1995-11-10 | NA, PAL | public listing |
| Puppet Tale | Microcabin | Panasonic | 1994-07-23 | JP | public listing |
| Putt-Putt Goes to the Moon | Humongous Entertainment | Humongous Entertainment | 1994 | NA | public listing |
| Putt-Putt Joins the Parade | Humongous Entertainment | Humongous Entertainment (NA); Marubeni, Media Vision (JP) | 1994 | NA, JP | public listing |
| Putt-Putt's Fun Pack | Humongous Entertainment | Humongous Entertainment (NA); Marubeni, Media Vision (JP) | 1994-06-01 | NA, JP | public listing |
| Pyramid Intruder | HighTech Lab. Japan | Taito | 1995-08-11 | JP | public listing |
| Quarantine | Imagexcel | GameTek; Imagineer (JP) | 1995-03-17 | NA, JP, PAL | public listing |
| Quarterback Attack with Mike Ditka | Digital Pictures | Acclaim Distribution | 1995-11-27 | NA | public listing |
| Real Pinball | Japan DataWorks | Panasonic | 1994-03-20 | NA, JP, PAL | public listing |
| Return Fire: Maps O' Death (expansion) | Silent Software | Prolific Publishing (NA); The 3DO Company (PAL) | 1995-12-15 | NA, PAL | public listing |
| Rise of the Robots | Art Data Interactive | Absolute Entertainment (NA); Mirage (PAL) | 1995-03-17 | NA, PAL | public listing |
| Robinson's Requiem | Silmarils | ReadySoft | 1996-04-04 | NA | public listing |
| Royal Pro Wrestling: Jikkyō Live!! | Natsume Co., Ltd. | Natsume Co., Ltd. | 1996-02-23 | JP | public listing |
| Samurai Shodown | Crystal Dynamics | Crystal Dynamics (NA); BMG Interactive | 1994-11-23 | NA, JP, PAL | public listing |
| Sangokushi IV | Koei | Koei | 1995-03-24 | JP | public listing |
| Scramble Cobra | Genki | Panasonic; Pack-In-Video (JP) | 1995-08-11 | NA, JP, PAL | public listing |
| Seal of the Pharaoh | System Sacom | Panasonic (NA); ASK Kodansha (JP) | 1994-06-25 | NA, JP | public listing |
| Sesame Street: Numbers | Viridis Corporation | EA Kids (NA); Electronic Arts Victor (JP) | 1994-03-01 | NA, JP | public listing |
| Sewer Shark | Digital Pictures | Hasbro (NA); Virgin Interactive (PAL) | 1994 | NA, PAL | public listing |
| Shadow: War of Succession | Tribeca Digital Studios | Tribeca Digital Studios (NA); T&E Soft (JP) | 1994-09-02 | NA, JP | public listing |
| Shanghai: Triple-Threat | Activision, Success | Activision (NA); Electronic Arts Victor (JP) | 1994-12-16 | NA, JP | public listing |
| Shelley Duvall's It's a Bird's Life | Sanctuary Woods | Sanctuary Woods | 1994 | NA | public listing |
| Shock Wave 2: Beyond the Gate | Advanced Technology Group 2 | Electronic Arts Studios (NA); Electronic Arts (PAL) | 1995-12-31 | NA, PAL | public listing |
| Shock Wave: Operation JumpGate (expansion) | The Advanced Technology Group | Electronic Arts; Electronic Arts Victor (JP) | 1994-12-06 | NA, JP, PAL | public listing |
| Short Warp | Warp | Warp | 1996-01-15 | JP | public listing |
| Snow Job | iXL Interactive Excellence | The 3DO Company | 1996-05-15 | NA, PAL | public listing |
| Soccer Kid | Team17 | The 3DO Company | 1994-09-15 | NA, JP, PAL | public listing |
| Sotsugyō II: Neo Generation Special | Fill-in-Cafe | Shar Rock | 1995-11-22 | JP | public listing |
| Sotsugyō: Graduation Final | Fupac | Shar Rock | 1994-12-09 | JP | public listing |
| Space Pirates | American Laser Games | American Laser Games | 1995-06-26 | NA | public listing |
| Space Shuttle | Amazing Media | The Software Toolworks | 1994-10-06 | NA, PAL | public listing |
| Strahl | Media Entertainment | Panasonic (NA); Media Entertainment (JP) | 1994-12-02 | NA, JP | public listing |
| Striker: World Cup Special | Rage Software | Coconuts Japan Entertainment JP; Panasonic PAL | 1995-05-19 | JP, PAL | public listing |
| Super Real Mahjong P V | SETA Corporation | SETA Corporation | 1995-12-15 | JP | public listing |
| Super Real Mahjong PIV + Aishō Shindan | Opus Studio | SETA Corporation | 1995-03-10 | JP | public listing |
| Super Wing Commander | Origin Systems | Origin Systems (NA); Electronic Arts (PAL); Electronic Arts Victor (JP) | 1994-05-15 | NA, JP, PAL | public listing |
| Supreme Warrior | Digital Pictures | Acclaim Distribution (NA); Acclaim Japan (JP) | 1994-08-25 | NA, JP | public listing |
| Taiketsu! Rooms | Sanyei Shobou | Sanyo | 1995-08-07 | JP | public listing |
| Tanjō: Debut Pure | Fill-in-Cafe | Shar Rock | 1996-03-22 | JP | public listing |
| Terasawa Takeichi no Takeru | Fun Project | Panasonic | 1994-04-29 | JP | public listing |
| Thayer's Quest | Interplay Productions, Virtual Image Productions | Interplay Productions | 1995-07-18 | NA, PAL | public listing |
| The Eye of Typhoon | Viccom | GoldStar / LG Electronics | 1996 | JP | public listing |
| The Horde | Toys For Bob | Crystal Dynamics (NA); BMG Interactive (PAL); Byse, Inc. (JP) | 1994-03-08 | NA, JP, PAL | public listing |
| The Last Bounty Hunter | American Laser Games | American Laser Games | 1995-10-16 | NA | public listing |
| The Lawnmower Man |  |  |  |  | the project's earlier list; the public listing does not carry it |
| The Lost Files of Sherlock Holmes | Mythos Software | Electronic Arts | 1994-06-01 | NA, PAL | public listing |
| The Perfect General | Game Guild | Kirin Entertainment | 1996 | NA | public listing |
| The Tower | OpenBook Co., Ltd. | OpenBook Co., Ltd. | 1996-03-08 | JP | public listing |
| The Yakyūken Special | Societa | Societa Daikanyama | 1994-11-11 | JP | public listing |
| Theatre Wars: Goraku no Dendō | Scitron & Art | Hamlet | 1994-05-14 | JP | public listing |
| Theme Park | Bullfrog Productions | Electronic Arts; Electronic Arts Victor (JP) | 1995-01-15 | NA, JP, PAL | public listing |
| Time Commando |  |  |  |  | the project's earlier list; the public listing does not carry it |
| Toki o Koeta Tegami: The Letter That Over Came Time | Thinking Rabbit | Panasonic | 1994-05-28 | JP | public listing |
| Tokimeki Mahjong Paradise Special | Sonnet Computer Entertainment | Sonnet Computer Entertainment | 1996-03-01 | JP | public listing |
| Total Eclipse | Crystal Dynamics | Crystal Dynamics; Byse, Inc. (JP) | 1994-01-08 | NA, JP, PAL | public listing |
| Totsugeki Kikan (Karakuri) Megadasu!! | Warp | Warp | 1994-12-16 | JP | public listing |
| Trip'd | Warp | Panasonic; Sanei Shobo Publishing (JP) | 1994-08-06 | NA, JP, PAL | public listing |
| Twinkle Knights | Axes Art Amuse | Intarus | 1995-03-17 | JP | public listing |
| Twisted: The Game Show | Studio 3DO | Electronic Arts; Electronic Arts Victor (JP) | 1994-04-15 | NA, JP, PAL | public listing |
| Uchuu Seibutsu Flopon-kun | WARP | Sanyei Shobou | 1994-08-06 | JP | public listing |
| Ultraman Powered | Tose | Bandai | 1994-03-20 | JP | public listing |
| V-Goal Soccer '96 | Tecmo | Tecmo | 1996-03-22 | JP | public listing |
| VR Stalker | Morpheus Interactive | American Laser Games | 1994-10-13 | NA, PAL | public listing |
| Virtual Cameraman Part 1: Sawada Naomi and Juri Anna | Naxat Soft | Trans-Pegasus Limited | 1995-02-17 | JP | public listing |
| Virtual Cameraman Part 2: Kawai Natsumi and Tachihara Kimi | Naxat Soft | Trans-Pegasus Limited | 1995-03-24 | JP | public listing |
| Virtual Cameraman Part 3: Sugimoto Yumika | Naxat Soft | Trans-Pegasus Limited | 1995-04-28 | JP | public listing |
| Virtual Cameraman Part 4: Fujitani Shiori | Naxat Soft | Trans-Pegasus Limited | 1995-06-02 | JP | public listing |
| Virtual Cameraman Part 5: Ando Ari | Naxat Soft | Trans-Pegasus Limited | 1995-06-30 | JP | public listing |
| Virtuoso | MotiveTime Ltd. | Data East (NA); Elite Systems (PAL); Imagineer (JP) | 1995-07-06 | NA, JP, PAL | public listing |
| Waialae Country Club | T&E Soft | Panasonic(NA); T&E Soft (JP) | 1994-10-20 | NA, JP, PAL | public listing |
| Way of the Warrior | Naughty Dog | Universal Interactive Studios | 1994-08-30 | NA, JP, PAL | public listing |
| Who Shot Johnny Rock? | American Laser Games | American Laser Games | 1994-06-21 | NA | public listing |
| Wicked 18 | T&E Soft | Panasonic | 1995-03-28 | NA, JP | public listing |
| Winning Post | Koei | Koei | 1994-09-16 | JP | public listing |
| Wolfenstein 3D | Logicware | Interplay Productions; Electronic Arts Victor (JP) | 1995-10-19 | NA, JP | public listing |
| World Cup Golf: Hyatt Dorado Beach | Arc Developments | U.S. Gold | 1994-11-15 | NA, PAL | public listing |
| Yamamura Misa Suspense: Kyōto Anba Sansō Satsujin Jiken | Tose | Pack-In-Video | 1994-03-20 | JP | public listing |
| Yū Yū Hakusho | Hudson Soft, Tose | Tomy | 1994-12-23 | JP | public listing |
| Īda Jōji Nightmare Interactive: Moon Cradle - Igyō no Hanayome | Tose | Pack-In-Video | 1995-12-15 | JP | public listing |
| Ōkoku no Grand Chef | Sala International | Sala International | 1996-03-01 | JP | public listing |
<!-- compat-gen:table:end -->

## This list demonstrates, the documentation decides

The oracle for every routine's behaviour is the documentation of the
hardware — the 3DO Company's patents, the SDK, and its own address and
hardware documents. This list is the demonstration that the implementation
is faithful to that documentation: a title that boots, plays and draws what
it draws on a real 3DO exercises the whole path — the CPU, the
coprocessors, the timing, the cel formats, the display list.

So a title failing is not a missing hardware measurement; it is a place
where the implementation and the documentation disagree, and the
implementation is the one that is wrong until the documentation says
otherwise.

Where a difference is visible without a probe — a missing sprite, a wrong
palette, a screen that scrolls where it should not — that difference goes
in the notes with the title it was seen in.

The hardware side, for the rare case something can be read from it:

- the same input is given to the real machine and to the emulator, and the
  output is compared;
- where the difference is not obvious from a screenshot — timing, a
  register value, an interrupt ordering — it is captured as a golden trace
  and kept under `crates/trace/`.

The BIOS is not part of this repository and never will be: it is The 3DO
Company's, and it is not needed to build anything here. The bundled
demonstration ROM is this project's own hardware self-test.

## Why this is the acceptance test and not a nice-to-have

The answer to a question of provenance is a demonstration that the work is
this project's own. A demonstration that the core runs the library — the same library the
hardware runs, with the same behaviour — is the strongest evidence there is
that it was written from the specification and not from somebody else's
implementation.

It is also the evidence a customer or a reviewer would want: not a
promise about how the code was written, but what it does.
