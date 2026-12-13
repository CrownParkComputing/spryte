<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# OMA

`crates/core/src/oma.rs` models MADAM's DMA inventory and accepted transfers.
`lib.rs` declares `oma`; the module has no dependency on the assembled core.
RAM and device ports permit independent unit tests.

Authority: *Opera Hardware Specification*, 18 August 1993, §§3.18–3.18.4,
printed/PDF pp.92–96, and *Opera Hardware Addresses*, 20 October 1993,
§2.2, printed/PDF p.17. Both PDFs are in `corpus/hardware/` and were
visually checked. The extraction loses the bold type identifying standard
channels and misreads some table cells.

## `oma.channels`

`channels::TABLE` retains the specification's 22 requester groups in printed
order. `Requester::info()` exposes their ADDR, LEN, ADDR', LEN' usage,
member counts, standard designation, looping, interrupt capability, burst
words, requester chip and FIFO words. `SlotUse::Address` preserves `1A`,
an address occupying a length column. A blank stays absent rather than
inventing a FIFO or grabber burst size.

The table includes CLUT control/video/mid-line, video and mid-line,
refresh, thirteen RAM-to-DSPP FIFOs, four DSPP-to-RAM FIFOs, DSPP EI,
expansion, the control port, CEL control data (the existing CCB stream),
PIP, CEL source start and image A/B, frame/command grabbers and the four
UNCLE/external directions. CEL A and B have independent address/length
pairs. The grabbers loop and count scan lines, but are not standard channels.

Standard channels are the bold DSPP, expansion and UNCLE/external entries.
`standard_pairs(member)` returns their current and next address/length
pairs. `registers(member)` returns only used physical stack columns, as
MADAM-relative byte offsets from the address map. The DSPP groups have
16-byte member strides; nonexistent members return `None`. The later map
calls the specification's DSPP EI destination the DSPP N stack, at `0x4f0`.
It is represented once.

The published totals remain **33 requesters, 38 address sources and 24
interrupts**. Expanding the row multiplicities gives 37 requesters. No
corrected table reconciles this; no external row is dropped to force a
match. Expansion has one accessible member: the footnote's second MADAM
member is inaccessible. Its `1x` interrupt and p.94's `???` member selection
remain `ExpansionUnresolved`.

## `oma.request`

`request::Channel::new` accepts a requester, accessible member, prior stack
state and interrupt mode. There is no inferred reset. Its four slots hold
unshifted 22-bit stack values. `read_register`/`write_register` expose bits
23:2 for both CPU address and length accesses; low two and upper eight
CPU bits carry no storage. RAM ports receive aligned byte addresses.

`Channel::request` receives an explicit direction and independent `Memory`
and `Device` ports. It transfers the documented burst, incrementing the
address and decrementing a nonnegative counter. Length is count minus one:
15 transfers sixteen words. A request using remaining length zero completes
its last word, then performs a standard loop test. A nonzero next address
reloads the current pair; zero next address completes the data. Backups are
retained. Every standard loop test reports a page break, even if it fails.

CLIO requesters return an end-of-block code with end-of-length and
end-of-data flags. MADAM requesters issue no CLIO codes. Immediate interrupt
mode notifies at length completion. The thirteen DSPP input channels also
support FIFO-empty mode: EOD arms it, and `fifo_changed` reports the
interrupt once the caller's FIFO drains. A successful loop alone does not
arm it. Expansion returns an unresolved interrupt event without choosing
an undocumented member.

FIFO occupancy and capacities use 32-bit RAM words. Device owns packing,
consumption and request generation. Insufficient data/space causes a host
`FifoNotReady` refusal without side effects. This does not invent hardware
FIFO recovery or replace the existing DSPP's 16-bit sample interface.

A request with negative length increments its address once and preserves
its length. A RAM read still fetches and delivers one erroneous word; a
RAM write performs no write and consumes no device word. Outcome reports
underflow and PRIVINT, plus DMANFW for CLIO requesters. CLIO must consume
that event, disable the offender and latch only the first offender in
BADBITS until cleared. This module exposes the event and member; it does
not write CLIO registers or CPU interrupt lines.

CPU writes to a standard current address or remaining length schedule the
corresponding next register's zeroing for the next explicit `tick()`.
Nonstandard writes do not schedule a clear. Caller owns ordering of ticks,
DMA and CPU activity.

## Deliberate boundaries and unresolved points

The p.96 EOL wording says “decremented to 0”; pp.94–95 explicitly define
count minus one and completion of the access observing old zero. The
implementation follows pp.94–95. Zero next address terminates; zero next
length with a nonzero next address represents one word. The contradictory
prohibition on zero address/length does not invent a current-address trap
or disable a final word. A corrected specification or hardware trace
would settle these cases.

Final partial bursts stop at the first completed length, including a
successful loop. Continuing within that same physical burst is unspecified;
a bus trace would settle this functional boundary choice. Basic
nonstandard bursts use their documented columns. CEL owner retains its
special length/loop/acknowledge controls; A's counter never reloads from
B's independent pair. Video previous/current pointer selection and the
grabbers' scan-line sequencing return `DeviceControlRequired`: this passage
does not specify their word-level control. CEL silicon documents and
video/grabber controller documentation would settle those operations.

No reset values, register-bank sharing, FIFO watermarks, sample packing,
concurrent CPU/device arbitration, memory fault/partial-transfer policy or
FIFO-interrupt cancellation rules are inferred. Callers provide prior
state, accepted requests, infallible word ports and device FIFO changes.
Owners sharing a physical nonstandard group must propagate updated slots.
Serialized calls decide ordering; caller advances pending next-tick clears
before dependent requests. Device specifications and hardware traces would
settle those missing details.

REGIS priority is marked WRONG/[TODO], CLIO internal priorities are left
open, and CPU termination ends TODO. No scheduler or timing is invented.
The specified termination order remains: disable DSPP DMA, disable MADAM
if required, then write length zero. This module does not pretend a zero
length alone stops an enabled transfer. Arbitration, device enable/reset,
full CPU shutdown, CLIO BADBITS/interrupt wiring and machine integration
remain with their owners.

The two named ledger tests cover the complete inventory/register pairs and
bursts/looping/completion interrupts. Additional focused tests cover
underflow read/write asymmetry, CPU next-tick clears, nonstandard columns
and host refusals. All tests run standalone with `rustc --test`; no hardware
trace or game compatibility is claimed.
