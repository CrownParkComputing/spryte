<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# XBUS

The expansion bus is an eight-bit parallel bus for peripheral byte
transactions. `crates/core/src/xbus.rs` implements
[xbus.protocol, xbus.devices and xbus.poll](../ledger/xbus.md);
`crates/core/src/xbus/cd_rom.rs` adds
[xbus.cd_rom](../ledger/xbus.md), the internal CD-ROM drive as device 0.

## What the corpus says

Authority: [WO 94/16382, “Expansion Bus”](../../corpus/patents/wo09416382a1_-_expansion_bus.pdf),
Detailed Description I, II.A–M (printed pp.5–23, PDF pp.7–25), IV–V
(printed pp.25–27), Figs.6 and 20.

ADB[7:0], control signals and strobes connect in parallel. Only IDIN/IDOUT
are daisy chained (I, II.A). The brief's report framing and trailing
padding are not specified by this patent; the earlier description of a
serial expansion bus was incorrect. The implementation adds neither.

## Addressing and transactions

After power reset, a device is unselected, IDOUT is low and address
assignment is active. The host supplies seventeen STB- pulses. Each device
counts pulses with IDIN low and latches that count when IDIN is high,
then raises IDOUT for the next device (II.B, Fig.6). Call
`assignment_strobe` with the preceding endpoint's **pre-pulse** IDOUT;
devices receive addresses 0–15. Invalid configurations return errors
instead of wrapping. The API models complete pulses because II.B and
IV describe their edges differently.

`Transaction::decode` implements all eight SEL-/CMD-/WR- encodings
(II.D, p.11). Selection compares only the low four address bits. An
endpoint stays selected until a different address is selected; unselected
endpoints ignore other transactions. The reserved `011` transaction has
no defined operation and is ignored here.

Independent command, data-write, data-return and status-return FIFOs
preserve byte order. `Device::new` accepts nonzero FIFO and chunk sizes;
the patent makes both device dependent. Each FIFO independently receives
the configured capacity. A host write to a full FIFO drops that byte and
returns `Response::overflow`; the peripheral must turn this into an
appropriate error report (II.L supplies no exact encoding). Empty status
or data reads return `ReadByte::Undefined` immediately, without changing
state. Peripheral producer batches reject insufficient space atomically
so callers can retry.

## Status, reports and reset

`complete` queues the supplied payload followed by the mandatory Status
Byte; its ERROR flag is bit 4 (II.E). Small status replies have a
device-defined fixed length, including on error (II.H). There is no
alignment or trailing padding. Data chunks control interrupts rather
than report length; a final partial chunk remains available (II.H,J).

Poll bit 1 enables interrupts when high; bit 2 records media access and
clears on writing one; bit 3 is active-low device reset. Status-valid and
chunk-valid bits 4 and 5 are active low and ignore writes. Bits 0, 6 and
7 read zero. `ReadPoll` has no side effects. An enabled endpoint pulls
INT- low whenever status is available or a complete data chunk is ready,
including while unselected (II.F,I). `ready_low` represents driven RDY-
levels or an undriven line: reads drive it low, and command/poll writes
drive it low when Media Access was set at the transaction's start (II.G).
The write-one-clear edge ordering is unspecified; this model samples
Media Access before clearing it.

Power reset clears all FIFOs, address/selection and IDOUT, sets Media
Access and disables interrupts (II.M). Poll reset clears FIFOs while
preserving addressing, selection and the other poll bits. Its power-up
level is unspecified: choose high/released. While asserted, command/data
writes are ignored and producer batches rejected; a poll write releases it.

The required Read Identification command is seven bytes beginning with
`83H`; the optional Download Driver command begins with `87H`. Six
reserved command bytes have no defined values: host templates choose
zero and identification accepts nonzero values. `identify` services a
queued seven-byte identification command when enough response FIFO space
is available. Ten reply bytes contain manufacturer, device, revision,
flags and driver-size pairs (II.K). These remain raw byte pairs because
numeric byte order and word width are not defined here. Flag-byte 0 bit
0 advertises a downloadable driver; caller-provided identification must
agree with its peripheral's capabilities.

