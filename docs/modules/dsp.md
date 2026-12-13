<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# DSPP

The DSPP is the digital signal processor that sits beside MADAM: it runs
short programs, decodes and plays the audio, and moves data between the
coprocessor's memory and the DMA channels.

## What the corpus says

- WO 94/16383 gives the instruction set: the field decoder, the operand
  groups, the write-back selection, the branch conditions, the ALU and the
  barrel shifter, the semaphores, and the DMA channels.
- The CPU writes a word into a channel's CPU-write slot and the DSPP reads
  it back. The CPU's word waits in the EI FIFO control unit's temporary
  storage and is arbitrated against the word in the channel's FIFO; a read
  takes the FIFO's word and never the CPU's, which is why a read has to
  return the CPU's word rather than something else.
- The noise register's generator is not described in the corpus. The
  register's existence and width are; the sequence is this project's own
  choice.

## The DSPP's own address space

The DSPP has an address space of its own, and it is not the CLIO's window
onto it. The RAM/IO subsystem is mapped into "a 1k word address space"
with a ten-bit address bus, split three ways:

| Register set | Address range |
|---|---|
| External registers in (ETI) | 000h - 0FFh |
| Internal registers (TI) | 100h - 2FFh |
| External registers out (EO) | 300h - 3FFh |

(WO 94/16383, p.15.) Three of the offsets in the ETI range are this
project's:

| Offset | What it is | Where the corpus says it |
|---|---|---|
| 0EAh | the pseudorandom noise generator | p.16: "0EAh Pseudorandom noise generator (white noise)" |
| 0F0h - 0FEh | the fifteen input FIFO channels | p.16 and p.23: "an array of 15 16-bit wide, 8-word deep FIFOs, one corresponding to each of the addresses 0F0h - 0FEh" |
| 070h - 07Eh | the same channels, read without consuming | p.16: "070h - 07Eh Read corresponding input FIFO in 0F0h - 0FEh, but without removing the input word from the FIFO" |

The low half of the ETI range is mirrored — "locations 000h - 07Fh are
equivalent to locations 080h - 0FFh" (p.17) — so the noise register is
also at 06Ah. The peek window is the one place the mirror rule does not
apply: the document gives 070h-07Eh its own meaning, so the two windows
are different reads.

The CLIO's window onto the DSPP is a different thing again. Its DSPP
registers sit at x'17D0' - x'17FC' from `CLIO_ADDR`, and one of them is
also called `NOISE`:

> x'17F0' 0001 0111 1111 00zz NOISE  R  Read the noise value

(*Opera Hardware Addresses*, 1993-10-20, p.32.) The corpus does not link
the two registers, so **this project gives them separate state**. Nothing
in the DSPP module reads, writes or advances the CLIO's register, and the
CLIO's register does not advance the DSPP's generator. A hardware trace
would have to read both together to settle whether the CLIO's register
is the DSPP's own generator.

## Noise and input routines

### `dsp.noise` — the DSPP's noise source

The register is the corpus's: it is at 0EAh in the DSPP's data space, it
is read-only from the DSPP's side, and the patent calls it a
"Pseudorandom noise generator (white noise)" (p.16). The generator is
not: no document in the corpus gives a polynomial, a seed, a period or a
sequence.

This project chose a 16-bit maximal-length Galois linear feedback shift
register, with the polynomial `x^16 + x^15 + x^10 + x^5 + 1` (feedback
mask 0x8029, taps at bits 0, 3, 5 and 15) and the fixed seed 0x6B2D. The
reasoning is in the module's documentation; the short version is that the
corpus constrains the generator only in that it is sixteen bits wide,
that it is a hardware register of a chip that also contains a shift
register and an ALU, and that its output is white noise — and a
maximal-length shift register is the cheapest circuit that meets all
three. A unit test proves the period is the full 65535.

The sequence is this project's own and is not expected to match the
hardware's. A trace cannot settle it: per
[the golden-trace notes](../hardware/traces.md) it can show only that
successive reads differ.

