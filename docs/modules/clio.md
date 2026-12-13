# CLIO

The CLIO is the 3DO's system controller: it bridges the CPU, the coprocessors
and the peripherals, owns the interrupt controller and the timers, counts the
video beam, and holds a random-number source that software uses for seeds.

## What the corpus says

- The register map and the memory map come from the 3DO SDK headers
  (`hardware.h`), cross-checked against the system patents.
- The interrupt path and the DMA channels are described in WO 94/10641.
- *Opera Hardware Specification*, sections 2.5 and 3.2.3–3.2.4, specifies
  counter restart windows, safety limits, line origin and field numbering.
- US 5,502,462 describes interlaced fields and synchronization signals.
  US 5,742,778, named in the brief, is absent from this corpus. Neither
  the available patent nor the address map establishes CLIO clock divisors.
- The random source's *sequence* is not described anywhere in the corpus.
  Page 23 identifies writable `SEED` and read-only `RAND`, the currently
  running number. Sampling and sequence are explicit project choices.

## The register map

`crates/core/src/clio.rs` implements the CLIO's register map and the state a
reset leaves behind. The offsets and the bit layouts come from The 3DO
Company's own address map, *Opera Hardware Addresses*, 20 October 1993,
section 2.4 "CLIO", pages 20-33 (`corpus/hardware/`; the text extraction in
`corpus/text/` is a convenience, and the PDF is the authority).

Three things in that document decide how a read and a write are dispatched:

- **Offsets are byte offsets from the base, and the register select is
  A15:A2.** "All of these addresses are BYTE offsets from the appropriate
  hardware base ... The hardware at these addresses will only respond
  correctly to WORD accesses. The bottom 2 bits are shown as 'zz'. These
  bottom 2 address bits are never available to the address decoders"
  (page 4). So the two low bits of an address are ignored, not rejected.
- **The CLIO has A15 through A2, and A15:A14 = 00 selects it** (page 20), so
  its window is sixteen kilobytes at `CLIO_ADDR`. The base address is the
  SDK's: `corpus/sdk/hardware_addrs.h` gives `CLIO_ADDR` as `0x03400000`, and
  a test in `clio.rs` checks the constant against that header.
- **"(R)" means a real reset**, one of the four the hardware has: "There are
  four kinds of reset, real reset (R), roll-over-doggie (ROD), Diag-restart
  (DA), and soft-reset (SR)" (page 5). An entry marked "(R)-> no change" is
  one a reset does not disturb.

The map covers every register section 2.4 names, in six groups:

| Group | Offsets | Page | What is there |
|---|---|---|---|
| Basic control words | x'0000'-x'003C' | 22-23 | `CLIOREV`, `CSYSBITS`, `Vint0`, `Vint1`, `AUDIN`, `AUDOUT`, `CSTATBITS`, `WDOG`, `HCNT`, `VCNT`, `SEED`, `RAND` |
| Interrupt words | x'0040'-x'006C' | 24 | the set and clear register for each interrupt word, the enable words, the mode word and the bad-bits word |
| Controller bus | x'0080'-x'0088' | 26 | `HDELAY`, `ADBIO`, `ADBCTL` |
| Timers | x'0100'-x'0220' | 27-28 | sixteen timer counters and their backup registers, the two timer control words, `Slack` |
| DMA and FIFOs | x'0300'-x'03CC' | 29 | `FIFOINIT`, `DMAREQEN`, `DMAREQDIS` and the twenty FIFO status words |
| Expansion bus | x'0400'-x'0414' | 30-31 | `SetExpCtl`, `ClrExpCtl`, the type registers, `XFRCNT`, `DIPIR` and, on GREEN hardware, `DIPIR2` |

and the DSPP's own registers, which the CLIO decodes in its window at
x'17D0'-x'17FC' (page 32): the semaphore, the DMA address, the noise value,
the program counter and the general purpose write register.

A few of the document's details are load-bearing:

- The interrupt registers are **set and clear pairs over one word**. A write
  to `SetInt0Bits` sets bits, a write to `ClrInt0Bits` clears them, and a
  read of either returns the word (page 24). The same is true of the enable
  words, the mode word, the timer control words and the expansion bus
  control word.
- `BadBits` is **read and cleared**: "Read the BadBits, clear" (page 24).
  The hardware raises the bad bits -- a FIFO underflow or overflow -- and
  the bus only reads and clears them, so `clio.rs` has a `set_bad_bits` seam
  for the DMA engine to write through.