II.K requires ten identification data bytes; II.E,H require a final Status
Byte for every command. This model returns ten bytes **plus** zero success
status. Whether identification is an exception needs a peripheral
specification or hardware capture. Other command execution, overflow error
status generation and optional driver downloads belong to the peripheral,
using `take_command`, `take_written_data`, `return_data` and `complete`.

## Scope and verification

Transactions are atomic. No CLIO mapping, host/expander controller,
electrical simulation, per-edge timing or interrupt latency is implemented.
III.A omits numeric timing values. Its RD_DATA-only ADB-drive statement
conflicts with II.D,G, which explicitly require RD_STAT and RD_POL to
drive ADB; the implementation follows those transaction descriptions.
II.H's ambiguous references to validity bits being “set” yield to II.F's
explicit active-low definitions.

Peripheral specifications and captures would settle reset defaults,
reserved/overflow behaviour, media-clear timing, reply byte order and
identification status. Electrical specifications and traces would support
a timed model. Every choice is also recorded in the ledger.

`protocol::selection_fifos_and_status_follow_the_patent` checks the
transaction table, sixteen-device assignment, all address high-nibble
aliases, selection, independent FIFO order, partial chunks, final status,
poll semantics, RDY/INT, reserved identification bytes, overflow, undefined
empty reads and reset. It imports only this module.

## Finding a device: xbus.devices

Authority: [Opera Hardware Specification, 18 August 1993](../../corpus/hardware/opera_specification_1993-08-18.pdf),
§§3.22.3–3.22.5, printed/PDF pp.105–107. The PDF is authoritative:
§3.22.5 prints **x'8F'**, whereas Brief 027 says x'BF'.
`devices::EXPANSION_BUFFERS` is therefore `0x8f`.

Discovery has two phases: assign a bus number, then ask the selected
device for its identity. `devices::Peripheral` wraps the existing patent
`Device`; its seventeen `assignment_strobe` calls use the preceding
endpoint's pre-strobe IDOUT. Broadcast the corresponding write-select
strobes through `transact` as well. The wrapper stops unconfigured
counters at 15 with IDOUT low, reserving numbers 0–14 for peripherals.
Only the first on-board device may respond at zero; a newly attached
device that latches zero declares itself invalid. Overpopulation cannot
wrap into an existing device address.

`Address::selection` supplies the selection byte, with bit 7 set for
external timing. Endpoint selection still uses the patent's low four
bits. Bit 7 does not enable buffer routing; the host/buffer controller
must apply its timing and service-range rules. Unspecified bits 4–5 and
reserved bit 6 are chosen zero in canonical addresses. Device 15
represents the expansion buffers: configuration software selects `0x8f`,
reads the buffer poll register for overflow, then enables insertion
interrupts. The constant identifies that endpoint; buffer topology,
hot-plug detection and its special poll/interrupt circuitry are not
implemented here.

The peripheral supports selection, poll reads/writes, command writes,
status reads and data reads/writes, reusing `Transaction`, FIFOs and
`Identification` from `xbus.protocol`. The reserved transaction remains
unsupported. `identify` services the existing identification command;
there is no new framing, padding or response layout. The hardware
specification supplies no drive identification constants, so its caller
provides them. Existing patent choices about identification byte order,
final status and FIFO capacities remain those recorded by `xbus.protocol`.

The concurrent `drive.rs` implementation can own a `Peripheral`, provide
its corpus-derived identity and signal status/chunk conditions through
`poll.set_valid`. Host accesses use `Peripheral::transact`. The drive
uses `transport()` for `take_command`, `take_written_data`, `return_data`
and `complete`, and calls `identify` for the common identification
command. `address()` supplies its configured address, without hardcoding
a CD-ROM number. On tray/door closure it calls `poll.media_changed()`;
it observes `poll.local_reset()` for device reset effects. Drive command
execution and reset effects are outside this bus layer; local reset
preserves interface IDs, controls and FIFOs. No file on the drive branch
was read or changed.

