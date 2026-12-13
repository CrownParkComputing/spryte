<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# MADAM

MADAM is the coprocessor that does the graphics work: it decodes cel control
blocks, walks the display list, converts cels to pixels and drives the
sprite engine.

## Player bus control port

`crates/core/src/madam/player_bus.rs` owns
[`madam.player_bus`](../ledger/madam.md#madam.player_bus). It belongs beside
the cel modules because MADAM owns both devices; the control port has its
own shifter, stack words and transfer state.

Authority: **Opera Hardware Addresses**, §2.1, pp.8–10,17; §2.4, p.25;
§4.0, p.37; **Opera Hardware Specification**, §§3.18.1–3.19.2, pp.93–98;
**WO 94/10636**, Detailed Description, pp.15–18,21–24; **FZ-1 Technical
Guide**, §§3-1-6,3-2,4-4. PDFs in `corpus/hardware/` and `corpus/patents/`.

MADAM offsets `0x570`, `0x574`, `0x578` select **to RAM**, **length** and
**from RAM**. All expose the stack's 22 stored bits on data bits 23–2,
ignoring other written bits and reading them as zero. Length counts word
pairs minus one: sixty pairs require `(60 - 1) << 2`, or `236`. A literal
CPU value `60` requests sixteen pairs. XBUS POLL/CMDSTAT/DATA/XFRCNT belong
to the expansion bus; they do not select controller data or its length.
The player-data shifter itself is DMA-only, without a CPU data address.

A length write arms one stream. PLAYXEN gates it: MSYSBITS bit 8 on BROWN,
MSYSBITS bit 15 on BLUE, MCTL bit 15 on RED/GREEN. Each exchange uses
existing OMA one-word requests to write the previous input shifter into RAM
and then read the next output word from RAM. Both pointers advance four
bytes; the shared count decrements once. The first input word is garbage
(initially host-zero), followed by complete incoming words. The final
shifted input is not written. Completion disarms the stream, leaves negative
length readback `0x00fffffc`, and latches CLIO interrupt word 1 bit 0,
PLYINT. Existing CLIO masking and acknowledgement apply; PLAYXEN remains set.

The machine completes an enabled stream atomically after a MADAM write.
This deliberately collapses serial shifts and DMA requests without assigning
scan-line timing, arbitration or CPU stalls. Hardware EOL precedes the last
serial shift; this model exposes their combined result at the call boundary.
Both full memory spans must fit DRAM/VRAM before any RAM effects. Invalid
counts outside 2–60 pairs and unfitted spans stop as unsupported accesses;
hardware fault/recovery details remain unspecified. DMA bypasses CPU ROM
overlay and uses the machine's configured byte order.

The later Opera §3.19 specifies MSB-first transfer and different scan timing
from WO 94/10636's LSB-first, 448-bit field. The transfer uses Opera packing
while preserving unchanged `pbus::Chain` raw time order and capacity. A host
loads synthetic reports explicitly; an empty chain is the default. After
448 bits Chain supplies zeros. Output words are fetched, but input-only Chain
cannot consume device commands. No production pad or analog audio is added.
Opera §3.19.6 does specify a baseline 16-bit pad stream; that does not turn
the existing eight-input patent pad into a verified FZ-1 codec.

Refresh `0x57c` stores a masked R/W word for its separate requester; no
refresh effects or player arming are inferred. Unknown stack/shifter reset
contents use zero, unarmed state and an empty chain on full R/ROD; DR/SR/DIP
retain control-port state. Revision-specific controller/reset documentation,
production pad reports, and synchronized wire/DMA captures would settle
timing, formats, refresh behavior and fault recovery. Ledger notes detail
these choices and corpus conflicts.

`transfer::control_port_stack_transfers_word_pairs_and_interrupts_at_end`
checks register mapping/masks, enables, sixty paired transfers, source reads,
MSB packing, garbage/final-word boundaries, count/pointer updates, rearming
and refusals. It needs only this module, `pbus.rs` and `oma.rs`. Machine tests
demonstrate actual RAM writes and PLYINT with synthetic reports in both byte
orders and RAM directions, plus prevalidation of unfitted spans.

The historical player-bus implementation run did **not** reach this transfer
in the default selftest. Its exact result was
`Stopped(UnsupportedAccess { device: Madam, offset: 1444 })` (`0x5a4`, CEL
first-CCoB stack word), phase `3`, word `00000000`, probe `524f4d21`,
failures `00`, passed `00`, **2,248,213 instructions, 4,493,942 cycles**.
The captured P6 PPM is **320×240**, maxval 255, 230,400 RGB bytes,
**one distinct RGB value**. The command and clone-local capture paths are
recorded in the ledger. Synthetic RAM-transfer evidence does not establish
ROM controller success.

Brief 053 supersedes that stop report for the current tree. The actual ROM
now reaches `Board::service_player_bus` → `PlayerBus::transfer`: one stream
of 60 pairs, pointers `00002000` → `000020f0` and `00002100` → `000021f0`,
length `00fffffc`, PLYINT pending 1. `madam.player_bus` is `integrated`.
The chain is still empty; no production pad data or hardware timing is
established. [Exact commands, logs and caller paths](../brief-053.md).

## CCB decoding

`crates/core/src/madam/ccb.rs` decodes the patents' SCoB, called a CCB in
the SDK. Authority: WO 94/10644, Tables 1.0–1.1 and Table 1.4 notes,
printed pp.143–148; WO 94/10643, corresponding tables, pp.24–28.
The PDFs in `corpus/patents/` are authoritative; page numbers here are the
printed patent pages, two less than the PDF page numbers.

`Ccb::decode` takes thirteen already fetched words: FLAGS, NEXTPTR,
SOURCEPTR, PIPPTR, XPOS, YPOS, DX, DY, LINEDX, LINEDY, DDX, DDY and
PPMPC. Table 1.4 note 3 describes six mandatory words and a seven-word
burst containing optional register groups. LDSIZE selects the four size/slope
words, LDPRS the two perspective words, and LDPPMP the pixel control word.
An unselected group is `None`, meaning retain the previous register value.
Position is selected only with YOXY set and SKIP clear. Other groups report
their load-bit requests; this decoder does not execute requests for skipped cels.
PRE0 and optional PRE1 are supplied separately to `Preamble::decode` because
CCBPRE locates them either after the CCB or at the source start.

Position and row steps retain signed 16.16 values; pixel steps and their
per-row perspective increments retain signed 12.20 values. No fractional
bits are discarded. Three pointer fields retain their documented 24-bit
payload and absolute/relative selection. Address resolution is deferred:
Table 1.4 note 1 calls the displacement a word distance while also giving
`REL = Target - PC - 4`; units and sign extension need clarification before
implementing memory fetching.

FLAGS exposes SKIP/LAST, pointer modes, register/palette load requests,
preamble location, CW/CCW permissions, wrong-direction termination,
corner-engine controls, clipping, MARIA, XOR/AV controls, packed/literal
selection, D-mode override, palette subposition selection, background/no-black
types and palette address padding. DOVER `00` uses the pixel decoder's D-bit,
`10` selects CMUX input A, `11` input B; `01` remains explicitly reserved.
PPMPC is retained as a control word; pixel math is not implemented here.

Tables 1.5–1.6 decode BPP codes `1..6` to 1, 2, 4, 6, 8 and 16 bits.
LINEAR bypasses the palette only for 8/16 BPP; REP8 affects linear 8 BPP.
VCNT stores source lines minus one. Literal PRE1 selects row stride
(`WOFFSET + 2` words), NOSWAP, blue LSB source, left/right frame buffer
layout and horizontal pixel count. LRFORM also requires locked corner
engines when a future engine executes the descriptor.

## Packed width: deriving 2048

Authority: WO 94/10643, Table 1.6, pp.30–31, and Table 1.7, “Spryte
Packed Data Formats”, pp.31–32; WO 94/10644, second preamble and notes,
pp.81–82, “SPRYTE Packed Data Formats”, p.83, and Tables 1.6–1.7,
pp.150–152. The latter patent explicitly says the ten-bit word offset
“is equivalent to 2048 pixels at 16BPP”. The image-processing patent gives
the same equivalence in Table 1.7.

A memory word contains 32 bits. A ten-bit word span has `2^10 = 1024`
positions; each word holds `32 / 16 = 2` sixteen-bit pixels. Thus:

```text
2^10 words × 32 bits/word ÷ 16 bits/pixel = 2048 pixel positions
```

Independently, Table 1.6 assigns PRE1 bits B10:B0 to the eleven-bit TLHPCNT
field, storing horizontal pixel count **minus one**. Its largest count is:

```text
maximum encoded TLHPCNT = 2^11 − 1 = 2047
corresponding pixel count = 2047 + 1 = 2048
```

This count belongs to totally literal sources. The same passage says PRE1
is gated away for packed sources; packed cels have only one preamble word.
Their rows contain a DMA word offset followed by control/PIN data; the unpacker
discards the offset and encounters end-of-line codes in that data. Neither
TLHPCNT nor the word offset is a packed row's expanded pixel count.

The routine therefore returns the full **2048-position decoding span** for
packed sources, independent of absent or stale PRE1 and source BPP. Literal
sources return `(PRE1 & 0x7ff) + 1`, from 1 through 2048. The packed number
comes from the specification's arithmetic and its independent eleven-bit
count range, not another implementation.

The distinction matters: a ten-bit offset has 1024 encodings, but the
patents also encode actual word distance **minus two**. The largest encoded
offset plus two is `1023 + 2 = 1025` words; it is not valid to derive an
exact 2048-pixel maximum stride by silently dropping that bias. The quoted
2048 equivalence describes the bit span. Likewise, Table 1.7's eight-bit
equivalence at 6 BPP is `floor(2^8 × 32 / 6) = 1365` positions.
These capacity equivalences do not calculate packed payload size after
offset/control overhead, or limit how many pixels runs can expand into.

The patents do not explicitly prescribe a packed width-register preload
of 2047, a fixed 2048-pixel packed row, or a decompression cutoff. Returning
the full span is this routine's deliberate representation of unused literal
width, as requested by the brief. It must not be used to truncate packed
runs without further evidence. An explicit unpacker/counter specification
or a hardware trace with packed rows expanding beyond 2048 pixels would
settle that question. The earlier placeholder page's fixed-width-layout
claim has been removed because the cited packed format is variable length.

## Corpus gaps and scope

The SDK Graphics Programming Guide mentioned in the initial ledger is not
present in this corpus. `corpus/sdk/hardware.h` agrees with many field
positions but differs from the patents: FLAGS B20:B19 are named ACSC/ALSC
in the SDK and reserved in the patents; B13 is patent ASC and SDK reserved13.
SDK PRE0 names LITERAL/BGND/SKIPX where the patents reserve/preserve bits,
and reserves the patent's duplicate PACKED B20. This implementation follows
the patent tables, retains raw FLAGS, and assigns no meaning to patent
reserved bits. Revision-specific official documentation or hardware traces
would settle which layout applies to a retail chip.

If CCB PACKED and its patent PRE0 duplicate disagree, this API follows CCB
PACKED; the corpus does not specify the hardware outcome. Reserved BPP
codes, invalid LINEAR/BPP combinations and missing literal PRE1 produce
explicit API errors. Those refusals do not claim hardware trap behaviour.
Reserved DOVER is represented without selecting an input. Official definitions
or hardware traces would be needed to implement invalid encodings.

Tests are standalone decoder tests: `ccb_decode::decodes_documented_fields_and_flags`,
`ccb_decode::preambles_select_documented_source_formats`, and
`packed_cel_width::derives_full_span_and_ignores_literal_count`. The last
checks both derivations, every eleven-bit count, all valid packed BPP codes
and complete independence from PRE1. No other core component is required.
DMA, list traversal, stateful register loading, palette contents, packed-run
expansion, rasterization and pixel math remain outside the CCB decoder.

## Raster engine and source pixel decoder (brief 006)

`raster.rs` consumes the merged `Ccb` decoder and `pixel.rs` consumes its
`Preamble`; neither duplicates the descriptor format. These are functional
components with explicit input boundaries, not a connected DMA or display
controller. Fetch source words, call `pixel::unpack`, and supply the resulting
rows to `raster::walk`. Each emitted request carries its source sample, CCB
flags and inherited PPMPC for `pixel::decode` and subsequent PPMP processing.
Errors can follow earlier emitted requests; callers needing atomic output
must stage requests themselves.

### Raster authority and behaviour

Authority: WO 94/10644, §3, Fig.3A and Eqs.1–4, printed pp.47–51;
§5.2, Fig.5C, pp.74–77 and drawing sheet 8/25 (PDF page 171);
§6.2, pp.91–94; §6.4, Fig.8, pp.103–110; §6.6.2–6.6.2.1,
pp.137–142; Tables 1.0–1.1, 1.4 and 1.8, pp.143–147, 151–152.
The figure, truncated-corner explanation and boundary state tables were
checked against the PDFs, including printed pp.140–142 (PDF pp.142–144).

The brief's claim that MADAM walks a display list per display line does not
match this authority. CCBs form a cel list. Table 1.8 requires one cel to
complete, including trailing transparent positions and memory output, before
the next cel starts. This is separate from the display controller's VDL.
The existing raster ledger placeholder's display-list timing patent and
absent SDK guide references are replaced with the rendering patent.

`walk` fetches descriptors through a caller callback, follows decoded
NEXTPTR, honors SKIP and LAST independently, and preserves unselected
register groups. Registers start uninitialized; missing initial groups
produce an API error. Row initialization writes the next origin and slope
back to the represented SRI state, as Fig.8 steps 803/805 describe.
Circular lists are explicitly permitted by Table 1.0: a caller-supplied cel
budget returns `CelLimit`, rather than pretending a cycle is a hardware fault.
Pointer payloads and absolute/relative tags pass untouched to the fetcher;
brief 005's unresolved relative-address units remain outside this API.

Source rows and source pixels advance in order in the single-engine path.
Origins and row increments use 16.16; DX/DY and their per-row increments
use 12.20. Eq.2 explicitly discards the four low step bits on each addition
to a 16.16 coordinate. Each pixel's upper edge uses the current row slope;
its lower edge uses the next slope, including DDX/DDY. Transparent samples
advance the same geometry and issue no paint requests. Empty packed rows
still advance the row origin and slope.

The implementation selects the patent's **truncated-corners embodiment**:
round corners down to integer coordinates, walk opposed edges down together,
exclude the bottom boundary, and exclude each horizontal span's rightmost
point. Edge interpolation is the algebraic equivalent of S/R/E's
`FRAC=-DY`, adding `abs(DX)` per Y step and subtracting DY per X step.
W1/W2 select ACW when X1<X2 and ACCW when X1>X2; zero-width spans emit
nothing. Winding can change across an allowed bowtie. Sideways bowties and
non-descending ox-face chains are rejected without painting, following
§6.6.2's assumptions and §3's restriction for the later embodiment.
Simple clipping permits X/Y from zero through the inclusive clip maxima.
TWD follows the detailed state machine's **first source pixel** condition;
Table 1.1's shorter description omits that qualifier.

Pixel requests use increasing Y, then increasing X within each source
pixel. This deterministic functional order is not a claimed fixed bus
order: §6.2 expressly permits page-aware reordering, while §6.4 permits
independent row engines. The documented dual-engine ACE path and the MARIA
Munkee-only truth-table path are **not implemented** and return
`ParallelEngines` / `MunkeeOnly`. Those are scope limitations,
not gaps in the patent. Global ASCALL is held disabled, so ASC does not
activate super-clipping; LCE has no second engine to lock. Full PPMP,
framebuffer writes, DMA timing, interrupts and stop/pause machinery are outside
these routines.

The following raster choices need further official detail or hardware traces:
SKIP suppresses optional register loads as well as rendering (the cited
loading note explicitly gates only X/Y); transparent positions bypass winding
checks, including TWD; winding is checked before simple clipping. The top
detector's tie priority is not supplied, so equal-height starts use the first
corner and skip horizontal segments. The functional geometry retains host
integer coordinates instead of inventing narrowing/wrap rules for the
12-bit X/11-bit Y output buses. Arithmetic overflow returns a host error;
no unspecified hardware wrapping or saturation is assigned. Register-load,
top-detector and geometry traces at those boundaries would settle them.

`raster_order::truncated_edges_and_cel_sequence_follow_patent` reproduces
Fig.5C's P2-only result and p.77's fully collapsed empty result, then checks
signed edge stepping, boundary exclusion, clip equality, winding/TWD,
both bowtie orientations, negative fractional coordinates, complete-cel
ordering, SKIP/LAST, inherited SRI state, transparent geometry, perspective
and per-addition truncation. A second test checks explicit host refusals and
bounded circular-list traversal.

### Pixel authority and behaviour

Authority: WO 94/10643, Tables 1.1 and 1.6–1.7, printed pp.25–26,
29–32; variable PIN resolution and IPS/PIP description, pp.37–42, Fig.1A.
Table 1.6 and the packed control definitions were checked against PDF
pp.32–34; the PIP description against PDF pp.40–41.

`unpack` accepts hardware-order u32 words with preambles already removed.
It supports 1/2/4/6/8/16 BPP. Literal rows use TLHPCNT+1 and WOFFSET+2
words. Packed rows discard the offset header and interpret control `01` as
literal PINs, `10` as transparent positions with zero PIN, `11` as a repeated
PIN, and `00` as EOL. Runs expand to count+1; EOL requires only its two code
bits. Each next row begins at the encoded word offset plus two, independently
of where EOL was encountered. Packed output is not truncated to the CCB
decoder's 2048-position span: a fixture expands 33 runs into 2112 positions.
The caller supplies an allocation bound; exceeding it returns `PixelLimit`.
Short consumed data returns `TruncatedSource`. Unread final-row padding need
not exist in the host slice; this makes no claim about hardware DMA accesses.

LRFORM at 16 BPP splits each memory word into the vertically adjacent pair
the specification describes (Opera Hardware Specification, §3.7.11): the
left halfword becomes the even line's pixel and the right halfword the
vertically adjacent odd line's pixel, so one fetched source row yields two
consecutive display rows and the locked corner engines need no special
raster path — "without this mechanism, the CEL engine would have to fetch
the source data twice and alternately discard half of each word fetched".
VCNT counts fetched source rows (Opera Hardware Specification §3.6.3.1,
pp.48–49). Each LRFORM fetch supplies a vertically adjacent pair to the
two FIFOs, so decoded display height is twice VCNT+1. Brief 071 corrects
the former display-line interpretation, which fetched only half the source
and cropped the lower half. The expanded maximum is 2048 display rows
from the ten-bit source counter; non-LRFORM remains at most 1024.
LRFORM at other BPP sizes is refused because Table 1.6 only defines its
useful sixteen-bit interpretation.

`decode` uses the supplied 32-entry, sixteen-bit PIP. PINs narrower than
five bits contribute low palette-address bits; the caller supplies resolved
high padding bits. This avoids inventing individual PIPA-to-address wiring,
which the cited passages do not provide. Wider coded PINs select a PIP entry
with their low five bits. Table 1.6 supplies D from PIP[15] for 1/2/4/8 BPP,
PIN[5] for 6 BPP and PIN[15] for 16 BPP, and supplies the alternate RGB
multiplier fields. DOVER selects A/B explicitly or preserves the decoded D.
DOVER 01, which the documents leave unspecified, is read as no override
(ledger `madam.ccb`); Shock Wave uses it.

LINEAR16 bypasses the PIP and preserves the fifteen colour bits and D-bit.
LINEAR8 preserves its PIN and REP8 request in `Color::Linear8`: the patent
describes replication versus zero fill but does not assign individual PIN
bits to RGB output positions. Its unforced D is `None`: Table 1.6 names
PIP[15] for eight-bit data while LINEAR bypasses the PIP, leaving this case
unresolved. This representation deliberately avoids inventing a resolved
RGB555 value or D-bit. An IPS wiring diagram or LINEAR8 hardware vectors
for REP8=0/1 and DOVER=0 would settle both.

The serial bit convention is deliberately high-bit first and contiguous
across word boundaries. The offset paragraphs place headers first but do
not fully specify serial PIN wiring. For <=6 BPP the contradictory phrase
“1 byte (bits 31->16)” is interpreted as one high byte; for 8/16 BPP the
ten-bit offset occupies the low ten bits of the high halfword, matching
Table 1.6's literal offset field. Reserved header bits are ignored. Known
packed and six-bit literal source-data traces would settle ordering,
cross-word padding and offset wiring. These choices are distinct from the
documented control meanings and count arithmetic.

Opera Specification §§3.7.4–3.7.5 (pp.54–55) places the zero detector
after palette lookup or linear expansion. With BGND clear, a zero 15-bit
source colour preserves the destination. A nonzero palette index can
therefore be transparent, and index zero can draw a colour. Packed
transparent runs inhibit writes for either BGND setting.

`pixel_decode::formats_palettes_and_packed_controls_follow_tables` checks
all six source resolutions, cross-word six-bit PINs, all four packed
controls, count+1, EOL without count bits, row offsets, PIP addressing,
D-bit and multiplier extraction, LINEAR16 bypass, unresolved LINEAR8
requests, D overrides and LRFORM routing. The second test checks truncation,
allocation bounds, packed expansion beyond 2048 and invalid inputs. Both
routines' tests can run with only these modules and the merged CCB decoder;
no rest-of-core component is required.

## Framebuffer and native picture (brief 013)

`frame.rs` holds the raster engine's logical destination picture as sixteen-bit
literal output words. Authority: Opera Hardware Addresses, 1993-10-20,
section 2.1, pp.8–9,13; SDK `hardware.h`, VDL DMA control; WO 94/10643,
Tables 1.1, 1.6–1.7, pp.25–26,29–32, description pp.14–15,37–42,44–45,
Fig.1A. Opera p.13 and patent pp.30,42 were also inspected visually.

`Framebuffer::new` reuses `enhance::resolution::OutputMode::decode` for
horizontal size. BROWN MSYSBITS bits 6:5 select 320 or 384; BLUE bits 12:10
select 320, 384, 512 or 1024. VDL DMA bits 25:23 have their own SDK encoding:
320, 384, 512, 640 or 1024. Unused/reserved modes return an error. Both
MSYSBITS fields belong to MADAM, despite the brief's CLIO reference; no
revision is automatically selected.

Height is explicit. Opera's `00EF013F = 240V x 320H` is an example of
REGCTL1's last legal coordinates, `(319,239)`, rather than a rule fixing
every frame at 240 lines. The constructor preserves `VDL_480RES` and
`VDL_640SC` as metadata; their names alone do not establish active height,
interpolation, SP format or field assembly. Revision-specific display
documentation and mode/field captures would settle those relationships.

Pixel format is explicit too. Patent p.42 places vertical subposition at
bit 15, red at 14:10, green at 9:5, and either five blue bits at 4:0 or
four blue bits at 4:1 with horizontal subposition at bit 0. These are
`PixelFormat::Rgb555` and `Rgb554`. Both retain all sixteen bits in storage.
`channels` extracts native shading codes, leaving RGB554 blue at four bits;
it performs no display palette conversion or colour correction. Subposition
is not alpha. The patent's zero padding of four-bit blue describes a PPMP
input operation, not an assumed display conversion.

`line_mut(y)` lends exactly one destination row for resolved output writes.
`write(destination, word, transparent)` accepts `raster::Request::destination`
coordinates and a final oPEN word. Transparent writes leave the destination
unchanged, as p.39 specifies; opaque zero overwrites it. Later opaque writes
replace earlier words in caller order. Raster requests and `pixel::decode`
results precede PPMP: the caller must resolve arithmetic, blue-LSB/subposition
selection and transparency before writing. This frame does not silently use
a source PIN, palette word or D-bit as final output. Full PPMP processing and
the pixel decoder's existing unresolved IPS cases remain outside this routine.

`picture()` borrows the same pixels with their native dimensions, format and
mode flags. There is no scaling, filtering, RGB888 conversion or colour
correction, and reading the frame returns every bit as written. The display
CLUT, interpolation and field assembly are downstream video-controller work;
optional enhancements operate on a separate presentation copy.

Contiguous host rows are a deliberate logical representation, not a VRAM
addressing claim. Table 1.6's LRFORM physically pairs vertically adjacent
pixels in the two halfwords of one word. Packing those pairs, routing CPU
reads/writes, independent read/write bases, stride/modulo, DMA scheduling and
display-list selection require device integration. This module does not
implement those mechanisms or hardware write timing/concurrent access.

The corpus gives no framebuffer reset fill, so construction requires an
explicit initial word and never implies a reset clear. A reset trace would
settle initial contents. Zero height, reserved mode, size overflow, allocation
failure and invalid write coordinates return host errors without modification.
Even a transparent invalid coordinate is rejected; invalid lines return
`None`. These are API choices, not undocumented hardware exception or clipping
rules. Controller documentation and boundary/timing traces would be needed
to assign hardware recovery and write ordering.

`tests::documented_modes_and_literal_pixels_are_preserved` checks the cited
width tables, `(319,239)` boundary, transparency, channel fields and all
65536 possible stored words in both SP formats. A separate policy test checks
explicit height, independent VDL flags and host refusals. Neither requires
raster execution, memory, DMA or a machine instance; only the existing mode
decoder and its profile dependency are needed alongside the frame.

## The pixel processor (brief 039)

`crates/core/src/madam/ppmp.rs` turns one decoded source pixel into the word
the framebuffer receives. Authority: WO 94/10643, Table 1.2 (the PPMC data
structure and its two sixteen-bit control halves), printed p.26; Table 1.3
(the secondary AV bit functions), printed p.27; claim 23 (the
pixel-component processing unit), printed pp.83–84; the pixel-processor
description, printed pp.48–62; and Figs. 1B, 2A and 2B, drawing sheets 2/4,
3/4 and 4/4, PDF pp.92–94. Opera Hardware Addresses, 1993-10-20, section
2.1, p.12, places the PPMPC control-word register at x'0120'; pp.13–14 map
the PIP ports, and p.17 maps the CEL Control/Data DMA stack. The printed patent pages are two less than
the PDF pages.

### What the routine does

`process(pixel, flags, control)` runs the three colour pipes of one pixel
and joins their outputs into the oPEN colour field, red in bits 14:10, green
in 9:5 and blue in 4:0. Bit 15 is the vertical subposition and is chosen by
the engine control word, not by the PPMP, so it is left clear.

`Half::decode` splits one sixteen-bit control half into the fields Table 1.2
names: S1 (B31), MS (B30:B29), MxF (B28:B26), Dv1 (B25:B24), S2 (B23:B22),
AV (B21:B17) and Dv2 (B16). Table 1.2 numbers the upper half's fields
B31:B16 and says the lower half "has identical structure", so the same
positions apply inside each half.

Opera Hardware Specification §3.6.2 (pp.45–46) defines the two PIXC modes.
Mode 0 uses bits 15–0. Mode 1 uses bits 31–16. DOVER `00` uses the
pixel's mode, `10` forces mode 0, and `11` forces mode 1. The explicit
word layout corrects the earlier inference from the patent register numbering.
[3DO Graphics Programmer’s Guide, Working With a CCB](https://ext.3dodev.com/3DO/Portfolio_2.5/OnLineDoc/DevDocs/ppgfldr/ggsfldr/gpgfldr/5gpgc.html)

Each pipe then follows claim 23's structure, one stage per figure element:

- **Primary input** (first input selector 211): S1 selects the IPN (Source
  A) or the cFB data (Source B).
- **Multiply factor** (multiply-factor selector 222): MS selects MxF from
  the control word, MUL from the IPN code signal's MUL_R field, IPNM from
  the three most-significant bits of the component, or the reserved `xx`
  default.
- **Multiply** (multiplier 225): the product of the component and the
  factor.
- **First divide** (left-side divider 231): a right shift by one to four
  positions. Dv1 selects the shift, except that its zero selects sixteen.
- **Secondary select and second divide** (second input selector 212 and
  right-side divider 233): S2 selects zero, the AV word, the cFB data or the
  IPS output, and the right-side divider divides by one, two or four.
- **Combine** (the OR gates 243, the XOR gates 240 and the adder 260): PXOR
  zeroes the adder's A port and passes the five least-significant bits of
  the left side to the exclusive OR instead of adding; otherwise the two
  sides are summed, with the carry-in, the sign bit and the negation the
  UV0:UV1 control signals describe.
- **Third divide** (third divider 270): a right shift by one position, or
  none.
- **Wrap limit** (wrap limiter 280 and clip-logic unit 285): a sum that
  overflowed the seven-bit boundary with a zero sign bit is limited to 31,
  a sum that went below zero is limited to 0, and the wrap limiter can be
  switched off, in which case only the five least-significant bits survive.
- **Black conversion** (black converter 295): an all-zero colour becomes
  red of one, because "the human eye perceives this modified value as being
  closest to true black".

The UV0:4 control signal comes from the AV word only when USEAV is set.
With USEAV clear, selector 213 "uses a set of fixed default values (e.g.,
all zeroes)", so the negation, the sign extension, the clip disable and the
right-side divider select are all inactive.

### What the routine does not do

It does not fetch memory, load the palette, walk the cel list, choose the
subposition bits, apply the blue-LSB or IPNLSB selections, or write the
framebuffer; `frame.rs` owns the last of those. It does not read the frame
buffer for the Source-B data: the corpus's cFB source reaches this routine
through the decoded pixel's `secondary` field, and a control that selects
the B side without it is refused.

The palette is not a parameter. `pixel::decode` has already resolved the PIP
entry into the pixel's colour, D-bit and multiplier fields, so a palette
argument would only repeat that lookup.

### Where the corpus does not settle it

The brief calls the multiplier's output width contradictory. Printed p.50
also explains that no wire is needed for the product's least significant
bit because the next divider truncates it. Seven signal lines can therefore
be read as product bits 7:1 with bit 0 implicit. The routine preserves that
eight-bit numeric range, clears bit 0 and shifts by one to four positions,
consistent with the documented 1/8 through 8/8 scaling factors. This wiring
interpretation has no hardware-trace confirmation.

The multiplier's three-bit code counts from one, because the MV signal
"represents a multiplying factor in the integer range, one to eight" and
Table 1.2 encodes MxF zero to seven as times one to eight. The `xx`
selection is "multiply by default value, 1 or 0"; the corpus does not say
which, so the neutral factor, one, is used. Table 1.3's AV3:AV4 = `11` is
the right-side divider's reserved value with no documented divisor, and is
refused rather than guessed.

The black converter's enable is a reading: the patent calls it "selectively
enabled ... when special background effects are desired" and the flag table
calls BGND the "background SPRYTE type" and NOBLK the "no black SPRYTE
type", but nothing joins the flags to the converter. The converter runs
when BGND is set and NOBLK is clear.

The source decoder supplies transparency to the pixel processor. It detects
zero RGB before downstream blue-LSB selection and PPMP feedback (Brief 076).
The D bit can be set on a transparent pixel.

`ppmp_pipeline::control_fields_scaling_and_limits_follow_the_patent` checks
every control-word field, the eight MxF scaling factors, the four
first-divider encodings, both alternate multiplier sources, the adder's
four secondary sources, the exclusive-OR mode, the wrap limiter's three
limits, the sign extension, the right-side divider's three documented
selections, the control-half selection under every D-mode override, the
black conversion, the transparency rule and every explicit refusal. It needs
this module, `ccb.rs` and `pixel.rs`, without a machine instance. It also
checks successful primary Source-B scaling and Dv2's arithmetic division of
the sum of Source A and Source B.

### Machine register and framebuffer wiring

`crates/core/src/machine/cel.rs` connects CPU MADAM accesses to the existing
CCB decoder, source unpacker, raster walker, IPS decoder and PPMP. Authority:
Opera Hardware Addresses §2.1 pp.11–14,17; WO 94/10643 Tables 1.0–1.7 and
claim 23; WO 94/10644 Fig.8; Opera Hardware Specification §§3.5–3.5.3,
3.6.4,3.7.8.1,3.7.10–3.7.11,3.15.8. No other emulator or external model was read.

`0x5A4` is the **first-CCB pointer**, not PPMPC. PPMPC remains at `0x120`.
The eight CEL Control/Data latches at `0x5A0`–`0x5BC` read/write bus bits
23:2; other bits read zero. Only the first-CCB latch initiates a fetch;
unspecified intermediate DMA-stack updates are not synthesized. CLUT/MID
at `0x580` belongs to video DMA and is not a PPMP divider register.

PIP writes at `0x180`–`0x1BC` deposit high then low halfwords into adjacent
palette entries. Reads at `0x180`–`0x1FC` return one entry per word address,
zero extended. This follows the map's asymmetric L/R read ports; unused
read lanes and write-pair order need a CPU port trace for confirmation.
LDPIP fetches the table's 4/8/16 words into the first 8/16/32 entries,
retaining the remainder. The palette is retained across cels and resets.
PIPA zero chooses unpadded low indices; nonzero narrow-source padding is
refused because its individual address wires remain unresolved.

CPU PPMPC and shape writes update the raster registers. CCB optional loads
replace only requested groups; the seven-word optional burst is fetched if
any size, perspective or PPMPC group is requested. CCBPRE preambles follow
that burst or the six mandatory words; otherwise they prefix source data.
The raster's next-row register state and loaded PPMPC are readable through
the corresponding CPU ports. SKIP bypasses optional loads and source fetch.
Next CCBs are fetched after the previous cel's writes, preserving list order.
Sources are snapshotted per cel; same-cel feedback timing is not modelled.

REGCTL0 selects independent read/write modulos; REGCTL1 contains inclusive
clip maxima. With modulo `m`, framebuffer word index is
`floor(y/2) * m + x`: even Y occupies bits 31:16, odd Y bits 15:0.
REGCTL2 supplies current framebuffer Source B only when selected by PPMP;
REGCTL3 supplies destination storage. Base bit 1 advances the starting
line to odd. A write preserves the other halfword. Words use the CPU's
selected endian mode; a DMA lane trace would settle independent DMA endian
behavior. Only fitted DRAM/VRAM is accessed; crossing a window is refused.
Existing literal frame capture observes these writes with caller-supplied
pixel addresses. VDL/CLUT execution and display timing remain separate.

The host computes the paired word address in a wide integer and checks the
word index before appending the line's halfword bit. The native writer
validates the full fitted word and stores the two bytes for the selected
half in CPU endian order. [Destination addressing brief](../../agents/briefs/088-madam-cel-destination.md)

The adapter and PPMP share `ppmp::select_half`. The selected mode controls
both framebuffer reads and arithmetic. A forced mode can use an opaque
source even when the opposite mode requests a framebuffer read. The bus
tests cover both modes and preserve the companion halfword.

Within one native CEL the adapter reuses a shaded source PIN when its pixel
mode uses only CEL data. A mode that selects framebuffer data reads each
destination again, even for repeated PINs. The test writes different
framebuffer colours before drawing a repeated source over them.

TLLSB/IPNLSB and CFBDLSB choose the blue input LSB before PPMP. Engine
B15POS/B0POS select final output bits. PIPPOS chooses source subpositions;
otherwise the initial CCB position's fractional MSBs supply them, following
the hardware specification's description of the entire cel's subposition.
SWAPHV, literal NOSWAP and selected-source CFBDSUB are applied. Exact
subposition evolution under perspective needs coordinate-level traces.
Opera §3.6.2 explicitly selects source bit 5 for IPNLSB and CFBDLSB
code 3, matching hardware.h and the literal TLLSB definition in §3.6.3.1.
The adapter now uses that setting for both a packed cel and framebuffer
feedback. The bus regression writes and checks the resulting colours. `process_with_blue_lsb` receives
whether B0POS uses PPMP math, including the blue LSB in black detection only
in that case, as Table 1.4 note 2 requires. The standalone `process` assumes
all five blue bits are colour. The existing black-converter flag reading
remains a deliberate interpretation requiring a flag truth table.

SPRSTRT runs synchronously and clears CEL-ON after final RAM writes.
SPRPAUS requests a pause after a cel, including when requested while off;
SPRCNTU resumes the retained next pointer, and does nothing when off.
SPRSTOP drops execution state while preserving the pause request. Reset
cancels a paused list. These are functional command boundaries, without
DMA ticks, arbitration, interrupt-forced pause or a two-tick PPMP schedule.
Host limits are 4096 cels per start/continue, 1,048,576 source samples per
cel and 1,048,576 emitted destinations per command. Refusals return
`Stop::Cel`; prior completed writes/loads remain visible.

LINEAR8 framebuffer mapping, relative pointer units, REGCTL0's undocumented
`x` modulo, reserved selectors, superclipping and the existing raster's
dual-engine/MARIA modes are refused explicitly. Initial unprogrammed
latches/palette are host-zero; uninitialized raster groups remain absent.
Register sequencing, DMA/source traces, revision-specific maps and IPS
vectors would settle the gaps recorded in `madam.ppmp` ledger notes.

`machine::cel::tests::cpu_registers_reach_ppmp_and_paired_framebuffer` executes
ARM STR/LDR through the machine and checks RAM plus literal frame capture
under both profiles and endian modes. Focused companion tests cover Source-B
blending, independent modulos, Dv2, palette loads, packed transparency,
clipping, retained CPU/CCB state, pause/continue/SKIP, subpositions, blue-LSB
selection and explicit failures. The standalone PPMP unit test remains
independent of the machine.

`forced_halves_fetch_selected_source_b` and
`forced_halves_skip_unused_source_b_with_invalid_read_base` exercise the
decoded-pixel boundary with D opposite each forced half. They check primary
and secondary Source B, framebuffer results and preserved companion
halfwords, including an out-of-range read base when B is unused. Both fail
when the adapter selects from D alone.

The historical assembled-machine selftest was rerun after this repair using this clone's
target directory. It passes the former `0x5A4` refusal, executes the ROM cel
render and extracts a 320×240 PPM. Its next refusal is
`UnsupportedAccess { device: Madam, offset: 1412 }`, MADAM `0x584`
(CLUT/MID video DMA), phase 3, after exactly 2,248,231 instructions and
4,493,974 cycles. The PPM has three distinct RGB values: `(0,0,0)` in 56,320
pixels, `(0,57,0)` in 20,321 pixels and `(255,255,255)` in 159 pixels.
The result remains unpublished and the example exits 1. Video-DMA wiring
and a completed ROM self-test remain outside this repair. The ledger
records the offline reproduction command and evidence paths.

Brief 053's current-tree run passes that later refusal and publishes
`RomFail`, failures `08`, passed `17`, phase 6, after 13,968,277 instructions
and 22,598,241 cycles. The ROM starts two cel commands;
`Chips::cel_paint_pixel` calls `ppmp::process_with_blue_lsb` 40,960 times.
The 320×240 capture has 56,320 black, 20,116 green `(0,57,0)` and 364 white
pixels. `madam.ppmp` is `integrated` on this software exercise; no hardware
picture agreement or all-pass ROM is claimed.
[Exact commands, logs and complete caller path](../brief-053.md).

## madam.ram_sets

`crates/core/src/madam/ram_sets.rs` owns
[`madam.ram_sets`](../ledger/madam.md#madam.ram_sets). Authority:
**Opera Hardware Specification** (1993-08-18), §§2.3 (p.18), 2.4 (p.25), and
6.1.2 step 8 (p.113); **Opera Hardware Addresses** (1993-10-20), §2.1
(pp.8–10,15); **SDK `corpus/sdk/hardware_addrs.h`** (`DRAM_ADDR = 0x00000000`,
`VRAM_ADDR = 0x00200000`); **Panasonic FZ-1 Technical Guide (US)**, §3-1-1
(p.3-1).

`Config::from_registers(revision, msys_bits, mctl)` decodes MADAM's four
contiguous RAM set windows (`Dram2`, `Dram3`, `Vram0`, `Vram1`) according to
`MADAMREV`:

- **BLUE** (`0x44`) reads `MSYSBits` (`0x0004`): `VRAMSIZE` (`bits 2..0`: `1` =
  1 MiB Set 0 only, `2` = 1 MiB Set 0 + 1 MiB Set 1, `0` and `3..=7` invalid)
  and `DRAMSETZ` (`bits 6..3`: `b6,b5` selects 1/4/16 MiB with `3` unused;
  `b4,b3` = `00` empty, `01` Set 0 only, `10` Sets 0 and 1, `11` reserved).
- **RED** (`0x0101_0000`, `0x0101_0001`) reads `MCTL` (`0x0008`) and
  **GREEN / GREEN+ / PREEN** (`>= 0x0102_0000`) read `MSYSBits` (`0x0004`):
  the same `VRAMSIZE` field plus `DRAMSIZE` (`b6,b5` Set 2 = `0/1/4 MiB` with
  `3` unused; `b4,b3` Set 3 = `0/1/4/16 MiB`).
- **BROWN** (`0x40`, whose `MSYSBits` defines only `VRAMSIZE` and `SYSRAMSIZE`
  with no DRAM sets) and unrecognized revisions return `None`, as do illegal
  `VRAMSIZE` or reserved `DRAMSIZE`/`DRAMSETZ` encodings.

`Physical::from_totals(dram_bytes, vram_bytes)` splits physical DRAM and VRAM
across the four hardware sets, placing up to 1 MiB in `dram_set2` and the
remainder in `dram_set3` for `<= 2 MiB`, mapping larger hardware set totals
(`4`, `5`, `8`, `16`, `17`, `20`, `32` MiB) to `{0, 1, 4, 16}` MiB sets, and
placing up to 1 MiB each in `vram_set0` and `vram_set1`. `resolve` lays out
`[Dram2, Dram3, Vram0, Vram1]` contiguously from `0x0000_0000` and returns
`Unconfigured`, `Unpopulated`, `Mapped { set, physical_offset: rel % physical_size }`,
or `Outside`. Where the corpus is silent—pre-configuration reset state, exact
aliasing stride vs open-bus readback on oversized/unpopulated POST probes, CPU
ABORT gating during PON, BROWN's memory map, and arbitrary byte-total splits—those
gaps are recorded here and in the ledger without inventing bus exceptions.

`tests::decodes_contiguous_sets_and_detects_unpopulated_or_aliased_probes`
verifies BLUE/RED/GREEN/PREEN decoding, illegal/reserved/BROWN rejections,
contiguous layout, FZ-1 2 MiB DRAM + 1 MiB VRAM detection (`0x22` hitting
unpopulated `Vram1` and `0x29` mapping `Dram2 + Dram3 + Vram0` with VRAM at
`0x0020_0000`), `rel % physical_size` aliasing under oversized `0x52`, and
`Unconfigured`/`Outside` boundaries.

## madam.fence_fifo

`crates/core/src/madam/fence_fifo.rs` owns
[`madam.fence_fifo`](../ledger/madam.md#madam.fence_fifo). Authority:
**Opera Hardware Addresses** (1993-10-20), §2.1 "Fence FIFO" (pp.14–15) and
"DMA register stack" (p.17); **Opera Hardware Specification** (1993-08-18),
§§2.4.3 "MMU / FENCE" (p.27) and 3.18.1–3.18.2 "DMA Requesters" /
"DMA Register Operation" (pp.93–95).

MADAM offsets `0x0200..=0x027C` address the 32-halfword (`[u16; 32]`) shared
CEL data / Fence FIFO. As with the 32-halfword PIP stack (`0x0180..=0x01FC`),
writes are 32 bits wide across the first 16 word slots (`0x0200..=0x023C`,
`w = (offset - 0x0200) / 4`), depositing the high halfword (`L`, bits 31..16)
at index `2 * w` and the low halfword (`R`, bits 15..0) at index `2 * w + 1`,
while reads across all 32 word slots (`0x0200..=0x027C`,
`h = (offset - 0x0200) / 4`) return one 16-bit halfword zero-extended to 32
bits. CEL Image Data A and B each use 6 words (12 halfwords: `0..12` and
`16..28`, per §3.18.1 p.93), leaving halfwords `12..=15` and `28..=31` for the
128 fence bits:

- `0x0218` (`w = 6`) writes `FENCE0` (`FENCE0L` read at `0x0230`, `FENCE0R` at `0x0234`).
- `0x021C` (`w = 7`) writes `FENCE1` (`FENCE1L` read at `0x0238`, `FENCE1R` at `0x023C`).
- `0x0238` (`w = 14`) writes `FENCE2` (`FENCE2L` read at `0x0270`, `FENCE2R` at `0x0274`).
- `0x023C` (`w = 15`) writes `FENCE3` (`FENCE3L` read at `0x0278`, `FENCE3R` at `0x027C`).

Writes to `0x0240..=0x027C` (`X` in the WRITE column) are accepted as no-ops,
reads of the `X` slots return the stored halfword zero-extended to 32 bits, and
hardware reset `(R)` leaves all 32 halfwords unchanged (`(R)-> no change`).
`fence_words()` returns `[FENCE0, FENCE1, FENCE2, FENCE3]` and `fence_bits()`
packs them into `u128` (`FENCE0` in bits `31..=0` .. `FENCE3` in bits
`127..=96`); the absent `OCSPLAD.DOC` page-to-bit assignment is recorded in the
ledger notes.

In `crates/core/src/machine.rs`, `Madam` routes `0x0200..=0x027C` to
`self.fence_fifo` and routes the remaining OMA stack registers
(`0x0400..=0x056C` and `0x05C0..=0x05FC`, alongside existing `0x0570..=0x057C`
`player_bus`, `0x0580..=0x059C` `video_stack`, and `0x05A0..=0x05BC` `cel_dma`)
to `self.oma_stack`, masking every word to data bus bits 23..2 (`0x00ff_fffc`)
and clearing `NextAddress` (`offset + 8`) on `CurrentAddress` (`offset & 0xc == 0`)
writes and `NextLength` (`offset + 8`) on `RemainingLength` (`offset & 0xc == 4`)
writes across standard looping channels `0x0400..=0x056C` (§3.18.2, p.95) while
leaving non-standard `0x05C0..=0x05FC` `Next*` registers untouched.

`tests::fence_fifo_writes_32bit_pairs_reads_16bit_halves_and_survives_reset`
verifies the standalone 32-bit write / 16-bit read asymmetry, `FENCE0..=FENCE3`
packing, shared CEL FIFO `X`-slot storage, no-op `0x0240..=0x027C` writes, out
of range / unaligned rejection, and reset preservation;
`machine::tests::madam_fence_fifo_and_oma_stack_route_through_bus_and_survive_reset`
verifies bus routing, reset retention, and standard vs non-standard OMA stack
writes.
## Cel engine (brief 040)

`crates/core/src/madam/cel.rs` supplies command/status transitions, clip
fields, pointer refusal and framebuffer address translation to the existing
`machine/cel.rs` adapter. The adapter fetches CCBs and their source rows,
calls `pixel::unpack` and `raster::walk`, processes requests through IPS and
PPMP, then writes RAM. The five existing CCB, pixel, raster, PPMP and frame
modules remain unchanged; traversal and pixel arithmetic are reused.

Authority: Opera Hardware Addresses §2.1, printed pp.11–13,17; Opera
Hardware Specification §§3.5–3.5.3, pp.39–42, and §3.6.4, p.50;
WO 94/10644 §6.2, pp.95–96, Eq.5 and Table I, §§3,6.4,6.6.2,
Fig.8 and Tables 1.0–1.1,1.4,1.8.

The map places the first-CCB address at `0x5A4`, CEL Control's `xx=1`
slot. CEL Data starts at `0x5B0`, correcting the brief's label and offset.
The map names the commands SPRSTRT, SPRSTOP, SPRCNTU and SPRPAUS, and
the pixel control latch PPMPC. Its `(R)-> no change` markers specify reset
retention of the R/W latches; they do not specify command-read values.
Reads of write-only commands remain unsupported.

Eq.5 leaves address units unspecified. Retain the adapter's interpretation
using the specification's paired sixteen-bit framebuffer layout. Base is
a byte address; X and modulo count 32-bit vertical pixel pairs. Define
`q = y + ((base >> 1) & 1)`. The selected halfword's byte address is:

```text
(base & ~3) + 4 * (floor(q / 2) * modulo + x) + 2 * (q & 1)
```

Even q selects bits 31:16, odd q bits 15:0. Destination size stays sixteen
bits independently of source BPP. Applying the display-fetch base-bit-1
rule to rendering is a deliberate interpretation. A translator bus/lane
specification or rendering trace must settle Eq.5's units, that parity
rule and 24-bit wrapping. Negative coordinates, odd byte bases, arithmetic
overflow and unfitted RAM are refused. REGCTL1 supplies inclusive maxima
from bits 10:0 and 26:16; reserved input bits are discarded.

REGCTL0 follows the hardware address map for both groups: G1 selects
none/32/512/256/1024 and G2 selects none/64/128/x/1024. Add one selection
from each group, separately for reads and writes. Undefined `x` and
multiple selections are refused. Table I is on printed p.96, with different
choices and no register-bit map. A revision-specific selector table or
trace must resolve that disagreement. Relative pointers are also refused:
Table 1.4 note 1 gives both “word distance” and `REL = Target - PC - 4`
without settling units/sign extension. Only consumed pointers are checked.

SOURCEPTR supplies source preambles/data; REGCTL2 supplies selected CFBD
Source B through its independent read translation. REGCTL3 supplies the
write base. Fetching the next CCB waits for current writes; source data is
snapshotted per cel. Same-cel feedback timing needs a DMA trace.

The hardware specification settles CEL-ON's endpoints: start sets it and
final memory completion clears it; starting while ON has no effect.
Execution remains synchronous within start/continue, without DMA ticks.
END clears before a cel and sets after completion, remaining set after LAST.
Pause consumes its request at a cel boundary; continue resumes the retained
next pointer. Stop clears ON/PAUSED/END and preserves the pause request.
For a simultaneous LAST/pause request, completion clears ON before setting
PAUSED. Exact status-edge timing, END retention and that priority require
timed register traces. Interrupt-forced pause and arbitration are absent.
Existing adapter limits, PPMP choices and unsupported modes remain as
documented above and in the `madam.cel` ledger notes.

`cel_engine::registers_addresses_clip_and_list_follow_corpus` tests literal
command/status values, modulo sums, paired addresses, base parity and
pointer refusals, then walks a clipped cel, SKIP and LAST in order with
inherited register groups. Assertions cover both documented behaviour and
the explicit choices above. It uses only cel, CCB, pixel and raster modules;
no machine, CPU, bus, framebuffer or PPMP instance is required. Existing
machine tests cover register ports, reset retention and actual PPMP writes.

Routines: [madam.ccb](../ledger/madam.md), [madam.packed_cel_width](../ledger/madam.md),
[madam.raster](../ledger/madam.md), [madam.pixel](../ledger/madam.md),
[madam.frame](../ledger/madam.md), [madam.ppmp](../ledger/madam.md),
[madam.player_bus](../ledger/madam.md#madam.player_bus),
[madam.ram_sets](../ledger/madam.md#madam.ram_sets),
[madam.fence_fifo](../ledger/madam.md#madam.fence_fifo).
[madam.cel](../ledger/madam.md).

## Banked matrix multiply

The first sixteen math-stack words store the matrix at a four-word row
stride. Each StartProcess exchanges the CPU and hardware banks. Command
2 on Green and command 1 on Red produce three signed 16.16 outputs in the
submitted bank. Green command 0 exchanges banks alone. Operands retain
their fractional product bits through each dot product. The functional
model reports completion synchronously. Green command 3 and Red command 2
add the N/Z divide (ledger `madam.matrix_mac3_divide`); Green command 1 and
Red command 0 multiply the full 4×4 matrix (ledger `madam.matrix_mac4`).
Hardware latency, the 4×1 and 1×1 multiplies, the divides and CCB
conversion remain open; calls to them are counted.

The register map and arithmetic appear in Opera Hardware Addresses pp.18–20
and Opera Specification §3.16.1 p.90.