- The timer registers are **sixteen bits wide**: "Only the lower 16 bits are
  functional. The upper 16 bits of the timer registers must be zero on write
  and will be zero on read" (page 27).
- The document marks some registers `W` or `R` alone, which means they have
  no defined read or write value. A read of one returns the default and a
  write to one is dropped.

**The default.** An offset with no documented register reads as zero. The
document does not say what an unmapped read gives, so this is a choice, made
to agree with the document's own conventions: it requires the undefined bits
of the data bus to be driven ("Whenever the data bus data source is not
defined for the full 32 bits, the undefined bits MUST BE DRIVEN TOO", page
4), and every register whose value it does give starts at zero. A hardware
trace has to confirm it.

## The reset

`Clio::reset` is the document's real reset, and it follows the document
register by register:

- The interrupt words, the enable words, the mode bits and the bad bits are
  cleared, and so are the timer control bits (pages 24 and 27).
- `AUDIN` goes to zero and `AUDOUT` is set to zero and stops counting
  (page 22).
- Both `SEED` and `RAND` survive reset (page 23).
- Timer counts and backups survive reset (page 27), as does the ten-bit
  `Slack` register (page 28). Only the timer control bits clear.
- The document marks `CSYSBITS`, `Vint0`, `Vint1`, `HCNT`, `VCNT`, `SEED`
  and `HDELAY` "(R)-> no change", and those are left alone.

The stored enable words clear. RED's enable-word-zero bit 31 nevertheless
reads one (page 24), so the complemented mask reads `0x7FFFFFFF` on RED
and all ones on BLUE. These rules correct the earlier reset-to-seed,
timer-clearing and universally-all-ones-mask assumptions. Unspecified
reset latches retain the existing zero choice; externally driven interrupt
levels remain asserted across reset.

The CLIO revision an FZ-1 carries and the document's per-controller power-on
values ("Init Philips to: 0,
Init Brooktree to: x'102' for PAL, x'C6' for NTSC, Init Plessey to: ??",
page 25), which the document does not attach to a named register, are the
things a hardware trace must settle.

## Random source — `clio.noise`

Authority: *Opera Hardware Addresses*, section 2.4, page 23. `SEED` at
x'0038' stores all 32 written bits; `RAND` at x'003C' is read-only. Both
are explicitly unchanged by real reset. CLIO's generator owns separate
state from DSPP noise; neither calls or advances the other.

The corpus supplies no sequence, sampling clock, seed-load edge or initial
seed. Project choices: start both registers at zero; a `SEED` write loads
the running state immediately; a `RAND` read returns the current number
then updates it with a wrapping 32-bit linear congruential generator:

```text
next = current * 0x00100005 + 0x1B873593  (modulo 2^32)
```

The chosen multiplier is 1 modulo 4 and the increment is odd, giving a
full-period sequence that includes zero. Reading `SEED` leaves the sequence
alone. `random()` inspects the state without sampling. Hardware traces of
seed writes, idle intervals and repeated reads, or CLIO design documents,
would settle the generator and sampling policy. The test checks register
roles, reset preservation, read-only RAND and the separate-state policy;
it does not claim a measured hardware sequence.

## Interrupt controller — `clio.interrupts`

Authority: *Opera Hardware Addresses*, section 2.4, pages 22 and 24-25;
WO 94/10641, page 32 and figure 6, identifies interrupt controller 610.
Pending and enable words retain the map's set/clear pairs. Masking preserves
pending flags; acknowledge clears the written flags. `interrupt_requested()`
reports the enabled interrupt path, without choosing a CPU IRQ/FIQ pin.
`raise_interrupt()` supplies a peripheral edge; `set_interrupt_level()`
drives EXINT or SlowBus. An asserted level remains pending after acknowledge.

Enabled word-one sources feed word-zero bit 31. BLUE holds that summary
until software acknowledges it after word one; RED derives it without
holding. RED's enable bit 31 reads one; treating it as internally enabled
and extending RED semantics to Wirewrap/GREEN/PREEN are project choices.
Revision-specific schematics or traces would settle those details and the
summary's enabled-source gating.