## Reporting a media change: xbus.poll

Authority: the same PDF, §§3.22.1–3.22.2 and 3.22.4, printed/PDF
pp.103–104 and 107.

`poll::Poll` separates the asynchronous media-change source (DOOR/MDAFF)
from its synchronized reporting latch (DOORPOLL/Media Access). Power-up
and bus reset set media change; controls and sampled validity clear.
Door/tray closure sets the source without changing the readable poll
value. Every write strobe, including writes to another device, samples
device validity and sets Media Access if the source is pending. Reads
leave the samples unchanged. Command/poll writes to the selected device
report the synchronized Media Access on RDY; poll writes still work
while this indication is asserted.

The descriptive p.107 poll layout is D0/D1/D2 interrupt enables, D3 local
reset, D4/D5/D6 status/read-chunk/write-chunk validity, D7 Media Access.
Writing D0–D3 replaces controls; D4–D6 are sampled device signals and
ignore CPU-written values. Writing one to D7 clears both the reporting
latch and its media-change source; writing zero preserves them. Local
reset does not reset interface logic. Releasing it raises a new media
event, synchronized by the next write.

This layout differs from the patent endpoint's poll definition. The
hardware document itself calls its list descriptive and defers final
definitions to the expansion interface specification. `Peripheral`
intercepts poll transactions using this separate register and leaves
the patent transport and its ledger row unchanged. Validity inputs are
logical assertions; electrical polarities and interrupt output equations
are not inferred from this provisional list.

`Dipir::report` receives a hardware media-change indication and records
the selected address in DIPIR1, setting the DIPIR interrupt. Repeating
that device leaves DIPIR2 off; a different device records DIPIR2.
`Dipir::check` implements the p.104 table before the host emits a strobe:

| Pending | Select, read or write | Poll, read or write | Other transactions |
| --- | --- | --- | --- |
| None | All devices | All devices | All devices |
| DIPIR1 | All devices | All devices | All except DIPIR1's device |
| DIPIR1 + DIPIR2 | All devices | Those two devices | None |

Denied CPU activity returns `Denied::CpuTimeoutAbort`; denied DMA
returns `Denied::DmaHalt`. The host must avoid broadcasting denied
accesses, then perform the actual abort or DMA halt. For an allowed
access, broadcast the strobe to every `Peripheral`; after a selected
command/poll write returning `ready_low == Some(true)`, call
`Dipir::report` with its address. Read readiness does not report DIPIR.
The table also names read-select; `Access::ReadSelect` checks it without
assigning a wire encoding to the patent's reserved transaction.

Recovery order is mandatory: write the affected poll register(s) to
clear MDAFF, then issue CLIO soft-reset-and-DIPIR-clear. The host calls
`Dipir::soft_reset_and_clear` for the latter's protection-state effect
and separately performs the CPU-at-zero restart with ROM activated.
Clearing the DIPIR interrupt is independent and may happen at any time;
neither interrupt acknowledgement nor poll acknowledgement alone
removes system protection. There is no CPU setter for DIPIR addresses.

The passage leaves simultaneous media set/clear priority and RDY edge
ordering unspecified: acknowledgement wins at the write edge, while
RDY uses the pre-edge reporting latch. Reset release creates a fresh
source event after that edge, sampled on the next write. Address
comparison width is unspecified: protection compares device numbers,
preserving the complete canonical address in DIPIR registers, so bit 7
cannot create a second device or bypass protection. Rule 2 does not
specify retaining an already-filled DIPIR2: a further non-first report
replaces it, following the literal assignment. A definitive expansion
interface/CLIO specification or hardware captures would settle these
choices and the poll layout. OLD DIPIR is expressly unfinished in the
source and is omitted. CLIO register mapping, interrupt delivery, reset
vectors, bus timing and expander circuits remain host integration work.

`devices::tests::devices_identify_and_reserve_the_buffer_address` verifies
discovery, saturation, external selection bytes, identity/FIFO reuse and
late-device rejection. `poll::tests::poll_latches_media_changes_and_dipir_protects_transactions`
verifies asynchronous-to-write synchronization, explicit acknowledgement,
local/bus reset separation, RDY reporting, both DIPIR addresses,
independent interrupt clearing and every protection-table cell for both
CPU and DMA. Both tests depend only on XBUS.

