<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->
# ARM60

`crates/core/src/arm60.rs` implements ARM6 integer execution in the six
32-bit ARM60 modes, with no attached coprocessor. The brief identifies the
3DO clock as 12.5 MHz; this module reports MCLK cycles and does not impose
a wall-clock rate. Both routines have isolated unit coverage:
[arm60.core](../ledger/arm60.md#arm60.core) and
[arm60.timing](../ledger/arm60.md#arm60.timing). No hardware trace or game
boot has been established.

## Datasheet followed

Primary authority: **Zarlink ARM60 Data Sheet, DS3553 issue 4.2, October
2001**, sections 3–5 and 7, vendored as
`corpus/hardware/arm60_datasheet_-_zarlink_semiconductor.pdf`. Its encoding
figures and detailed cycle tables were cross-checked against GEC Plessey
issue 0.81 and VLSI Technology's ARM60 sheet. Zarlink is the latest vendored
revision and gives clearer instruction timing descriptions. Selecting it
does not establish that a 3DO contains its later P60ARM-B silicon: board
part markings and bus traces must settle the actual part/revision.

The three sheets agree on the implemented integer operations and 32-bit
exception state. Their timing summaries contain these discrepancies,
checked against the PDFs:

- GEC table 20 (p.65) and VLSI's Instruction Speeds (p.51) label the
  register-specified shift addend S. Zarlink section 4.4.7 and table 8 make
  it I; this implementation emits I. VLSI's summary also lists a shift
  addend for MSR/MRS, which their documented encodings do not permit.
- Zarlink table 23 gives a data-processing PC write an extra I+N. Its
  section 4.4.7 and table 8 specify an extra S+N, agreeing with GEC/VLSI's
  PC-write summaries. This implementation follows the detailed refill:
  2S+1N, plus I when the shift count comes from a register.
- Zarlink table 21 gives undefined instructions and absent coprocessors
  an extra internal cycle, for four cycles total. The generic SWI/trap
  summary lists three. This implementation follows table 21 for undefined
  traps and table 15 for three-cycle SWI entry.

The brief says ARM60 has no coprocessor interface. All three datasheets
describe one. The implemented machine has no **attached** coprocessor:
coprocessor encodings take the documented undefined-instruction trap.
The supplied opcode reference includes BX, long multiply and halfword
instructions from later architectures; the part-specific ARM60 sheets
govern. DDI 0100I and other emulator implementations were not consulted.

## Integer execution and exceptions

Implemented: all sixteen data-processing operations; immediate and
register shifts, including RRX and large counts; documented MRS/MSR
forms; MUL/MLA; B/BL; byte/word LDR/STR, including translated transfers;
LDM/STM with user-bank transfers and exception return; SWP/SWPB; SWI.
PC operand offsets, stored PC+12, carry/no-borrow, signed overflow,
unaligned single-word rotations, block register ordering and base-in-list
behaviour follow sections 4.3–4.9.

All 31 general registers and six status registers are represented,
including FIQ R8–R14 and each exception's SP/LR/SPSR bank. Reset release,
undefined instruction, SWI, prefetch/data abort, IRQ and FIQ preserve the
documented state and enter their vectors. Both early and late single
transfer aborts are selectable. Block transfers complete their access
sequence after an abort, stop register writes and restore the base for
recovery. Data abort outranks FIQ; an enabled FIQ can immediately preempt
the abort handler. Prefetch aborts remain pending in the pipeline until
their instruction reaches execution, and disappear when a branch flushes
that pipeline.

`register(15)` reads the next instruction address plus eight between
steps; `instruction_address()` reports that address without the PC bias.
`set_register(15, address)` replaces the PC and invalidates prefetched
words. `step` reports exceptions and cycles. A nonempty `Step.stopped`
means execution must stop at the reported address: the encoding or
operand combination lies outside documented valid operation. A
speculative fetch may already have happened; no hardware trap is invented
for cases the sheets merely prohibit. Invalid processor modes, unsupported
PSR forms, User SPSR access, prohibited R15 operands, empty block lists
and meaningless MLA Rd=Rm results use this path.

## Bus and timing contract

The caller implements `Bus`. `access` receives ordered instruction/data
requests with N/S classification, A[31:0], byte/word width, privilege,
write data and SWP lock state. It returns D[31:0], ABORT and additional
whole MCLK wait cycles. For reads, including byte reads, return the
**entire aligned bus word**, with endian configuration reflected in its
byte lanes. Word addresses retain their low bits; memory selects the
aligned word. Byte stores repeat the byte on every lane, and memory
enables only the addressed lane. Aborted writes must not commit.

`internal` reports I intervals and the address held during them, allowing
a board controller to schedule independent work. SWP's read and write
stay locked together. If its read aborts, the write-shaped request sets
`suppress_write`: the bus must report that cycle without changing memory.
The sheets do not tabulate abort-specific SWP pin sequencing; retaining
the normal table 14 cycle shape while suppressing its write is an explicit
model choice, awaiting a hardware trace.

Two words are prefetched, with each instruction performing its speculative
PC+8 fetch before executing. A cold pipeline needs an initial N+S;
`fill_pipeline` can account for that separately, otherwise the first
`step` includes it. Taken branches and PC writes perform two refill
fetches. Reported `Cycles` count actual requests. A store changes the
**following** fetch to N, as tables 11 and 13 prescribe; per-step N/S
attribution therefore need not match the overlapping speed summary for
an isolated instruction. Multiply takes 1S+mI, using the unsigned Rs
thresholds: 0/1 need one I, 2–7 need two, 8–31 need three, capped at
sixteen I. Failed conditions add only their normal fetch.

No fixed 3DO N/S duration, DRAM page policy, clock stretching, I/S cycle
merging or DMA arbitration is guessed here. Those belong to the external
memory controller: the machine supplies the documented cycle lengths as
wait cycles (ledger `machine.bus_timing`). Wait counts are whatever the
caller returns; a bare CPU with no board adds none. IRQ/FIQ inputs are
already synchronised, active-high requests sampled at instruction
boundaries; pin-level synchroniser delay and interrupt latency in
nanoseconds are not simulated.

## Deliberate choices and remaining scope

General/banked registers and reserved PSR bits initially contain zero for
repeatability; the sheets do not define those power-on values. Reset
preserves general registers and copies the pre-reset PC/CPSR into the
supervisor saved state, whose hardware values are explicitly undefined.
MULS/MLAS preserve C because the sheets call its value meaningless;
N/Z are computed and V preserved. MUL Rd=Rm produces the explicitly
documented zero. NV is treated as never per figure 6, although software
is told not to use it. Little endian and late abort are selectable
defaults, not established 3DO pin strapping. Unsupported cases and
meaningless/reset values need ARM6 implementation notes or hardware
measurements to resolve. User-bank LDM's following-cycle bank hazard is
not simulated; valid software follows the documented NOP restriction.

Left out: 26-bit compatibility modes and combined PC/PSR, their address
exception, dynamic PROG32/DATA32 changes, external coprocessors,
reset-held-low bus behaviour, electrical synchronisers, and the 3DO's
memory-controller/DMA implementation. The 26-bit modes are documented
hardware functionality, so this is explicitly a **32-bit-mode core**,
not complete ARM60 compatibility. Completing those modes requires their
compatibility specification and dedicated tests; board strapping and boot
traces would establish whether the 3DO needs them. Exact board timing
needs controller documentation and FZ-1 bus traces. Neither routine
claims trace validation or system integration.