BadBits drives the documented word-one bad/underflow/overflow levels.
RED acknowledge of bit 8 clears only BadBits fields 20..27; GREEN writes
to x'0058' clear those same fields. FIFO error fields remain until their
own clear operation; a BadBits read clears the word as page 24 states.
FIFO initialization itself belongs to the peripheral implementation.

`VINT0` and `VINT1` select eleven-bit scan lines and set word-zero bits 0
and 1. The supplied corpus gives no fixed vertical-blank interrupt count
or comparator phase. Choice: compare on line entry, ignore F0, and fire
once at each matching line per field. Acknowledge during that line does
not retrigger it. Register writes do not compare immediately; initial
line produces no synthetic event, while subsequent field wraps do.
The brief's “once per frame” is interpreted as this refresh-field interval;
two-field gating needs hardware evidence. DMA mode bits remain latches:
end-of-length/consumed producers and CPU pin routing require integration
with the relevant peripherals and hardware timing evidence.

## Timers — `clio.timers`

Authority: *Opera Hardware Addresses*, section 2.4, pages 24 and 27-28.
Sixteen sixteen-bit timer/backup pairs use four control bits each:
decrement, reload, cascade and Flablode. Timers 0..7 use control word zero;
8..15 use word one. Odd timer expiries latch interrupt bits 10..3 in order
from timer 1 to timer 15. Slack stores only its ten low bits.

`tick_timers()` accepts one explicit source pulse. At board scope, when no
test-supplied period overrides it, the specification's 25 MHz M25M tick and
12.5 MHz CPU rate advance this source by two ticks per CPU cycle; one timer
pulse occurs after `64 + Slack` ticks. Chosen counter sequencing:
an enabled timer decrements once; reaching zero expires and immediately
reloads if enabled. Otherwise it holds zero without repeated interrupts.
An initially zero timer without reload stays idle; zero with reload expires
on every incoming pulse. Cascade uses the preceding timer's expiry in the
same pulse; cascaded timer zero has no input. These are policy choices,
tested separately from the documented widths, controls and reset behavior.

Flablode remains unmodeled. This map retains its existing Slack latch on all
revisions, although page 28 labels it RED. Timer phase at reset, zero/underflow
and cascade timing, Flablode behavior, and revision-specific Slack handling
need traces or controller documents.

## Expansion bus and DMA — `clio.xbus`

Authority: *Opera Hardware Addresses*, section 2.4, pages 24 and 29-32;
*Opera Hardware Specification*, sections 2.2, 3.12 and 3.22.3-3.22.5,
pages 15, 72 and 105-107; *Panasonic FZ-1 Technical Guide*, sections 4-2
and 4-3.

`clio::xbus` bridges `SetExpCtl`/`ClrExpCtl`, `XFRCNT`, `SEL`, `POLL`,
`CMDSTAT`, and `DATA` to the on-board device-0 `xbus::cd_rom::CdRom`.
`Machine::drive()` exposes this same drive for host mounting and explicit
read ranges. An asserted `EXPRST` resets its interface; `DMARST` pulses
and clears DMA enable. A completed `WRSEL` stores its low byte and exposes
`ARMCTL`. The guide fixes the internal drive at zero; downstream assignment
and OSA arbitration are not simulated. Reads of `SEL` issue no bus cycle.
Device 15 retains a zero response without overflow or hot-plug state.