### Input FIFO reads and peeks

WO 94/16383 pp.23–24 separates the eight queued words from the EIRAM
location the DSP reads. The consuming port returns the held word and
requests a FIFO refill. The peek window returns the held word without
requesting a refill. When that FIFO is empty, the held word repeats and
the refill sets underflow. The queue count and FIFO-empty interrupt
exclude the held word. A CPU write supplies the held data under the
existing channel priority. FIFOINIT clears the selected queue, held word
and fault. Cyclic execution restart preserves the data path.

The patent describes a refill on the next DSP tick. The board advances
M25 twice per modeled DSP instruction. Reads within that instruction see
the held data until the instruction finishes, then refills settle for the
next instruction. This is the same granularity as the operand executor.
Killing Time uses one priming read before each of its four EZFlix input
streams. The first DSP output from each plane now matches the order of
the movie data on disc. [Brief 087](../../agents/briefs/087-dspp-eiram-refill.md)

### The gaps, and what a trace would settle

- Whether a read consumes the CPU's word. The arbitration passage does
  not say, and this project follows the ledger's rule that a read never
  discard it. A trace would write a word into a channel, read the
  channel twice, and see whether the second read returns the same word.
- Whether the CLIO's window `NOISE` register is the DSPP's generator. A
  trace would read both registers together.
- Which external address the CPU writes to reach a given channel: the
  patent says only that the control unit "monitors external address and
  data bus lines, chip selects and read/write strobes" (p.24). A trace
  would write each candidate address and see which channel the DSPP then
  reads.
- Whether the peek window is a separate read port or the same port with
  the pop suppressed. A trace would read one channel through both
  windows and compare.

## `dsp.fetch` — program words and field decoding

`dsp::instructions` exposes the new components; `dsp::{fetch, alu,
branches, semaphores}` also re-exports their modules. `Fetch::word` reads
one 16-bit word from caller-supplied 1024-word program memory, latches
NRC, and increments the ten-bit PC. The caller chooses instruction or
operand decoding: the patent explicitly gives words no instruction/operand
tag (WO 94/16383, printed pp.6-8, 27; Fig.7).

`Instruction::decode` extracts arithmetic NUM_OPS, M2_SEL, the two ALU
source selectors, ASEL and BSEL, or control MODE, FLAG_SELECT, FLAG_MASK
and the ten-bit address. Figure 7B prints arithmetic bit 15 as `1`, but
pp.27,36 and Appendix I consistently specify `0`; this implementation
follows the prose and decoder. Special controls retain their raw fields:
the patent names SUPER_SPECIAL_OP without locating it in NRC(9:0), so
this change supplies no guessed special-opcode dispatcher.

`OperandGroup::decode` implements formats C-F. Immediates are 13-bit
signed values right justified with sign extension, or left justified with
three zero low bits. Direct/indirect operands retain their write-back bit.
One/two-register groups load R2 then R1 when both are valid; three-register
groups load R3, R2, R1 and have no write-back flags. A single-register
group uses R1. NUM_RGS=1 means two registers (Appendix II, p.58).

`RegisterMap::address` implements all mappings in Figs.9-10. RBASE/RMAP
default to zero as specified on p.46. Indirection reads the pointer's low
ten bits before reading data, and retains the final address for write-back
(pp.41-48). Figure 7E and p.43 assign WB1 to R1 and WB2 to R2; p.45's
second-operand reference to WB2 conflicts with those and Appendix II
pp.62-63, so it is treated as a prose error.

## `dsp.alu` — computation and write-back

`Computation::execute` fetches operand groups through `Fetch`, routes them
to M1, M2, A1, A2 and BS in that priority order, then computes and writes
the result through caller-supplied `DataMemory`. A masked latch retains
its prior value. An optional final operand supplies an explicit destination;
otherwise one marked input supplies its resolved address. Direct destination
contents are never read. Only ACC(19:4) is written, and an indirect pointer
is resolved once (pp.36-45; Appendix II pp.57,61-64).