## The CD-ROM drive on the bus: xbus.cd_rom

`crates/core/src/xbus/cd_rom.rs` joins the drive's own byte interface
([`drive.md`](drive.md)) to the bus's transaction vocabulary, as the
[Panasonic FZ-1 Technical Guide (US)](../../corpus/hardware/panasonic_fz-1_technical_guide_us.pdf)
places it: section 4-2 (printed p.4-4) has the OSA carry the internal
CD-ROM drive on its CD bus and assigns **the first internal CD-ROM drive
to expansion-bus device 0**. The endpoint is therefore addressed at number
0 and ignores every other selection byte.

Section 4-3-3 (printed p.4-8) frames a command at seven bytes, with Abort
the stated exception. The endpoint accumulates command bytes and submits a
complete command to the drive; Abort, whose length the guide leaves out,
waits for the host to state the packet boundary with `submit_delimited`.
An opcode the guide does not list is refused, nothing is left pending, the
packet is retained for a retry and further command bytes are refused until
the host clears the refusal — a refusal cannot corrupt the next command's
framing.

The reply and the data remain the host's to supply. The guide fixes the
status FIFO's *lengths* and order — Command Tag, payload, final Status
Byte — but not the payload contents or the Status Byte's value, and it
gives no Read Data parameter layout, so the endpoint cannot choose a
sector. `complete` and `refill` are the host's entry points, and the
drive's existing length rules apply to them.

The poll byte is the patent's II.F layout: the host's control bits, media
access, an empty status FIFO and a data FIFO below the device's chunk
size. The chunk threshold is a device property the documents do not give,
so the host states it, as the CLIO's controller does for the generic
endpoint. `xbus::poll_byte` now holds that layout for both.

Identification is not reconciled by the corpus, and the endpoint does not
pretend otherwise. The expansion bus's identification reply is ten bytes
with no Command Tag (patent II.K); the drive's own Read Identification
reply is a Command Tag, ten payload bytes and a Status Byte (guide
4-3-3). Because the guide puts the drive at device 0, the two descriptions
meet at one endpoint, and nothing in the corpus says which framing the
machine returns. Device 0 serves the guide's drive framing, with every payload byte and
Status Byte supplied by the host. The generic patent helper remains available
for other endpoints and does not manufacture a device-0 identity.

The endpoint is now **CPU-reachable**. Machine decode sends CLIO offsets
`0x0500–0x05ff` to `clio::xbus`, which owns this `CdRom`. `Machine::drive()`
returns its drive, so host mounting, CPU commands, CPU FIFO reads and the
existing expansion-to-RAM DMA all use one mounted stream. The windows are
`SEL` (`0x0500–0x053f`), `POLL` (`0x0540–0x057f`), `CMDSTAT`
(`0x0580–0x05bf`) and `DATA` (`0x05c0–0x05ff`), relative to
`0x03400000` (*Opera Hardware Addresses*, §2.4, pp.31–32). Only the low
write byte is transferred; read upper bits are zero. Selection compares
bits 3:0; other device numbers do not reach the drive.

This is the documented CPU route with host-supplied CD ranges/replies,
not evidence that the BIOS uses it. Brief 055 rechecks the PDF authority:
*Opera Hardware Addresses* §2.4 pp.31–32 explicitly names these four
expansion-cycle windows, and Technical Guide §4-2-2 p.4-4 (PDF p.26)
connects the OSA and assigns the internal drive to device zero. The older
Hardware Specification §3.14 p.77 omits CD control; it does not erase the
later document's generic CPU expansion registers. The corpus still gives
no separate CD register map or complete OSA/drive command protocol. The
existing route is retained; no alternate mapping is guessed from traffic.

