<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Two faults, traced

These are the investigations through November 27 (`bc050ff`). The empty
luma planes and silent output below were observations on those builds.
On November 28, Killing Time wrote noisy luma data and produced stereo
audio. Road Rash played its intro through the desktop audio device.
The earlier traces explain why the next measurements moved to DSP FIFO
delivery and the host audio queue. [DSP follow-up](fmv-audio-followup-2026-11-28.md) ·
[Verified desktop playback](madam-av-2026-11-28.md#desktop-road-rash-intro)

Nothing here was settled by looking at another emulator. [The clean-room
policy](clean-room.md) forbids that as a source even for comparison, so
every question below is answered either from the corpus or by measuring
this tree against the discs.

## The instruments

Each probe answers a particular question. They are diagnostics: they
observe the machine and nothing emulated reads them.

| Probe | What it answers |
|---|---|
| `examples/dsp_probe` | What the DSPP is running: instruction count, input-FIFO reads, audio writes, the loaded program, internal RAM, and a histogram of every address the program reads below `0x100` with the word it finds there |
| `examples/counters_probe` | Per-chip counts per quantum: cel commands and cels, SPORT, CLIO, XBUS, drive, audio samples |
| `examples/clut_probe` | Both banks of the display's colour table after a run |
| `examples/exint_probe` | The expansion-bus interrupt condition against the CD endpoint's poll byte |
| `examples/stall_trace` | Guest state and bus traffic at a boot stall |
| `examples/guest_probe` | What the title's own code is doing: the hottest program-counter buckets, every instruction of a chosen loop with its register file, that loop's memory traffic alone, which instruction writes a DRAM window (or that nothing does), and the instructions leading up to the first execution of an address |

## The silence

### What it was: AUDLOCK

The DSPP executed **seven instructions in a whole run of Battle Chess**.
Not seven thousand — seven. It ran its program once, slept, and was never
woken.

The corpus says why. A program selects its cyclic restart: "cyclic resets
occur either in response to the counter 320 underflow output or in
response to an externally supplied AUDWS signal… known as audlock", and
"the DSP can enable or disable audlock by setting or clearing an audlock
bit in the processor (address 3EB)" (WO 94/16383, pp.19‑20). The Opera
Hardware Specification §3.13.1 p.73 names the other signal: "one edge of
this left/right signal can generate a DSPP restart", at typically
44.1 kHz, and "the selection of which signal (DSPP down counter or
left/right) is used to actually cause the DSPP restart is made by
AUDLOCK".

A title using the audio folio writes AUDLOCK and **zeroes its reload
register**, which switches the down counter off — "if the value in reload
register 336 is zero, cycling is disabled". It is relying on the edge.
This tree implemented only the down counter, so nothing ever restarted
the program.

Wiring the edge to the sample clock that was already there took Battle
Chess from 7 DSPP instructions to 19,534,588 over the same 2,500 quanta.
A board-level test asserts one instruction without audlock and a restart
every sample with it.

### What it is not

- **Not the output path.** A test drives the whole of it in one program:
  the CPU puts a word in the external-input store, the DSPP moves it to
  `EO 0x3FE`/`0x3FF`, the board latches it on the left/right edge, and it
  reaches the host as a non-zero stereo sample.
- **Not a starved input.** RAM→DSPP DMA delivers tens of millions of
  words and advances its buffers correctly — address forward, length
  down, interrupt raised at the end, reload from the next pair.
- **Not the input FIFOs.** Killing Time reads `0x0F0`, `0x0F1` and
  `0x0F2` between 400k and 800k times each, and 507,426 of those reads
  return a non-zero word. The whole RAM→DMA→FIFO→program chain is sound.
- **Not the semaphore wiring.** The CPU window at `0x17D0`/`0x17D4` is at
  the address the corpus gives, writes route to the DSPP's semaphore and
  reads return its word and status. Battle Chess's program polls the
  status 536,708 times and reads `0` every time because the guest never
  writes it, not because the read is broken.
- **Not the colour table** (that one belongs to the other fault, below).

### What it is

Both titles leave **the exact pair they feed to the latches at zero**,
while everything around that pair computes:

| | `iram[0x105]` | `0x106` | `0x107` | `0x108`… |
|---|---|---|---|---|
| Battle Chess | `0x343c` | **0** | **0** | `0x0b6b`, `0x00a2` |
| Killing Time | `0x4914` | **0** | **0** | `0x0b84`, `0x0012`, and `0x10E`–`0x111` live |

Battle Chess's program, decoded: word 10 is `9bfe` with operand `8106` —
a move from internal RAM `0x106` to the audio left latch — and word 12 the
same for `0x107`. Words 14 and 16 are `9906`/`9907` with operand `c000`,
an immediate zero: the pass outputs the previous accumulator and then
clears it. So writes to that pair work; the accumulation into it never
happens.

Per sample the program reads eight gains of `0x2000` from the EI store at
`0x0B`–`0x12` (mirrors of `0x8B`–`0x92`, where the CPU writes them),
the semaphore status and the clock counter — and never an input FIFO.
Execution covers only PCs `0x00`–`0x53` of a 512-word program; everything
above `0x54` is never reached.

### Where to look next

The unreached four-fifths of the program is the obvious place. The
conditional branch at word 22 (`ec1e`) targets `0x21e`, which is past the
512 words that have memory — the program counter is ten bits wide (WO
94/16383 p.6: "the low-order 10 bits NRC… 10-bit output which forms the PC
bus") but Opera Hardware Addresses p.33 says "only 2000-27FF have mem".
What the upper half reads is not in the corpus and this tree returns zero
rather than inventing an alias. Settling that, from a document or a trace,
is the next step; so is finding what condition gates the voice loop.

## Killing Time's garbled intro

The 3DO logo and the title's own copyright screen come out correct. Frames
104–107 of a 700-frame capture are the title screen, 108–110 are black, and
from frame 111 the picture is colour noise for the rest of the run: coarse
blocks over the upper two fifths, finer ones below, inside a black border.

The short answer is that **the display is showing exactly what the title
wrote, and the title wrote it because half of its own source data is
missing.** Killing Time draws this screen with the CPU — not one cel-engine
command in 1,600 quanta — by converting a planar luma/chroma image into
frame-buffer pens, and the luma plane it reads is 23 KB of zeros that
nothing in the machine ever writes. What survives is the chroma, so every
block comes out a flat, saturated colour with no brightness in it.

### The display path is not the fault, and this time it was checked

- **The colour tables are the identity.** Both banks hold
  `CLUT[i] = i * 255 / 31`, so a pen's five-bit fields come out as
  themselves. Every colour in the captured frame inverts exactly onto a
  pen: the greys at the left margin are pens 12 and 16, and a sampled
  block is pen `0x2aa6` = R 10, G 21, B 6. Nothing is being looked up
  wrongly.
- **The frame buffer already holds the noise.** Rendering the raw VRAM
  dump straight out as a 320x240 LRFORM image — word *n* carrying the
  pixel at `(x, 2y)` in its upper half and `(x, 2y+1)` in its lower —
  reproduces the captured frame. The scanout, the weave and the
  interpolator are all reproducing their input.
- **The noise has the shape of the writes.** VRAM holds 5,434 runs of
  exactly four identical words against 99,959 runs of one, and the
  captured frame resolves into flat 4x4 pixel blocks. That is the shape
  of the title's own store instruction, not of anything in CLIO.

### What the title's renderer actually is

Two straight-line blocks, `0x000afdec`–`0x000b0188` and
`0x000b2fc0`–`0x000b3488`, about 540 instructions between them, run over
and over. Their only memory traffic is six block transfers:

| | |
|---|---|
| `LDMIA r12!, {r3,r4,r5,r6}` / `{r3,r4,r5,r7}` | luma source, 64 bytes per pass |
| `LDMIB r14!, {r10,r11}` | chroma source and its running state |
| `STMIA r13!, {r0,r2,r3,r5}` / `STMIA r14, {r3,r4,r5,r6}` | four frame-buffer words |
| `STMDB r14, {r10,r11}` | the chroma state written back |

Each four-word store covers four LRFORM columns, which is four pixels
across and two down; the pointer then steps by `0x500` — one 320-word
frame-buffer row — and stores four more. That is the 4x4 block.

The arithmetic between the loads is a luma/chroma to RGB conversion done
two pixels at a time in one register. `r13` holds `0x03e003e0`, the green
field of two packed RGB555 pixels, and the three channels are formed as
`Y + U`, `Y + V` and `Y + k - V/2 - U/4` before being masked into place.
`r10` and `r11` are built by `AND r10, r1, #0xff000000` followed by two
`ORR`s that replicate that byte into all four lanes: the chroma is one
8-bit value per block, taken from the top byte of a fixed-point
accumulator.

### The luma plane is empty, and nothing fills it

- `LDMIA r12!` walks upwards from `0x001c2358`, 64 bytes a pass. **Every
  word it loads is zero.** Forty consecutive passes, from `0x001c2398` to
  `0x001c2dd8`, load four zero words each; the DRAM dump has the whole
  span `0x001c2334`–`0x001c8000` at zero.
- **Nothing writes it.** Stepping 60,000,000 instructions through the host
  runner — so the drive keeps being serviced exactly as in a normal run —
  and comparing the DRAM window after every instruction, no instruction
  writes `0x001c2358` or `0x001d0000`.
- **There is no decoded luma anywhere else either.** Scanning all 2 MB of
  DRAM for a 69,120-byte window that reads as a continuous-tone 8-bit
  image gives a best mean absolute difference between adjacent bytes of
  75 out of 255. Every candidate is noise; no such plane exists.
- **The chroma source is in written memory.** `LDMIB r14!` reads from
  `0x0013cb94`, inside a region the dump shows as live. So the colour
  arrives and the brightness does not, which is precisely what the picture
  looks like.
- The span the luma pointer walks carries memory-allocator free-list
  headers — a size word of `0x8000` and a link — rather than image data,
  and the writes that do land in it come from the allocator at
  `0x0000e194`/`0x00016240`, not from a decoder.

### What that rules out

- **The disc path delivers correct bytes.** DRAM holds byte-exact
  contiguous copies of the disc: 28,709 bytes at DRAM `0x0a7000` matching
  sector 328,022 onwards, and a run at `0x117220` matching sector 419 for
  8,064 bytes and continuing at sector 422 offset 1,920 for another 8,080.
  Nothing is being dropped or duplicated on the way in.
- **The machine has not crashed.** At advance 620 — the moment the title
  screen ends — 98% of instructions are a four-instruction spin at
  `0x000284e8`. That is the kernel's idle task, not a hang: the string
  `IdleTask` sits at `0x000285b4` immediately after the literal
  `0x000284e0` that names its entry point. By advance 1,500 the idle task
  is down to 29% and the converter has the rest.
- **The memory fence is not refusing the writes.** Opera Hardware
  Addresses p.15 puts `FENCE0`–`FENCE3` at MADAM `0x0218`, `0x021C`,
  `0x0238` and `0x023C`, and Killing Time writes all four 3,320 times.
  `mmu::fence` decodes them but is not wired to the bus, so no write is
  refused anywhere in this tree; the empty buffer cannot be a fence
  violation.
- **It is not the cel engine.** Across 1,600 quanta the title issues no
  cel-engine command at all, and the counters distinguish "never asked"
  from "asked and declined" and from each refusal reason. All zero.
- **It is not being blitted.** SPORT reports three page transfers against
  301 flash fills for the whole run.

### The plane is the EZFlix decoder's output

The converter's source is no longer anonymous. `0x000af9f0` takes a
descriptor and a pointer to `{chroma_state, descriptor}`. The descriptor is
`0x000bd0c4`, one row of the 2x3 pointer array at `0x000bd0b8`, and it holds
`0x001b4b14`, `0x001aeb04` and `0x001ad2f4` — the three planes of the second
frame. The first frame's planes are `0x001c2344`, `0x001bc334` and
`0x001bab24`. The allocator loop at `0x000a2e34` carves them out as `P/2`,
`P/2` and `P/8` with `P = [0x000bd188] * [0x000bd18c] = 0x100 * 0xc0`, so
the picture is 256x192 and the converter walks plane 0, the full-size luma
plane, from its base plus `0x14`.

The producer is **EZSqueeze**. The string `Error this version of the
EZSqueeze decoder does not support 2 bit per pixel mode` sits at
`0x000a6bd1`, the decoder's init entry points are `0x000a6b1c` and
`0x000a6b64`, and the public wrapper is `0x000a6e88`. Stepping 120,000,000
instructions through the host runner, `0x000a6b64` is never executed, so
the plane is never written. That is the picture.

**The disc side is not the problem.** Walking the disc by sector puts the
movie's container in sector 495: `CTRL`, `MRKR`, `EZFL` (length `0x3c`),
then `FHDR` (`raw `, 256 x 192, `0x336` frames) and `FRME` chunks. The title
parses that header into DRAM at `0x0013caf4`, including the frame table at
`0x0013cb34`, so the container reached the player intact.

Neither is delivery. The streamer's 32 KB blocks are in VRAM, not DRAM, and
at advance 1200 three of them hold live chunks:

| block | payload |
|---|---|
| `0x0024b000` | `EZFL 0x361c`, then `FRME` and frame bytes |
| `0x00263054` | `SNDS 0x3f70`, then `SSMP` |
| `0x0026b070` | `EZFL 0x361c`, then `FRME` and frame bytes |

Each block is `0x1c` bytes of header plus `0x8000` of payload, and the ring
runs `0x0026b070 -> 0x00263054 -> 0x0025b038 -> 0x0025301c -> 0x0024b000`.
The drive, the filesystem and the streamer are all delivering frames; the
frame bytes are inside the machine.

### The consumer is not EZQ, and it was never running

**This corrects the reading above.** `0x0009be80` is a chunk handler, but
it belongs to the EZQ library (`0x0009b000`–`0x000a1000`) and nothing on
this disc calls it. Scanning all 2 MiB of DRAM finds no `BL` and no
literal anywhere that targets `0x0009be80` or its prologue at
`0x0009be7c`. The only three calls to the decoder entry behind it,
`0x000a6900` at `0x0009bf28` and `0x0009bfc4` and `0x000a6904` at
`0x0009bf48`, are inside that same routine. A first-execution trap on
`0x000a6b64` from boot for 120,000,000 instructions never fires, and
`cover` over `0x0009b000`–`0x000a1000` from advance 120 for 30,000,000
instructions executes not one bucket of it.

So EZQ, `EZFlixSubsThread` (`0x001d0780`) and `freeEZFlixQueue`
(`0x001cdca0`) are linked into this build and dead: they are the decoder
*behind* a player the title never uses. The same goes for the streamer
objects that were said to agree — the `0x290` bytes at `0x001e84d0` are
indeed identical at advance 900 and 1200, but that is a streamer idling,
not a consumer that stopped.

The player that does run is a second library, `0x000a26dc`–`0x000a31d4`,
built around one state block at `0x000bd09c`. Fifteen code sites load
that pointer and every one of them is inside the library, so it is
self-contained and the title passes the block in. Its layout comes from
the code and from the DRAM dumps:

| offset | meaning | advance 900 | advance 1200 |
|---|---|---|---|
| `+0x00` | state, capped at 3 | 0 | **3** |
| `+0x08` | plane row selector | 0 | 0 |
| `+0x0c` | format word `0x010000c0` | 0 | set |
| `+0x1c`..`+0x30` | two rows of three planes | set | set |
| `+0xec`, `+0xf0` | width 256, height 192 | `0x100`, `0xc0` | same |
| `+0xf4` | open flag | 0 | `0x01000000` |

`0x000a2e34` allocates the six planes — it is the function that writes the
array at `0x000bd0b8`, which is exactly `state+0x1c`. `0x000a2c34` opens
the player: it allocates the `0x140`- and `0x40`-byte buffers, creates
three items, registers a callback at `+0x80`, and hands the player to a
kernel service with `svc #0x10000` and selector `0x405`, keeping the
result at `+0x3c` (`0x00010258`, non-zero). `0x000a3170` draws only when
`+0xf4` is non-zero and `+0x00` is at least 2; `0x000a2a70` then converts
plane row `[+0x08]` through `0x000af9f0` and blits it with `0x000b2e5c`.

That gate is **satisfied at advance 1200**, and the state is not stuck at
900 either: it moves from 0 to 3 between the two dumps. The player keeps
running and keeps drawing. What it draws is an empty plane:

- `watch` on `0x001c2344` for 2,000,000 steps **from advance 900** reports
  "nothing wrote" — the 23 KB luma plane is still untouched long after the
  point where the consumer was said to have stopped.
- `0x000bd0a4`, the row selector, is written on every draw by `0x000a3158`
  and `0x000a3164`, flipping 1 and 0, so both plane rows are selected in
  turn and both are equally empty.
- The delivery messages are still where they were: the `0x44`-byte nodes
  at `0x001d6310` and `0x001d6e10` are word-for-word identical at advance
  900 and 1200, still linked into the streamer's queues with their VRAM
  payload pointers (`0x00263054`, `0x000d5eac`) intact. Nothing dequeues
  them.

The DSP is not doing the decode either. `dsp_probe` at advance 1200 samples
87 program counters, with `0x0000` and `0x002d` covering 1,045 of 1,200
quanta, a 512-word resident program, and 2,500 audio writes of which none
are non-zero. That is an idle audio program, not EZSqueeze.

So the chain is proven up to the last hop, one hop earlier than before:
the frames are on the disc, the drive delivers them, the streamer holds
them in VRAM, the movie player is open and drawing — and **no decoder ever
runs**, because the only decode path in the image is the one no caller
reaches. There is no consumer that started and stopped; there is a player
that was never fed.

### The stall in the trace was the instrument

A supervisor-call trace answers the next question in a different servicing
regime. Stepping one instruction at a time through the runner — so the
drive is polled after every instruction — from advance 600 for 16,000,000
steps, the title's last execution anywhere in `0x000a0000`–`0x000c0000`
is at instruction 56,406,043 of that run (`0x000af3c0`). After that the
frames keep completing for another ~7,000,000 instructions and the title
executes nothing: only the kernel runs.

The final calls before that silence are all audio-folio and DSP-item
services, in this order:

```
0x000a57b4: svc #0x010025 r0=0x00030265
0x000a57c0: svc #0x010003 r0=0x00030265
0x0001651c: svc #0x010007 r0=0x000a0399 r1=1 r2=0x00001000
0x0001625c: svc #0x010007 r0=0x000a0399 r1=1 r2=0x00001fb0
0x000162ec: svc #0x010006 r0=0x000a0399 r1=0x000de050 r2=0x000d7fb4
0x00016938: svc #0x010006 r0=0x000a0399 r1=0x0004009d r2=0x0004009d
0x000ae0bc: svc #0x010000 r0=0x0000010e
0x000a586c: svc #0x010018 r0=0x00040265
```

So in this regime the whole title stops, not one decode thread, and it
stops inside the audio/DSP path. That also settles a loose end: the
`0x000a039a` that appears in the two delivery messages and in the
`Stream` item is an **item number** (the DSP task), not a code pointer —
which is why no `BL` ever matched it.

**That stall is the instrument, not the machine.** These trace modes step
one instruction at a time and poll the drive after each one. The DRAM
dumps were taken with the ordinary 125,000-cycle advance, and the two
regimes disagree, so the question was put to two measurements that keep
the ordinary advance: 1,400 advances, no per-instruction stepping, with
the counters living in the write path rather than in the sampler.

- `writes` — every 256-byte page of code that writes VRAM, with the last
  advance it did. The converter pages are still writing at the end:
  `0x0b31`, `0x0b32` and `0x0b34` with 288,000 writes each and
  `last_advance=1396`, `0x0afe`–`0x0b01` with 144,000 each and
  `last_advance=1393`, and the last VRAM write by any page at advance
  1399 of 1,400. The title is alive and drawing to the end.
- `watchadv` — the same question for the plane. Nothing writes
  `0x1c2344` or `0x1b4b14` in 1,400 advances.

So the title does not stop, and the 56 M figure is an artefact of
one-instruction stepping, as is the earlier `hot`-at-900 reading (which
drove the machine with no peripheral service at all). The fault is
unchanged and now verified in the faithful regime: **the title draws every
frame from a luma plane that nothing ever writes.**

One instrument note for the next person: `set_access_trace` records only
CLIO/MADAM/SPORT and similar device cycles — DRAM, VRAM and ROM are
excluded by design — so it cannot be used to watch code or data in DRAM,
and an empty trace is not evidence that nothing ran. `writes` uses the
VRAM write attribution instead, which is counted in the write path and is
sampled rather than recorded per cycle.

### Where to look next

1. **The service the player opened.** `0x000a2db8` calls
   `svc #0x10000` with `r0 = 0x405` and keeps the result at `state+0x3c`.
   A per-call trace at the selector dispatcher `0x000381a4`
   (`LDR pc, [r9, r12, LSL #2]`, table base `[0x00040510]`) names that
   service. Two delivery messages are still queued at advance 1200, so the
   question is whether the player's port is dispatched at all.
2. **Which decoder the streamer is feeding.** The `ezflix225.dsp` name sits
   at `0x000a2f03` inside the player library, so the decode may be a DSP
   task rather than CPU code. `dsp_probe` dumps the 512-word resident
   program, and the disc's own `.dsp` file can be compared against it word
   for word.
3. **The remaining dead ends, so nobody repeats them.** The EZQ *player*
   path in `0x0009b000`–`0x000a1000` is linked but uncalled — its chunk
   handler `0x0009be80` and everything behind it never run, though the
   audio-channel code at the top of the same library (`0x000a0000`–
   `0x000a0b80`) does. `0x00070000` is a kernel relocation scratch area,
   and the 30,000 instructions that appear to run there are the kernel
   copying a block in and out, not the title crashing.

`examples/guest_probe` is the instrument this took, and it is in the tree:
`hot` finds the working loop, `loop`/`mem` read it with the register file,
`watch` answers "what writes this address, if anything", `trap` prints the
instructions leading up to the first execution of an address (or of a
`lo-hi` range), `cover` reports which part of a program-counter region
ever executes, `swi` counts supervisor calls by number, and `writes` and
`watchadv` ask the same questions with the ordinary advance budget — use
those two whenever the answer has to be a machine behaviour rather than a
property of one-instruction stepping.

## The stall: two more eliminations

Both of these looked like the cause and are not.

- **No command is being dropped.** The endpoint holds a refusal when a
  command arrives while the previous reply is still in its FIFOs, and
  refuses every further command byte until the host clears it — and
  nothing in the front ever calls `retry()` or `discard()`, so a single
  refusal would deafen the drive permanently. It never happens: Road
  Rash, Flashback and Battle Chess all report `refused=0` over 2,500
  quanta.
- **Titles do arm the expansion interrupt.** The per-FIFO interrupt
  enables live in D0–D2 of the host poll byte, and the bits ever written
  come to `0xf3` — D0 and D1 among them. So EXINT failing to assert is a
  symptom of a drive with nothing pending, not of an enable the guest
  never set.

Road Rash's freeze has its own shape, distinct from Need for Speed's: 13
bus cycles per device selection rather than 171, five cel commands and
six cels rather than none, and the drive stopped at 16.4 MB. What it
shares with the others is the end state — `INT0EN` has EXINT enabled,
nothing enabled is pending, and the kernel idles.

## Road Rash's colour

Road Rash now reaches a race — two riders on a road, roadside scenery,
the speedometer and handlebars across the bottom — and the whole scene
is magenta. Mean channel values over that frame are R 113, G 41, B 147,
on photographic content with trees and grass. PGA Tour 96's grass is
correctly green, so green works in general; this is particular to Road
Rash.

What has been established:

- **Byte order and pixel layout are correct, and the obvious theory was
  wrong.** Sampling the framebuffer gave perfectly balanced channels
  when read little-endian (R 13.2, G 14.4, B 13.2) against a green-starved
  big-endian reading (G 4.9) — which looked conclusive until both were
  rendered and looked at. Big-endian is the coherent race scene;
  little-endian is noise. The balanced averages were an artefact of
  scrambling the data. Statistics proposed it; the picture refuted it.
- **The framebuffer is entirely CLUT-coded.** Not one of its 76,800
  pixels has bit 15 set, and 76,210 of them are non-zero. So the colours
  come from the display's colour tables, not from the pens directly —
  and a correct picture in wrong colours is exactly what a palette
  mismatch looks like.
- **The palette path is busy.** The title delivers 118,584 colour words
  over 3,000 quanta, more than PGA Tour 96's 66,379.
- **What the table holds at the end of a run is a near-linear grey
  ramp** — `00 08 10 18 20 29 31 39 41 4a 52 5a 62 6a 73 7b` across the
  first sixteen pens of the current bank, in all three channels. Through
  a ramp like that, each channel is scaled about equally, so a
  green-starved pen stays a green-starved colour.

So either the title's own decode is writing green-starved pens, or its
real palette is being loaded and then replaced by this ramp before the
snapshot is taken. Distinguishing those two means sampling the tables
during the frame rather than after it, and looking at what the 118,584
colour words actually carry.

## Need for Speed's NVRAM banner: the machine formats its own store

Road & Track Presents - The Need for Speed drew one picture and stopped.
Over 2,500 frames it produced **1 distinct frame after frame 150**: a red
band across the top of a black screen reading **"NVRAM Full: Configuration
not saved!"**, in the title's own glyphs. The cel engine drew 65 cels and
17,232 pixels for that banner and then nothing more, the drive stopped at
660 reads and 1,525,760 bytes, and the CPU ran on at full speed in a loop
of its own. Pad presses made no difference.

### What the title actually asks the store

`crates/front/examples/nvram_probe` records every NVRAM bus access this
machine makes. Over 2,000 quanta there are exactly four bursts:

| quantum | reads | writes | what |
|---|---|---|---|
| 1 | 29,384 | 0 | the ROM reads the whole store |
| 2 | 4,377 | 33,761 | the ROM finishes reading and writes it all back |
| 575 | 264 | 0 | bytes 0-131, then bytes 225-356 |
| 686 | 132 | 0 | bytes 0-131 again |

Every access is a word access, every one is delivered, and **not one byte
is written after the ROM's power-on pass.** The two late bursts are two
132-byte reads at byte 0 and one at byte 225 — word addresses
`0x03140000`-`0x0314020c` and `0x03140384`-`0x03140590`, because the part
is one byte per 32-bit word (Technical Guide §3-1-4, printed p.3-3).

The ROM's pass is a **non-destructive** test, which is worth knowing
because it looks destructive. Seeding the store with `0xa5`, `0xff`,
`0x5a`, `0x01` or a 7n+1 ramp before the first instruction and reading it
back afterwards returns the seed byte for byte; the 989 non-zero writes it
makes with a blank store are a walking data pattern on a handful of cells,
restored before it finishes. The ramp also proves the addressing end to
end: byte 225 of the ramp is `0x28`, and the read at offset `0x384`
returns `0x28`.

And the title's verdict does not depend on the contents at all. The same
four bursts, at the same quanta, with the same counts, happen for every
one of those fills. Whatever the title reads, none of those fills is what
it is looking for.

### What the corpus says, and what it does not

It settles the part and nothing else. The Opera Hardware Specification
§2.8.2 (printed p.31): "Then NVRAM capability is currently implemented as
32Kbytes of battery backed up SAAM. This hardware is accessed via the
normal byte per word access of the slowbus." The Panasonic FZ-1 Technical
Guide §3-1-4 (printed p.3-3): "SRAM area is assigned in the 03140000 to
031?FFFF range, but only the lower byte (8 bits) of the word (32 bits) is
meaningful, writes to upper 24 bits has no mean and reads from upper 24
bits is read as '0'" and "SRAM is backed up by Lithium battery." The
Addresses document §2.2 (printed p.21) places SLOW1 at `x'3140000'` and
notes that only the eight low data bits are usable. The SDK's
`hardware_addrs.h` gives `NVRAM_ADDR 0x03140000`.

**No document in the corpus says what the part holds.** Not when it is
new, not after it has been used, and nothing about a filesystem in it.
§6.1.2's release-from-reset list does not mention it. So the store cannot
be filled from the corpus, and filling it from anyone else's work is out
of bounds.

### The machine writes it itself

It does not have to be filled by hand. Booted with an **empty drawer** —
`nvram_probe <rom> - 600`, which starts the ROM with no disc mounted — the
same ROM writes its own filesystem into the store: 20 bytes at quantum
374, 152 at quantum 441, then reads 132 back. The store ends holding 41
non-zero bytes, among them the ASCII `nvram` at byte 0x28 and the value
`0x8000` — the part's own size in bytes — at byte 0x50. Nothing in this
project chose any of that; the machine's own software wrote it, which is
the only way a store's contents can reach this tree.

Hand that store to the same title and it goes to work:

| | blank store | the machine's own store |
|---|---|---|
| distinct frames after 150, of 2,500 | **1** | **7** |
| drive reads | 660 | 8,320 |
| disc bytes | 1,525,760 | 34,357,248 |
| NVRAM writes by the title | 0 | 3,328 bytes over quanta 810-813 |

The banner is gone. The title shows the Electronic Arts screen, then its
own "THE NEED FOR SPEED" title card, then its attract art, and it writes
its configuration into the store, which is what it was complaining it
could not do.

### Reproducing it

```
cargo build --release -p retro3do-front --example nvram_probe
cargo build --release -p retro3do-front --bin retro3do-front

# what the title asks the store, and what it gets back
./target/release/examples/nvram_probe $BIOS "$NFS" 2000

# the same with the store seeded, to show the ROM's sweep is not destructive
RETRO3DO_NVRAM_SEED=a5 ./target/release/examples/nvram_probe $BIOS "$NFS" 750

# let the machine write its own store, with nothing in the drawer
RETRO3DO_NVRAM_OUT=nvram.bin ./target/release/examples/nvram_probe $BIOS - 600

# and hand it to the title
./target/release/retro3do-front --rom $BIOS --disc "$NFS" \
    --profile original --speed faster --nvram nvram.bin \
    --headless out --frames 2500
```

### What that makes the defect

Not the NVRAM device, which measures correct against all three documents.
The machine had **no battery**: nothing carried the store from one run to
the next, so the store the ROM formats could never be the store a title
later reads. `crates/front/src/battery.rs` is the cell —
`--nvram PATH` on the command line, `nvram.bin` in the window's saves
directory — and `front.battery` records the choice.

What is still wrong: the command line requires `--disc`, so the
empty-drawer boot that makes a store usable is reachable only from the
probe. An empty drawer is already a first-class state of the drive
(`shell.rs`, "an empty drawer is an ordinary state of the machine"); it is
not yet a first-class way to start one, because `Machine::boot` takes a
disc. Until it is, a new installation cannot format its own store the way
a new console does.

The seven distinct frames are also not yet a moving picture in the sense
the other nine titles are: the title changes picture at frames 1319, 1472,
1745, 1816, 1977 and 2216, so something is advancing roughly every 150
frames rather than every frame. Whether that is the title's own attract
pacing or a second stall is not settled here.

## Two readings corrected along the way

Both are recorded because each one looked like a finding first.

- **A program word whose low ten bits are `0x3FE` is not necessarily an
  audio write.** Killing Time's `83FE` decodes to SLEEP — special
  operation 0 with address bits 9:7 set — and only Battle Chess's `9BFE`
  is the move. A heuristic that matched the low bits reported audio writes
  in a program that makes none.
- **A suspected colour fault in Road Rash is not established.** Its frozen
  frame reads magenta, but green carries its full 8-bit range across 249
  distinct values to 255, so no channel is truncated, and the frame is
  frozen rather than smeared: frames 700, 760, 820 and 900 are
  byte-identical.

- **The DSPP is not dropping branches.** A suspicion stood for a while
  that redirects were being armed and then lost: a large count of passes
  appeared to reach the sequencer's epilogue with a pending jump still
  unapplied. Counting the whole lifecycle settles it. Over a Killing Time
  boot the DSPP arms **7,445,081** redirects and takes **7,443,304**; the
  other **1,777** are thrown away by a reset that landed while one was
  armed, and the unexplained gap is **zero**. Those 1,777 are correct:
  AUDLOCK resets the sequencer on the AUDOUT L/R edge, and WO 94/16383
  pp.19-21 says "All sequential logic will be zeroed and the DSP program
  will start afresh" — an armed redirect is sequential logic. The earlier
  count was measuring passes through a path, not redirects lost.

## And two readings that were the hardware

Neither was a fault, and both are easy to "fix" by mistake.

- **An arithmetic instruction in a branch latency slot is discarded.**
  WO 94/16383 p.31: except for the special instructions and BFM, the fetch
  controller "merely ignores the instruction in NRC 110 if JUST_BRANCHED
  is set".
- **The CPU's DSPP windows stop short of their nominal ranges, and
  `write_code` caps at 512 words.** Opera Hardware Addresses p.33
  annotates every one of them: "only 1800-1BFF have mem", "only 2000-27FF
  have mem", "only 3000-30FF have mem", "only 3400-35FF have mem".

## A trap worth knowing

The program's moves to the DSPP's EO registers go through
`<Dsp as DataMemory>::write`, not the arithmetic `DspDataPort`. An audio
counter placed in the latter reports zero no matter what the program does.
That cost an afternoon.