NUM_OPS counts operands, including a destination, rather than encoded
words. A barrel operand is additional. For NUM_OPS=00, the explicit p.37
table selects zero operands for accumulator/masked inputs, or four when
an unmasked input or multiplier output is selected. Appendix I p.50 omits
multiplier-only requests in its expression; this implementation follows
the prose table and records the conflict.

`operate` implements the sixteen ASEL functions from p.13 on twenty-bit
words, including twenty-bit increment/decrement. A1/A2 acquire four zero
low bits. The signed multiplier supplies product bits 30:11; M2 comes
from its latch or ACC(19:4), with a carry word substituted for accumulator
on ADDC/SUBB (pp.10-12). ADDC applies carry at bit 4 for sixteen-bit
multiple precision.

`Shift` implements the p.14 BSEL table: no shift; left 1,2,3,4,5,8;
overflow clipping; operand-controlled selection; right 16,8,5,4,3,2,1.
Arithmetic right shift extends sign; logical right shift fills zero.
Operand bit 4 supplies shift type and bits 3:0 supply BSEL. Operand BSEL=8
selects the special rotation. Clipping chooses `0x7ffff` or `0x80000`
according to ALU overflow/sign. N,V,C,Z,X describe the ALU output before
shifting: Z tests bits 19:4 and X tests bits 3:0 (pp.14,28,40).

The patent does not settle every FNX/shifter detail. This implementation
chooses no-borrow C for subtraction, following Appendix III's stated
assumption, and subtracts !C at bit 4 for SUBB. Logical/transfer C/V clear;
negate/increment/decrement use signed twenty-bit overflow. Ordinary shifts
retain ALU flags. Rotation feeds old C into bit 4, sends bit 19 to C and
preserves bits 3:0; only the outgoing bit is explicit in the prose. FNX
and shifter truth tables or focused hardware traces would settle these
choices. Numeric OP_MASK bit assignments are absent, so masks use named
booleans rather than an invented register layout.

## `dsp.branches` — conditions and sequencing

`Control::condition` implements all twenty-four mode 1-3 field combinations
from Appendix I pp.50-51. Modes 1/2 test selected N,V or C,Z bits as set
or clear. Mode 1 with no mask tests Z AND X or its complement; mode 2
with no mask never branches. Mode 3 handles signed comparisons, unsigned
high/low-or-same, and exact/not-exact.

Brief 010 describes skipping words; the patent instead specifies absolute
ten-bit word targets (p.29). `Branches` supplies conditional branches,
JUMP, JSR, RTS, ACC(13:4) targets, and BFM sequencing. A taken branch
still fetches one sequential latency word before the target. `BranchWord`
marks that slot; callers suppress ordinary instructions there and may
execute the permitted special controls. Ordinary nested branches are
ignored. RTS remains allowed there, following Appendix I p.53.

JSR saves the already-incremented PC in the single SUBR latch (p.30).
BFM acts only in a taken branch's latency slot: one instruction at the
first target is fetched before transfer to BFM's target, without changing
SUBR (Fig.8, pp.31-33). The caller must enforce the restriction that this
target instruction takes one tick and requires no following operand words.
Completed ALU status must be supplied before testing a conditional branch.

## `dsp.semaphores` — one shared word, explicit ACKs

The patent specifies one shared data word, readable and writable by both
CPU and DSP, plus four status bits. Either writer replaces the word, sets
its own last-writer bit and clears the other writer and both ACKs.
An ACK write sets only that participant's ACK bit (pp.16-17).
Contrary to Brief 010, a DSP read neither consumes nor acknowledges data.