The CPU sees the patent II.F poll byte: bit 2 media access (write one to
acknowledge), bit 4 high when status is empty, bit 5 high when less than
one host-selected chunk is buffered. Bit 1 enables interrupts from either
active-low valid condition (II.I), including while another device is selected.
One byte is this adapter's host chunk threshold, not a measured drive constant.
The hardware specification §3.22.4 lists a different descriptive poll layout,
but explicitly defers real bit definitions to the expansion interface spec.
The patent layout is the deliberate choice here; atomic reads keep their
value stable, without claiming asynchronous write-edge latch timing.

Undefined FIFO reads and undocumented command/input-data writes stop the
machine with `Stop::CdRom { offset, reason }`; no fabricated reply continues
execution. A command may wait for host completion while the CPU polls.
Interface reset clears selection, framing, poll controls and refusals, and
reports media access. It retains the medium and drive state: their reset,
Abort and flush effects are unspecified. Owned media are I/O streams, so
CLIO is no longer clonable; existing random/video tests compare independent
references and complete state snapshots.

The existing atomic `WRSEL` ARMCTL grant and expansion DMA are reused.
OSA arbitration, downstream enumeration, device-15 hot-plug/overflow,
DMA-to-device, physical gate and bus timing, sector addressing and a title
loader remain unresolved. An OSA specification, complete drive protocol and
timed board captures would settle these gaps. Unit evidence and the measured
run below do not establish hardware fidelity; ledger status remains `unit`.

`cd_rom::tests::commands_are_framed_and_their_replies_travel_out_in_order`
checks that a command written to another device does not reach the drive,
that six bytes frame no command and seven do, that Read Identification
returns tag, ten payload bytes and Status Byte in order and that an empty
status FIFO reads as undefined, that Read Data delivers the host's bytes
in order and that its reply follows, that an undocumented opcode is refused
with nothing pending and blocks further framing, and that an Abort packet
waits for the host's boundary.
`cd_rom::tests::poll_reports_status_data_and_media_conditions` checks the
poll byte's media, empty-status and data-chunk conditions and the poll
transaction's value.

`cd_rom::tests::mounted_read_bytes_cross_the_bus_before_host_status` mounts a
synthetic stream, takes an explicit host range, checks bus byte order and
poll conditions, then returns the supplied tag/status reply. Machine tests
separately check all other device numbers, CLIO aliases, low-byte masking,
framing, the mounted stream, DMA and explicit unsupported-operation stops.

Brief 055's ledger-named
`clio::xbus::tests::register_windows_route_only_device_zero_and_report_fifo_conditions`
isolates the register-facing controller, endpoint and mounted drive, with
no CPU, Machine or Clio instance. It verifies all nonzero selections,
six/seven-byte command framing, media acknowledgement, both active-low FIFO
conditions, host-range data and host-supplied status through aliased windows,
and isolation of queued bytes when another device is selected. The earlier
endpoint and machine tests remain.

### Brief 054 measured run (2026-11-22)

From this clone, with all scratch inside the tree:

```sh
mkdir -p target/brief-054/tmp
TMPDIR="$PWD/target/brief-054/tmp" CARGO_NET_OFFLINE=true \
  tools/c5-title-boot.sh \
  <library>/bios/panafz1.bin \
  "<library>/games/Road Rash (USA).chd" \
  target/brief-054/run 600 original
```