Device 0 uses the patent II.F poll byte: bit 2 media access, bit 4 empty
status, bit 5 insufficient data, and bit 1 interrupt enable (II.I).
Status or a complete host-sized data chunk drives word-zero `EXINT` bit 2
when enabled, even while another device is selected. This differs from
§3.22.4's descriptive D0–D7 layout, which expressly defers real bit definitions.
See [xbus.cd_rom](xbus.md#the-cd-rom-drive-on-the-bus-xbuscd_rom) for the
choice, identification-framing conflict and unresolved latch timing.
Every reply payload and Status Byte must come from the host; the old generic
zero identification reply is removed. Undefined FIFO reads and unsupported
commands are explicit machine stops.

With `DMAON`, `DMAREQEN` bit 20 and expansion-to-RAM direction selected,
the board moves available selected-device bytes into an entirely validated
fitted DRAM/VRAM span, advances EXP0 current address/remaining length and
`XFRCNT`, clears `DMAON`, and latches word-zero bit 25 when `XFRCNT` reaches
zero. The documents do not settle device-to-expansion packing, arbitration,
per-byte timing, partial-transfer faults or the exact completion source;
those paths are not invented.

## Beam counters — `clio.video_counters`

Authority: *Opera Hardware Specification*, 18 August 1993, section 2.5,
printed pages 28–29, and sections 3.2.3–3.2.4, pages 35–36
(`corpus/hardware/opera_specification_1993-08-18.pdf`). The numeric rules
are on page 29; page 28 begins the section. *Opera Hardware Addresses*,
section 2.4, page 23, supplies the writable register masks and reset rules.

CLIO's H counter runs from 0 through 1800. An AMY H sync is accepted only
from 1400 through 1800 and restarts H at 0. Its V counter runs from 4
through 2047, accepts AMY V sync only from 260 through 2047, and restarts
at 4. Missing sync cannot leave either counter running beyond its maximum:
each self-restarts. V counts 0, 1, 2 and 3 do not occur in the running
sequence. Every V restart changes the field flag, including self-restarts.
VCNT bit 11 is F0: zero means even field / left eye. Section 3.2.3 names
the four fields 1, 2, 3, 0, with 0 referring to NTSC field 4; VCNT exposes
only their parity. Real reset preserves HCNT and VCNT.

`advance_video(counts)` supplies explicit H counter clocks without sync.
`sync_video(horizontal, vertical)` supplies AMY events at the current
counts. Chosen edge rules: windows include both endpoints, maxima remain
observable until the next count restarts them, and an H restart advances
V once. Rejected sync events are discarded. A simultaneous accepted V
restart overrides that line increment, so V becomes 4 once; V-only sync
does not change H. Each resulting line entry uses the existing VINT
comparison. Call order specifies the ordering of clocks and sync events.

Power-on phase is unspecified: CLIO starts at H=0, V=4, even. Register
writes retain the address map's eleven H bits / twelve VCNT bits, with no
comparison event. Diagnostic writes can temporarily load H above 1800 or
V below 4; the next nonzero advance normalizes V to at least 4, retaining
F0, and restarts an excessive H on its next clock. Zero steps do nothing.
These software-write and edge rules are choices pending counter traces.

`MadamHCounter` models MADAM's separate eleven-bit H counter. `pcsc()`
loads 1 whenever a PCSC signal arrives from CLIO, without CLIO's restart
window. `advance(counts)` supplies MADAM clocks independently; overflow
restarts the counter. Initial zero and overflow to zero are deliberate
choices: section 2.5 specifies only PCSC's reload value. CLIO reset has
no modeled connection to this separate counter.

The specification leaves current clock conversion, propagation delays and
exact sync/terminal-edge ordering unresolved. Section 3.2.4 labels its boxed
1591/1592 and half-line timing as old references and warns that silicon
decodes may differ. This routine generates no AMY or PCSC signals and
hard-codes no NTSC/PAL sync periods. Schematics or synchronized power-on,
terminal-count, window-endpoint, simultaneous-sync, register-write and
PCSC traces would settle these gaps. Passage tests assert the documented
windows, maxima, reloads, field changes and MADAM behavior; separate tests
label the chosen sequencing rules.

## How a pen becomes a colour — `clio.clut`

Authority: *Opera Hardware Specification*, 18 August 1993, sections
3.15.1–3.15.2, printed pages 78–79; 3.15.5, pages 81–83; 3.15.9, page 89;
and 3.5, page 40 (`corpus/hardware/opera_specification_1993-08-18.pdf`).
The PDF's physical CLUT diagram and word formats are authoritative.

The frame buffer stores PEN numbers. Red bits 14..10, green bits 9..5 and
blue bits 4..0 address three separate tables, each returning eight bits.
`BlueLsb` supplies the resolved blue LSB source: zero, frame-buffer bit 5
(green LSB), or frame-buffer bit 0. Display-control source code `11`
retains the previous setting; the caller resolves that and the normal/window
selection before calling. Bit 15 is outside the colour address.

Each table has seven logical address inputs: five PEN bits, current/previous
bank select and background select. `clut_address` maps those inputs to the
physical diagram: previous pens occupy 0..31, current pens 32..63, previous
background 64 and current background 65. Thus background selection moves
the bank distinction to physical bit 0 and ignores all five PEN bits.
The implementation stores exactly these 66 bytes per channel. It exposes
logical inputs rather than inventing a packed software register address or
behavior for unused physical addresses. `clut_colour` inspects palette
contents within the core; it creates no CPU read register.

`load_clut_word` accepts a word delivered by the palette load path. With
bit 31 clear, bits 28..24 select a pen and bits 23..16, 15..8 and 7..0
supply red, green and blue. Bits 30..29 select all channels (`00`), blue
(`01`), green (`10`) or red (`11`). A background word has high byte `E0`
and writes all three background components. Writes affect current only.
`finish_clut_line` copies all 33 current entries in each channel to previous
at the end of a scan line; the banks never swap. NULLCLUT does nothing,
following the specification's real-silicon rule rather than its prototype
caveat. Other control words remain for their consumers.

Power-on contents and reset effects are unspecified. Chosen behavior:
start all entries at zero and preserve them on real reset. Malformed
background words with reserved bits 28..25 set are ignored. Hardware
power-on/reset and malformed-write traces would settle these policies.
The caller supplies delivered words, colors-only filtering, display-control
latches, DMA scheduling and line-end events; no clock conversion or delay
is invented. Palette-load and line-end signal traces would settle exact
sequencing. `clut_pen` returns the stored RGB bytes unchanged. Gamma belongs
to AMY; bypass, dithering, interpolation and encoder output are outside
these routines. Neither tables nor translation depend on machine profile;
`enhance.rs` remains the separate presentation layer.

## Background and transparency — `clio.transparency`

Authority: the same specification, sections 3.15.2 and 3.15.4, page 79;
3.15.5, page 83; and 3.15.9, page 88.

`translate_pen` tests the original frame-buffer PEN. With bit 0 used by
the CLUT it watches all 15 colour bits (`0x7FFF`); with zero or green as
the blue LSB source it watches 14 (`0x7FFE`). Bit 15 never participates.
All watched bits zero means background, forcing every channel to its
bank's background entry even when transparency is disabled.

`TransparencyControl::from_display_control` extracts force-transparent
bit 23 and background-to-transparent enable bit 22 from an already
classified display-control word. The result is
`transparent = force || (enable && background)`. Forcing transparency
does not force the background colour. Each call returns `PenColour` with
RGB, background and transparent values for its selected input bank.
Calling separately for current and previous preserves their independent
transparent bits; either can be transparent while the other is opaque.

The result represents the input's documented 320-pixel interval. Exact
latch edges, control-update ordering and propagation delays are unspecified;
the caller supplies timing and retains each result for downstream
overlay/AMYCTL. Synchronized input/control/output traces or design documents
would settle those edges. SlipStream/CVBS substitution, interpolation,
AMY key switching and host compositing are outside this implementation.
Page 80's differing interpolation prose/result therefore requires no chosen
interpretation here. Tests instantiate CLIO alone, exercise each watched
bit, both banks and every force/enable combination, and verify background
addressing separately from transparency.

## Picture fetch and field order — `clio.scanout`

Authority: *Opera Hardware Specification*, 18 August 1993, sections
3.2–3.2.4 (pages 34–36), 3.5–3.5.4 (39–42), 3.15.5–3.15.6 (81–84),
3.15.9 (89), 3.18.1 (93), and 4.0 (107–108). Section 2.3.4 (24–25)
supplies the 512-word SPORT page size and physical VRAM boundary restriction.
The PDF's page 40 diagram fixes the halfword order; page 82 fixes the
control fields. No other emulator implementation was consulted.

`clio::scanout::Scanout` accepts explicit field, DMA control and current/
previous pointers. `vertical_interval()` advances fields 1, 2, 3, 0 at
the start of the vertical interval. `horizontal_sync(line)` records the
line on the tick starting H sync; it rejects nonexistent lines 0–3.
These events remain separate because the field edge need not coincide
with vertical reload. The caller supplies AMY timing and full-line events;
no data is synthesized for the odd/even fields' blank half-lines.

`fetch_line()` consumes one pending line event and fills a caller-owned
slice with current/previous sixteen-bit source pixels, left to right.
It reports visible NTSC lines 22–261; every other line has no visible
output row. Woven row metadata is `2 * (line - 22)` for fields 1/3 and
one row below for fields 2/0. This represents the stated vertical order,
without choosing a host frame capture or deinterlacing policy. The active
range is this specification's provisional NTSC choice, not a PAL decode.

Source lines and output fields are independent. For each x, bits 31–16
of a frame-buffer word hold the even source line, bits 15–0 the following
odd source line. Current pointer bit 1 selects the starting half; bit 0
must be zero. One horizontal step advances one 32-bit word, never to the
other halfword. With 240-mode sequential storage, consecutive fetches
alternate halves and advance by DISPMOD words after the odd source line.
480 mode adds that modulo every fetch, retaining the half and skipping
one source line. DMA bit 17 chooses independent previous-pointer advance;
with it clear, previous becomes the last current pointer.

All sixteen bits reach the output. Normally bit 15 supplies vertical
subposition and bit 0 horizontal subposition; later display control can
swap or override them. Scanout does not strip either bit, assign alpha,
or confuse subposition with the source-line selector. `framebuffer_word`
bridges MADAM's logical row-major `Picture` into these physical word pairs,
packing `picture[y,x] << 16 | picture[y+1,x]`. It introduces no VRAM aliases
or address mapping. An absent pair member, including an odd final host
line, returns `None` rather than an invented fill pixel.

DMA bit 21 gates the entire fetch and pointer progression. Vertical
blanking only marks visibility: enabled DMA still fetches VIRS/CC or
external-video clocking lines during blanking, as page 89 requires.
`load_control` accepts the first three already delivered palette control
words. Bits 16 and 15 independently authorize current/previous address
replacement. DISPMOD supplies row pitches of 320, 384, 512, 640 or 1024
words. Normal NTSC scanout reads 320 columns, and only those fetched words
can cause a mid-line transfer or bank-boundary refusal. A software scroll
changes the source pointer within the wider allocation. A two-field VDL
regression reloads both pointers when it changes pitch from 320 to 384 and
checks pixels on each side of the change. Opera §§3.5.2 and 3.15.9 describe
the distinction. Double-SC remains unmodelled.

The `oma::request::Memory` port supplies aligned raw words. `Transfer`
notifications use the existing OMA `Video` requester at line start and
`MidLine` on crossing either input's 512-word SPORT page. They describe
serial-port loading; the per-pixel reads are functional inspection, not
one OMA bus burst per pixel. No standard-channel length/loop rule is
applied to these nonstandard requesters. CLUT-control, CLUT-video and
CLUT-mid-line transfers, palette linking/countdowns, and AMY/display-word
dispatch remain with the palette controller. `forced_clut_line()` exposes
its documented raw top-of-field load line: 5 in fields 1/3, 4 in fields
2/0; relevant even-field effects are delayed one line by that controller.

The specification omits complete PFL selection/recurrence and latch
timing. Deliberate choices: previous pointer bit 1 is ignored, as page 82
says; initialization or either address load selects the half opposite
current for previous. Subsequent pointer updates follow the sequential
240/480 layout above. Control delivery takes effect immediately after
the caller resolves PFL delays. A 480 fetch retains each pointer's half;
bit-17-clear previous still copies old current. PFL schematics or traces
of odd/even starts, pointer loads, both bit-17 modes and 480 transitions
would settle these choices. No reset values are inferred: construction
supplies prior state and requires an H-sync event before fetching. Each
successful fetch consumes that event, errors preserve it, and a later
H-sync replaces an unconsumed event. Caller sequencing determines which
events execute; no hidden scheduler runs skipped work.

`provisional_line_ticks(index, first_long)` exposes the boxed old
1592/1593 alternation with caller-selected initial phase. It does not
clock the existing CLIO counters. Section 3.2.4 expressly retains these
decodes pending the production encoder; 3.2.1 leaves pipeline delays
TODO. Production encoder documentation and synchronized AMY/CLIO traces
are needed for a clock-driven implementation, half-tick pin delays and
CPU conversion. Line 22 is also explicitly subject to change in 3.2.3.

Host refusals cover reserved control/mode codes, nonzero pointer bit 0,
incorrect output width, arithmetic overflow and a fetched line crossing a
physical 1 MiB VRAM boundary. Errors occur before memory/output effects;
this is host validation, not a hardware fault model. Pointer advance is
also checked before fetching, so even an unused overflowing next pointer
is refused. Infallible memory/transfer ports and current-before-previous
reads, with one read when both addresses coincide, are functional choices;
memory ABORT/partial-transfer behavior and exact independent-bank SPORT
sequencing require controller documentation or bus traces.

Double-SC/S640 returns an explicit unsupported-mode error. Its normal
320-to-640 intent is documented, but combined DISPMOD, modulo and S640
rules need a complete controller definition before extending this path.
CLUT colour translation and line-end copying remain the existing CLIO
seams. Downstream overlay, subposition-control processing, dithering and
final 640-by-480 pixette interpolation are outside this fetch routine;
3.15.8 refers the exact interpolation formula to silicon descriptions
rather than supplying it in that section. The outputs retain both inputs for those consumers. There
is no machine scheduler, RGB frame assembler or presentation change;
`enhance.rs` remains untouched.

The ledger test checks field and line numbering, visible-line boundaries,
field ordering, provisional periods, vertical word packing, both source
parities in every field, sequential fetch order, preserved positional
bits, and the MADAM picture bridge. Separate focused tests cover control
validity, disabled/blanking DMA, 480 stepping, chosen PFL behavior,
start/mid-line notifications and host refusals. All use synthetic memory
and the existing frame producer; no assembled core, ROM or display is needed.

## Positional colour interpolation, CLUT bypass and CVBS transparency — `clio.interpolator`

Authority: *Opera Hardware Specification* (1993-08-18), §§3.2.9 (p.38),
3.5.3–3.5.4 (pp.41–42), 3.15.2–3.15.5 (pp.79–83), 3.15.8 (pp.85–86),
3.15.9 (p.88); *US 5,502,462*, cols. 11–16 & Table 6; *WO 94/10641*,
pp.18–19; *WO 94/10643*, pp.16–18; *3DO SDK* `corpus/sdk/hardware.h`.

`clio::interpolator::interpolate_line` transforms one scan line of
`scanout::Pixels` (`previous` and `current` 16-bit PENs) into 24-bit RGB
output under a VDL display-control word. Window mode activates per pixel
when `VDL_CLUTBYPASSEN` (bit 25) is set and the sampled PEN's bit 15 is 1,
selecting the `WIN*` control fields and bypassing RAM CLUT lookup with
linear RGB555 expansion (zero-extended or MSB-replicated via `VDL_WINREPEN`)
while retaining `clio.translate_pen(...)` background/transparency detection.
`VDL_SWAPHV` / `VDL_WINSWAPHV` swap PEN bits 15 and 0 before `VSUB`/`HSUB`
selection, `VDL_ONEVINTDIS` disables vertical interpolation for the current
line, and horizontal interpolation is turned off on the first (`x == 0`) and
last (`x == len - 1`) pixels of the line (§3.15.8).

Under CVBS overlay (`SrcSel == 0`), pairing a transparent sample with a
non-transparent neighbour copies the non-transparent RGB colour toward the
transparent pixel; when both samples are transparent, their CLUT/bypass
colour values are retained. Under SlipStream (`SrcSel == 1`), any sampled
transparent pixel returns `Err(Error::UnsupportedDisplay)`. `PAL` (bit 27),
`S640` (bit 26), and active window `RANDOMEN` (bit 12) also return
`Err(Error::UnsupportedDisplay)`; length mismatches return
`Err(Error::LengthMismatch)` without mutating `output`.

Because co-pending `PCT/US92/09342` (referenced by §3.15.8 and *WO 94/10643*
p.17 for the exact distance-weighted formula) and the 3-bit PRNG polynomial
(§3.15.3) are absent from the corpus, `interpolate_line` implements an
explicit deterministic `(3, 1)` integer blend `(3 * primary + neighbour + 2) / 4`
(vertical step then horizontal step), emits one `[u8; 3]` per input column
rather than 640-wide pixette doubling, and falls back to `0` (`false` /
`BlueLsb::Zero`) for unresolved `11` ("retain prior setting") codes.

## Where the work stands

All eleven routines are implemented at `unit`. Tests use isolated CLIO state
or synthetic scanout memory; no assembled machine is needed. Timing and
revision choices above remain unmeasured, and the ledger rows record what evidence would settle
them. No other emulator implementation was consulted.

Routines: [clio.reset](../ledger/clio.md), [clio.register_map](../ledger/clio.md),
[clio.noise](../ledger/clio.md), [clio.interrupts](../ledger/clio.md),
[clio.timers](../ledger/clio.md), [clio.video_counters](../ledger/clio.md),
[clio.clut](../ledger/clio.md), [clio.transparency](../ledger/clio.md),
[clio.scanout](../ledger/clio.md), [clio.interpolator](../ledger/clio.md),
[clio.xbus](../ledger/clio.md).