`Semaphore` exposes this handshake independently. `Dsp` maps status/data
reads at 0EC/0ED, their 06C/06D mirrors, and DSP ACK/data writes at
3EC/3ED. CPU access uses `semaphore_mut()` with `Participant::Cpu`;
`cpu_word()` returns the documented combined CPU read representation.
The hardware address document gives CPU status bits 19:16 as CPU wrote,
DSP wrote, CPU ACK, DSP ACK (section 2.4, printed/PDF p.33).
The DSP-side positions are unspecified: this implementation deliberately
uses the same nibble in bits 3:0, masks 8,4,2,1. A DSP status read trace
or register field table would settle that choice. Writes are serialized
in API call order; simultaneous-write priority needs arbitration evidence.

## Instruction component limits and verification

Default PC/NRC, accumulator, operands, shift/status latches, SUBR and
semaphore data/status are deliberately zero; initially Z/X are false.
These are API initialization choices, not hardware reset claims. The
semaphore also clears on `Dsp::reset`. Reset documentation or traces
would settle unspecified latch contents. RBASE/RMAP zero defaults are
explicitly documented by the patent.

Malformed arithmetic fields/counts, excess packed operands, immediate
destinations and competing write destinations return errors. Reads and PC
advancement already performed are retained, and no result write occurs.
Hardware recovery for invalid encodings is unspecified and needs error-case
traces. The code does not invent a recovery instruction or destination.

These are instruction-level components, not a complete timed DSPP runner.
Concurrent fetch/load/compute controllers, compute-wait ticks, buffered
MOVE arbitration, next-tick write-back scheduling, special-control/MOVE
execution and CLIO CPU-address routing are implemented by `dsp.step` below.
Timing overlap remains outside this instruction-level model.

Four ledger-named unit tests exercise published format vectors, all register
map distributions, operation/shift vectors, overflow/flags, mask reuse,
packed groups, indirect and explicit write-back, all branch conditions over
all 32 flag combinations, Fig.8-style BFM sequencing, and both participants'
ACK transitions. They also compile and run directly using
`rustc --edition=2021 --test crates/core/src/dsp/mod.rs`, without other core
modules. A separate DSP port test checks semaphore aliases and shared state.

## `dsp.tick_reset` — reset pulse propagation

This section records the initial isolated register model. The board now
advances the counter and handles both cyclic and CPU-selected resets.
[Board integration and clock behaviour](#fifo-transport-and-cpu-interrupts-2026-11-28)

`DSPPRST0` (CLIO offset `0x17E4`) selects one Ext_Reset tick;
`DSPPRST1` (`0x17E8`) selects two. Written data does not select a
reload value. Both writes are accepted by the machine.

The patent's RAM/IO reset logic (WO 94/16383, printed pp.19–20,
PDF pp.21–22) loads the counter from the **prior** reload and sets
reload to **565 on each asserted tick**. Therefore:

| Pulse duration | Counter after pulse | Reload after pulse |
|---|---|---|
| One tick | Previous software-selected reload | 565 |
| Two ticks | 565, propagated on the second tick | 565 |

565 plus three pipeline delay ticks gives the documented 568-tick cycle.
This corrects Brief 042's conflicting final register values: one tick
preserves the selected counter period, not the reload register; two ticks
propagate the default into the counter. *Opera Hardware Addresses*,
section 2.4, printed p.33, names the pulse durations and their intended rates.

DSP reads expose the counter at `0EF` and its `06F` mirror. Direct DSP
writes to `3EF` update reload without changing the counter (patent
pp.16–17). No CPU counter address is invented. CPU reads at CLIO offset
`0x3FBC` return the last DSP-written reload word, rather than the live
reload register. This readback is invalid at initialization and after a
two-tick reset until another DSP write; one tick preserves the last write
(*Opera Hardware Addresses*, section 2.4, printed p.34). The API represents
invalidity with `None`; the CPU bus deliberately returns zero when invalid
and zero-extends valid words. Actual invalid bus bits and upper-halfword
behaviour need a hardware trace. The combined interrupt/reload word at
`0x39DC` is documented but awaits interrupt-word integration.