Machine observations: **600 frames**, 128,122,717 instructions,
252,954,860 cycles, mounted disc `Some(0)`, **zero mounted-drive read calls
and bytes**, `stop None`, launcher exit 0. The host frame limit ended the
run. Only frame 1→2 changes; frames 2–600 are byte-identical to
[`assets/boot_animation.ppm`](https://github.com/CrownParkComputing/spryte/blob/main/assets/boot_animation.ppm).
The picture remains the BIOS's vertical red diamond, blue cube, gold
ellipsoid/shadow and 3DO wordmark. **No title output is demonstrated.**
The harness's settled frame `Some(1)` is zero-based and still shows BIOS output.

The BIOS did not advance beyond its logo. No unsupported operation was
reported, so there is no operation or offset to map. Zero mounted reads
alone does not identify a missing readiness event, command or interrupt.
The next routine needs documented CPU/OSA readiness and command sequencing,
plus the unresolved drive reply and Read Data parameter contracts when
reached. The corpus and this run do not settle that wait; a timed FZ-1
bus trace or fuller OSA/drive protocol is needed to attribute it.

`target/brief-054/run.log`, `frame-comparison.txt` and `run/` retain local
observations and captures. First-frame SHA-256:
`f1ace55ea71dc52e47b3a8687c9334cce235ae21dcacd05d09b4c101be7c5ecb`.
Frames 2–600 SHA-256:
`1585e74403e271dba55906ed057f65f61dd8b7c336295c917fb0e42ab08cd7be`.
These are input-program observations, not hardware traces or claims about
BIOS/disc contents.

### Brief 055: observe the CPU path

Authority: *Opera Hardware Addresses* §2.4 pp.22–24,31–32 for CLIO
registers and expansion cycles, §2.5 p.35 for BLUE's alternate expansion
window, §2.7 p.36 for UNCLE SoftRev; Technical Guide §4-2-2 p.4-4
(PDF p.26) for OSA/device zero; Hardware Specification §3.14 p.77 and
§6.1.2 step 14 p.113 for the limits on CD control and the 200 ms startup
requirement. The PDFs were checked directly. Observations are retained in
[the compact bus evidence](../hardware/brief-055-bus.txt); raw records and
pictures stay under `target/brief-055`.

Set `RETRO3DO_BUS_TRACE="$PWD/target/brief-055/bus-accesses.log"` when
running the brief's `tools/c5-title-boot.sh` command. The new file records
cycle, frame marker, direction, address, width, value, decoded device/offset
and outcome, including aborted accesses to the mapped windows. Frame markers
are the completed-frame count at each host quantum's start; cycles refer to
individual accesses. The observer excludes input program memories and DSP
program/data apertures. It never supplies a drive reply or changes timing.

The completed 600-frame Original run reports **0 medium-read calls and
0 bytes**, **128,122,717 instructions** and **252,954,860 cycles**: both
counts exactly match the baseline. Mounted disc is `Some(0)`, stop is
`None`, launcher exit is 0; no unsupported operation ends execution.
Only frame 1→2 changes, and frames 2–600 are byte-identical to
`assets/boot_animation.ppm`. The inspected picture is the BIOS's red
diamond, blue rounded cube, gold ellipsoid/shadow and 3DO wordmark.
**No title-owned output appears.**

The post-logo traffic contains VCNT reads at `0x03400034` returning
`0x00000105`, `0x00000106`, and `0x00000804–0x0000080a`;
CLIOREV `0x03400000` returns `0x02010000`, the configured RED revision.
CSYSBITS `0x03400004` and UNCLE SoftRev `0x0340c004` each read zero
and receive a zero write. These are the addresses named by the corpus,
not newly identified CD registers. Both revision-storage registers are
documented as write-only; their read values are unspecified, and the
existing model deliberately returns zero. The traffic does not establish
that zero is the real-board result or explain the firmware's intent.

After frame 3, the captured register traffic consists solely of 1,194 writes of
`0x00000002` to `0x03400044`. Addresses §2.4 p.24 names ClrInt0Bits
and assigns bit 1 to VINT1, whereas EXINT is bit 2. No CPU accesses to
SEL/POLL/CMDSTAT/DATA, expansion control/DIPIR, BLUE's alternate expansion
window or SlowBus SLOW2 are observed anywhere in the run. No new CD
register path can be identified from this traffic. The existing
corpus-documented route remains an explicit host-serviced mapping.

The 200 ms statement constrains startup; it supplies neither an OSA ready
register nor a response value or new CPU mapping. No startup completion,
interrupt, reply or read range is fabricated to force progress. Settling
the failure needs a synchronized FZ-1 CPU/CLIO/OSA trace through the same
boot phase, including write-only register readback, and fuller OSA/drive
documentation. If a CD command is reached, its reply payload/status and
Read Data address/count contract still require authority. BIOS-to-disc
reachability remains unestablished; ledger status stays `unit`.
