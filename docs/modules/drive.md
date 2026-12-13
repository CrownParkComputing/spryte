<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# CD-ROM drive

`crates/core/src/drive.rs` implements [drive.commands](../ledger/drive.md),
[drive.transfer](../ledger/drive.md) and [drive.cd_read](../ledger/drive.md). It models the drive's byte interface;
[`disc.rs`](disc.md) separately loads the filesystem from extracted user-data
sectors. Neither module infers a physical sector layout from an image extension.

Authority: [Panasonic FZ-1 Technical Guide (US)](../../corpus/hardware/panasonic_fz-1_technical_guide_us.pdf),
sections 4-2 and 4-3, printed pp.4-3–4-8 (PDF pp.25–30). The command table
and drive characteristics were checked against PDF pp.30 and 28.

## drive.commands

Section 4-3-3 defines 25 operation codes. `Operation` records each code,
command length and data/status FIFO lengths. Ordinary commands contain seven
bytes, beginning with the opcode. `Command::decode` preserves all bytes;
the guide gives no parameter meanings, addresses, counts or byte order.

Abort is explicitly an exception, but its length is absent. `command_bytes`
returns `None` for Abort. The caller delimits packets; the decoder accepts any
nonempty Abort packet without assuming a one-byte command or interruption of
an incomplete ordinary packet. Unknown opcodes and incorrectly sized ordinary
packets return host errors without a fabricated hardware error response.

`Drive::submit` retains the operation and returns the packet for the caller.
`complete` requires exactly the table's number of reply payload bytes plus
the optional final Status Byte. It puts the opcode first as Command Tag,
except for Read Sub Q and Reset. Reset produces no status output at all.
Read Sub Q produces eleven opaque payload bytes followed by Status Byte,
without a tag. Read Identification produces twelve total status FIFO bytes:
tag, ten payload bytes, then status. These lengths come from the drive table;
the generic XBUS identification helper is not used.

Status success/failure bit values and reply payload layouts are absent.
Callers supply them explicitly; zero is not assumed to mean success.
Invalid completions preserve the pending command for retry. Status reads
consume bytes in order, returning `None` when empty rather than inventing a
bus value. This is a host API choice, not an electrical empty-FIFO response.

Queue depth, overlapping commands and Abort priority are unspecified. The
model starts empty and permits one pending command, requiring all prior FIFO
output to be consumed before the next submission. It applies this rule even
to Abort and Reset. Command names alone do not establish mechanical state
transitions, reset defaults or FIFO clearing: none is synthesized. A complete
drive protocol specification and command/response captures would settle these
gaps, including actual Abort framing and effects.

`commands::command_table_and_status_fifo_follow_guide` independently checks all
25 codes, command lengths, zero/variable data lengths, every status length,
tag-first/status-last ordering and both exceptions. It also checks opaque
parameters, malformed-input rejection and retry without lost responses.

## drive.transfer

Brief 028 adds an owned opaque medium and explicit host byte-range refills;
see [front.launch](front.md#frontlaunch) for its hand-over policy and limits.
Neither method decodes drive command addresses or automatically refills data.

Section 4-3-1 specifies a FIFO interface, 32K bytes of buffer memory and
4.0 Mbytes/sec bursts to the machine. `refill` appends caller-supplied bytes
only during Read Data. `read_data` consumes available bytes in FIFO order,
copies no more than the caller's output space, and preserves the remainder.
Data and status FIFOs are independent; the caller chooses when completion
occurs relative to the final data read. Read Data has a variable data length
and a two-byte status reply; no sector count is guessed from its parameters.

The model interprets K as 1024 and Mbytes/sec as decimal MB/s. It limits unread
data to 32768 bytes and reports an ideal burst duration of 250 ns per byte.
This duration is for caller scheduling; reads do not advance a machine clock.
Empty reads transfer nothing and leave output untouched. Overflow rejects an
entire refill batch so it can be retried. These policies do not assert physical
FIFO partitioning, empty-bus values or overflow signalling.

`READABLE_FORMATS` records CD-DA, CD-ROM Modes 1 and 2, Mode 2/XA Forms 1 and 2,
regular CD-WO and hybrid CD-WO (CD-Bridge/Photo-CD). This is the documented
hardware capability list, not decoders for raw sectors or image containers.
The drive supports single/double speed and digital audio/subcode transfer,
without direct audio conversion; their command encodings are not specified
here and no audio or subcode decoding is implemented.

Buffer refill timing, seek/spin latency, physical sector extraction, transfer
chunk size, buffer partitioning and playback timing are unspecified. Refills
are explicit, untimed inputs; there is no hidden image reader or automatic
refill. The disc loader's filesystem interface does not supply a drive-sector
API. A complete drive protocol/buffer specification and timed hardware traces
would settle how a Read Data packet selects and streams published-image bytes.

Section 4-2 describes OSA between CLIO, the expansion port and the drive, with
the first internal drive assigned device 0. Section 4-3-2 lists data, command,
status-valid, chunk-valid, wait, enable, reset and strobe pins. This module
does not implement their gate logic, CLIO registers, bus arbitration or DMA.
[`xbus.cd_rom`](xbus.md#the-cd-rom-drive-on-the-bus-xbuscd_rom) is the
drive's bus-side service — it frames this module's commands and carries this
module's FIFOs out over the expansion bus — and is now hosted by CLIO device 0. `Machine::drive()` exposes this same
mounted drive to the frontend. CPU register reads and the existing expansion
DMA drain its FIFOs. Detailed OSA timing and board traces remain absent;
this work does not claim a CPU can boot a published image yet.

`transfer::buffered_read_is_fifo_with_documented_burst_rate` checks the buffer
capacity, format list, full and partial bursts, refill after consumption,
overflow preservation, independent status/data output and ideal burst duration.
Both named tests depend only on this module and the standard library.

## drive.cd_read

The CPU read path reuses `Drive::refill_from_medium(offset, bytes)`;
no second image reader or command parameter decoder is added. During a
pending Read Data, the host supplies exact ranges of the already-extracted
mounted stream. The routine seeks and reads the whole range before appending;
short reads, overflow and insufficient FIFO space leave queued data intact.
`read_data` retains FIFO order across refills and partial drains. `complete`
still enforces the guide's exact lengths and supplied Status Byte. Data and
status remain separate; completion timing belongs to the host.

`cd_read::mounted_stream_uses_host_ranges_and_preserves_fifo_and_reply_rules`
checks these rules on synthetic bytes with no rest-of-machine dependency.
The endpoint and machine tests prove the mounted bytes reach the bus.
Read parameters do not select a sector automatically: sector size, address,
count, refill schedule, mechanical latency and Status Byte encoding remain
absent. A complete drive protocol and timed hardware captures are needed to
supply them. No guessed address or success reply is used to advance BIOS code.

Brief 055 adds an isolated CLIO register-facing wiring test and records
[the CPU traffic](../hardware/brief-055-bus.txt). Its 600-frame boot again
makes zero drive-medium reads, with the same instruction/cycle counts as
Brief 054 and the same BIOS-only logo. No expansion-cycle access occurs;
the drive service is not reached by this measured BIOS run. The existing
host-range behavior is unchanged. [xbus.cd_rom](xbus.md#brief-055-observe-the-cpu-path)
owns the limited CPU/host reachability claim and the missing OSA/protocol
authority; `drive.cd_read` remains `unit`.