Clock fields use 16-bit data words without an inferred narrower mask;
physical register width needs a width specification or boundary-value
trace. Initialization chooses the completed hardware-reset state,
counter=reload=565, because hardware reset is held for at least two ticks
(patent p.20). Pre-reset power-up contents require a power-up trace.

The reset applies its one/two ticks atomically. There is no DSP tick
executor: the counter holds its loaded value, and CPU cycles/reads do not
advance it. Implementing enable, underflow, audlock and the three delay
ticks in a clocked executor, with board clock/reset timing evidence, would
settle time integration. Tests check the 565+3=568 relationship; no elapsed
568-tick execution is claimed.

Noise, channels and pending words, and semaphore remain untouched by
deliberate policy. The patent generally clears processor registers/latches
(p.20) and preserves DSP memory (p.21), but does not map these peripheral
states to reset domains. A reset-domain description or peripheral reset
trace would settle that mapping. Documented PC/enable/pipeline clearing
awaits an executing DSP processor. Other CLIO registers, including PC/GW
and reset flags, remain unchanged under this brief's scope.

`Dsp::reset` remains unchanged as required. Its full-chip policy therefore
also leaves the new clock fields/readback alone; connecting hardware-reset
pulses there remains omitted by constraint, rather than a hardware claim.

The ledger test
`dsp.rs::tick_reset::reset_pulses_propagate_reload_and_select_cycle`
checks software writes, read-only counter/mirror, both pulse lengths,
565/568, second-pulse propagation, zero reload and readback invalidation.
It runs independently with
`rustc --edition=2021 --test crates/core/src/dsp.rs` and a `tick_reset::`
filter. A machine test checks write acceptance and CPU readback routing.

## `dsp.step` — memory, execution and CPU windows

`Dsp` now owns the DSPP's 1k-word data map: mirrored general ETI storage,
512 words of IRAM and 256 EO latches. ETI special registers retain their
existing FIFO/noise/semaphore handling; EO is write-only to DSP code and
CPU-readable only through the CLIO windows. N RAM keeps a 10-bit fetch port,
with the documented CPU windows writing its 512 physical words.

Operand groups are decoded when a CPU upload changes an N RAM word.
Arithmetic, MOVE and MOVEREG still fetch each raw word through the sequencer.
Rewriting an operand changes the next execution, including the error and
fetch-latch result for an invalid group. [DSPP patent, pp. 27–48](../ledger/dsp.md)

Each `step` fetches through the existing branch sequencer, executes an
arithmetic instruction or condition, and dispatches mode-0 controls. This
includes NOP, accumulator branch, RBASE/RMAP, RTS, OP_MASK, SLEEP, JUMP,
JSR, BFM, MOVEREG and direct/indirect MOVE. The pending branch word remains
a latency word; ordinary arithmetic and MOVE work are suppressed there.

An effective BSEL of zero passes the ALU's 20-bit result directly to
accumulator and write-back handling with its flags intact. Operand loads
and the shift mask still determine the effective BSEL. Road Rash Original
replays matched native and presented RGB hashes, the stereo DAC digest
and guest counters. Two CPU 14 comparisons lowered process CPU over guest
seconds 25–49 from 29.96 to 27.86 seconds and from 31.11 to 29.35 seconds.
[Brief 086 and timing method](../../agents/briefs/086-dspp-zero-shift.md)

CLIO reads route `DSPPPC` (`0x17F4`) and `DSPPNR` (`0x17F8`) to the live
fetch latches. N RAM writes use `0x1800..=0x1BFC` packed or
`0x2000..=0x27FC` one word at a time. EI uses `0x3000..=0x30FC` packed or
`0x3400..=0x35FC` one word at a time. EO reads use `0x3800..=0x39FC` packed
and `0x3C00..=0x3FFC` zero-extended, preserving the separate reload readback
at `0x3FBC`. Packed N/EI/EO words follow the CPU's selected byte order.

The board delivers two 25 MHz M25M ticks per 12.5 MHz CPU cycle while
`DSPPGW` bit 0 is set, and an instruction takes the ticks the patent gives
its words and indirections (ledger `dsp.tick_timing`). Sleep suspends
execution. A cyclic reset restarts the program and retains DSP memory.
CPU-selected reset also clears run enable and AUDLOCK. The enabled FZ-1
serializer continues clocking with the DSP stopped. Instruction overlap
and compute waits remain approximate. [FZ-1 audio clock](audio.md#audioclock)

## The two routines that were contested

`dsp.noise` and `dsp.fifo_cpu_word` are in the ledger with their derivations
written out, because an earlier release of this software shipped a core whose
noise routine and FIFO read matched another emulator's rather than the
specification. Both are reimplemented here from the corpus, by an implementer
who had not read that code. Physical comparison awaits the captures in the
[contested-routine checklist](../hardware/contested-traces.md).

Routines: [dsp.noise](../ledger/dsp.md), [dsp.fifo_cpu_word](../ledger/dsp.md),
[dsp.fifo_peek](../ledger/dsp.md), [dsp.fetch](../ledger/dsp.md),
[dsp.alu](../ledger/dsp.md), [dsp.branches](../ledger/dsp.md),
[dsp.semaphores](../ledger/dsp.md), [dsp.tick_reset](../ledger/dsp.md),
[dsp.step](../ledger/dsp.md).

## FIFO transport and CPU interrupts (2026-11-28)

Brief 059 replaces the single pending DMA word with eight-sample queues.
The machine services three-word bursts on FIFO demand, preserving both
halfwords and refusing to overwrite unread samples. Output ports are
3F0h–3F3h, as WO 94/16383 pp.16–17,22–24 states; Quick-Out latches at
300h are independent. Hardware Specification pp.94–96 supplies terminal
zero-count transfers, next-address looping and consumed-data interrupts.
FIFOINIT clears selected queues and DMA enables; output flush requests the
remaining complete RAM words. Odd halfword output tails and physical DMA
arbitration latency still require hardware evidence.

Brief 061 wires writes to 3EEh to DSPPINT (CLIO interrupt word 0 bit 11).
The CPU reads the DSP program's written word at CLIO+3FB8h or the relevant
half of CLIO+39DCh. This follows the patent's CPU interrupt-register entry
on printed p.16 and Hardware Addresses pp.24–25,33–34. The previous 240 Hz
host-generated interrupt and substituted counter had no hardware authority
and have been removed. Audio clock scheduling belongs to the loaded DSP
program.

Brief 062 corrects non-cyclic reset's control latches: AUDLOCK and the
primary run enable clear, requiring an explicit CPU restart (patent
pp.20–21). The serializer clock continues sampling when AUDOUT is enabled
while DSP instructions are stopped. Cyclic sample resets remain separate.

Brief 067 applies the counter side of the selected AUDWS reset: WO 94/16383
p.21 explicitly reloads the counter from the current software period. The
audio edge now clears pending underflow delay and reloads the counter as
well as restarting execution. It preserves AUDLOCK and the reload word;
an unselected edge is inert. A board regression checks the existing edge
under both profiles, and a focused DSP test covers zero reload and an
edge arriving during the underflow delay. No crystal or pipeline timing
claim is added.

Brief 068 applies the ETI mirror to FIFO status at 050h–05Eh and
060h–063h. Previously those reads returned coefficient storage instead
of the live status at 0D0h–0DEh and 0E0h–0E3h. The shared classifier now
handles the mirrors for both MOVE and arithmetic data ports, retaining
the separate non-consuming 070h–07Eh window.

Brief 069 corrects host counters: arithmetic audio writes and MOVE FIFO
reads were omitted by their separate data-memory adapters. Thus historical
zero nonzero-audio-write counts did not establish silent output. The mixed
instruction regression checks both adapters, zero/nonzero samples and
non-audio writes. Guest-visible data and timing are unchanged by counters.
