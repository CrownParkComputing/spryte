<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# The machine

`crates/core/src/machine.rs` composes the existing ARM60, memory bus, CLIO,
DSP data ports and MADAM register/raster state. `Machine` implements `Device`;
the harness re-exports that trait from core to avoid a circular dependency.
No other emulator implementation was consulted.

Brief 055 extends the existing opt-in `AccessRecord` diagnostic with cycle
and access width. `drain_access_trace` releases collected records without
touching chip state or advancing time. The launcher uses this to observe
register traffic across a boot without retaining an entire run in memory;
see [front.main](front.md#frontmain) and [CD reachability](xbus.md).

Authority: *Opera Hardware Addresses*, 1993-10-20, sections 1.0 and 2.0–2.4;
ARM60 DS3553 sections 3.5, 4.7–4.9, 5 and 7; Brief 015; `CLEAN-ROOM.md`
section 6. The hardware PDF in `corpus/hardware/` is authoritative. SVF is
on printed/PDF page **21**, despite the contents page and brief saying 19.
MADAM is on pages 8–13, CLIO on pages 22–34.

## `machine.reset`

Authority: *Opera Hardware Specification*, corpus catalogue 1993-08-18,
sections **6.0–6.2**, printed/PDF pp.110–115; section **2.3.1**, pp.20–21
for ROM overlay. The page footers read 11/16/93. Register locations and
per-chip reset markers come from *Opera Hardware Addresses*, sections 2.1
and 2.4. The reset specification takes precedence over earlier composition
choices.

`begin_reset` accepts five decoded events. R (physical reset) asserts
immediately and awaits a caller-qualified release edge. ROD (enabled
watchdog event) holds for four Tick edges. DR (diagnostic pin edge) waits
for the end of a CPU cycle, then holds for four MCLK edges. SR (CLIO soft
reset) and DIP (SOFTRES with CLRDIP) use the same MADAM path as DR.
`advance_reset` supplies the distinct clock domains; `release_reset` accepts
the qualified trailing edge only after the required hold. No CPU/board-clock
ratio is assumed. Ordinary CPU bus/internal cycles provide the CPU boundary;
`cpu_cycle_end` also accepts an external boundary. A hung non-CPU function
cannot recover through DR; R can replace that pending request. Other
overlapping events are rejected because priority is unspecified.

Actual CPU writes to CLIO CSTATBITS select SR/DIP and check execution from
DRAM, VRAM or ROM. Host-delivered events and trace commands require the
caller to qualify software origin and watchdog enable. Trace commands await
an explicit CPU boundary. Analog watchdog expiration, pin synchronization
and debounce have no implementation here.

Held reset blocks CPU bus effects and execution of further instructions,
pauses timer/video advancement and frame capture, and leaves cause bits at
their entry values until release. `run` reports transient `Stop::ResetHeld`;
`idle` advances only the host epoch during hold. `during_reset` reports the
specified two-tick MCLK, CPU reset/strobe suppression, AMY reset with only
V25M, inactive sync/refresh, stopped counters, ROM overlay and running
TMUXSEL. AMY/refresh/TMUXSEL are controls only: this machine has no live
devices for them. The TODO counter exceptions list is deliberately modeled
as empty. A completed list or per-counter trace would settle it.

R/ROD use the existing full chip reset-marker routines. DR/SR/DIP clear
MADAM CEL activity but preserve unrelated chip registers and DSP state;
DIP additionally clears the modeled CLIO DIPIR information latches.
Hardware release sets the actual cause bits as follows: R leaves only
PONBIT; ROD leaves only RODBIT; DR sets DIAGRESBIT and preserves the other
three; SR clears DIAGRESBIT and preserves the other three; DIP sets DIPIRES
and preserves the other three, including DIAGRESBIT. R/ROD/SR disable the
watchdog, DR preserves it, and DIP watchdog activity remains unknown
(`None`) because the specification says `WD????`. Software must clear
cause bits; hardware release does not simulate that ROM work. This corrects
the earlier global reset's all-zero CLIO cause bits and missing reset kinds.

Release resets the existing ARM60 into supervisor mode with IRQ/FIQ masked
and its first instruction at zero. All lower 48 MiB RAM reads then reach
ROM, including unfitted RAM. Any successful write in `00XXXXX` removes the
overlay; the specification's software example writes zero to address zero.
ROM wraps at the existing aperture capacity because actual fitted ROM size
is unknown. RAM, ROM, general registers and literal pixels receive no
invented reset fill; host storage is preserved without claiming hardware
retention. The old reset incorrectly left address zero mapped to RAM.
The same `machine.run` loop can immediately fetch the reset ROM and resume
its supplied timer/video/capture schedule.

Post-release CPU-strobe delay, counter restart set, AMY release and refresh
readiness remain unresolved. The functional loop resumes immediately;
`ResetRelease` reports unknown strobe/refresh readiness and unstable video.
A started CPU instruction unwinds after a reset boundary with subsequent
strobes suppressed; this instruction-level core does not model partial
register effects cycle by cycle. Completed controller documentation and
synchronized traces would settle those limits. `Machine::reset()` remains
a convenience R assertion/qualified release with no bus cycles; it restarts
the host epoch and capture/source phases. Event-driven resets preserve the
epoch and freeze phases during hold. Those are host API choices.

Reset stops at hardware release. ROM owns status saving/clearing, safe
MSYS/MCTL values, software waits, memory initialization/diagnostics and
DIPIR recovery. Section 6.2 requires separate VCOUNT 10–13 windows for CLUT
and video DMA enable/disable; no such DMA integration or timed 250 ms
expansion reset is fabricated here. The safe status-save address/encoding,
LOOP and parts of recovery are explicitly TODO. Completed boot/reset
specifications, revision-specific register maps and board traces would
settle them. Existing DSP reset choices and retained MADAM marker policies
remain documented limitations, not new reset-specification claims.

## `machine.boot`

Authority: *Opera Hardware Addresses*, 1993-10-20, section **2.0**, PDF p.6,
and `corpus/sdk/hardware_addrs.h` (`ROM_ADDR`); *Opera Hardware Specification*,
1993-08-18, sections **6.1–6.1.3**, PDF pp.110–115; Brief 028.
Evidence: [machine.boot ledger row](../ledger/machine.md#machine.boot).

Call `machine.boot(&rom_bytes)` on a caller-configured `Machine`. It replaces
the ROM window at `0x03000000`, performs the existing R reset assertion and
qualified release, then runs the first complete ARM instruction through the
normal CPU/bus loop. Section 2.0 fixes twenty variable ROM address bits, hence
a **1 MiB aperture**, ending at `0x030fffff`. Section 6.1.2 requires the first
fetch at **zero through the ROM overlay**. Boot does not set PC directly to
`ROM_ADDR`, jump past the ROM's entry code, or emulate its initialization.
Reset also flushes an existing instruction pipeline.

The returned `Result<Run, &str>` separates refused host input from execution:
an active reset or an image outside 4..=1048576 bytes is refused without
changing ROM/CPU state. Successful installation returns actual first-instruction
cycles and any `Run::stopped` reason; inspect it before continuing with
`machine.run(cycle_budget)`. The one-cycle boot budget deliberately finishes
one whole instruction, including CPU prefetch, and can consume several cycles.
After execution begins, stop effects remain observable rather than rolling back.

The image is opaque caller data. The machine neither recognizes nor patches
a BIOS or disc. `rom/rom.bin` is the project's own demonstration ROM, built
by `rom/build.sh` from `rom/rom.s`; it cannot boot a commercial disc. A supplied
BIOS is a different program and supplies no hardware authority. Neither image
is selected automatically or used as a fallback by boot.

Actual fitted ROM capacity, short-image padding and host validation are not
specified. Boot accepts any byte length in the range above, preserves bytes
and caller-selected CPU endian strapping, and zeroes the unused aperture tail
so a shorter replacement cannot retain another ROM. It does not mirror the
image to fill the window. `load_rom` remains the lower-level prefix-loading API.
The existing reset convenience supplies an immediate qualified trailing edge,
restarts host cycle/source/capture bookkeeping, retains RAM and leaves ROM-owned
initialization to the executing program. Reset timing/readiness uncertainties
remain those documented under `machine.reset`. ROM population/strapping
documentation, a host image contract and timed reset traces would settle them.

Each machine owns one `drive::Drive` inside CLIO's device-0 `CdRom`;
`Machine::drive()` returns that same drive for host mounting and explicit
medium ranges. CPU command/status, poll and data windows now reach it, and
expansion DMA drains its data FIFO. Undefined FIFO reads and unsupported
commands stop with `Stop::CdRom { offset, reason }`. Reset/boot retain the
medium, pending command and FIFOs as host policy, without claiming a hardware
drive reset protocol. Read parameters, reply values, OSA arbitration and
commercial title boot remain unresolved. See [drive.cd_read](drive.md#drivecd_read)
and [xbus.cd_rom](xbus.md#the-cd-rom-drive-on-the-bus-xbuscd_rom).

The independent test `boot::tests::supplied_rom_fills_the_documented_window`
checks the literal 1 MiB extent with synthetic bytes, installation before reset,
reset before first fetch, then separately checks padding and input-refusal
policy. A recording endpoint replaces every CPU, memory bus and chip routine.
The composition regression `tests::boot_replaces_rom_resets_and_fetches_from_zero`
checks both profiles, replacement of a populated pipeline, ROM at zero and its
normal address, supervisor/masked-interrupt state, reset status, retained RAM,
actual first-instruction execution and refusals during held reset.

## `machine.run`

The loop and wiring below are **new project work**, not a sequence stated
by a corpus passage. The order makes accesses deterministic and advances
devices at every CPU-reported cycle, including internal cycles.

1. Sample CLIO's enabled pending request onto CPU IRQ before an instruction.
   FIQ is unconnected. The corpus does not establish the CLIO-to-CPU pin route
   or sampling phase; this boundary is a deliberate functional choice.
2. Execute one ARM60 instruction. Every fetch, read and write goes through
   `memory::Bus` with the original address, width and privilege. Bus faults
   reach the CPU's abort input. Aborted SWP write phases consume a cycle
   without another device access or abort-latch mutation. Byte read values
   are replicated across data lanes to bridge the two existing bus APIs.
3. Complete each access, then advance one board cycle. Internal CPU cycles
   use the same advancement. Wait states are zero: the existing bus has no
   timing/arbitration model. Read values therefore precede that cycle's
   timer/video events, while writes are visible to those events.
4. In each cycle, emit a due timer-source pulse, then a due video-count step,
   then a due literal-frame capture. Timer/video periods must be supplied
   with `set_timing`; defaults disable both sources. `enable_picture` instead
   selects the explicit nominal video approximation described below. A capture period is
   independent host configuration, not an asserted video field duration.
5. Repeat whole instructions until the cycle budget is reached or execution
   stops. The last instruction may exceed the budget. Preserve all excess
   cycles. Zero budget does nothing. Unsupported instructions/protocols stop
   subsequent CPU execution until reset; earlier effects are not rolled back.

Each due video period calls `advance_video(1)`: one H count at the same point
between timer pulses and frame capture. CLIO owns its counter limits and
restarts under *Opera Hardware Specification*, section 2.5, p.29. The existing
`VideoTiming` geometry fields remain accepted but do not set those limits.
CPU-to-H-clock conversion and board event ordering remain caller-supplied
project choices; a board clock specification and synchronized traces would
settle them. The call-site adaptation adds no clock or sync policy.

`Device::read` and `write` treat trace bytes as address-order bytes, grouping
aligned fours into one word transaction and using byte transactions for
remaining bytes. Each transaction advances one cycle. This avoids repeated
register side effects when reading a word. Accesses are privileged because
the trace format carries no mode; address-span overflow wraps at 32 bits.
`idle` advances chips without CPU instruction execution or a memory access.
These are project trace-adapter choices. The trait has no error result:
unsupported trace protocols panic rather than let placeholder zeros falsely
validate a capture. CPU execution instead returns a typed `Stop` condition.

Both profiles execute this identical loop, with identical RAM, registers,
interrupts, pixels and cycle counts. No optimization or higher-resolution
presentation is enabled. `Profile` permissions do not establish that any
particular machine operation is unobservable.

## Connections and limits

DRAM and VRAM use the fitted sizes supplied by `MemoryMap`; ROM uses its
documented aperture. `load_rom` replaces a prefix of that storage; reset overlays the same
aperture at the lower RAM addresses until a low-memory write removes it.
MADAM's functional cel adapter connects start/stop/pause/continue, the first-CCB
pointer, PIP ports, retained REGIS/PPMPC state and the existing raster/pixel/PPMP
modules to paired framebuffer words in fitted RAM. See [MADAM](madam.md#machine-register-and-framebuffer-wiring).
DMA timing/arbitration, fence/MMU and DIAG clocking remain unimplemented.

The CLIO semaphore window uses the existing DSP semaphore, including explicit
CPU ACK. DSP EI 16-bit writes select the low halfword. Packed writes select
low then high halves at adjacent ETI addresses, choosing the mirrored
`80–FF` half so FIFO writes reach `F0–FE`. Packing/address correspondence is
project wiring requiring CPU/DSP port traces. Other CLIO accesses retain its
existing behavior, including independent CLIO and DSP noise. No complete DSP
instruction/tick executor exists; DSP tick-reset writes are explicitly
unsupported, rather than being confused with a real reset.

`attach_scanout` takes an existing literal `Framebuffer`, one fitted-RAM byte
address per pixel, and a nonzero capture period. Both bytes of every pixel
must lie in one RAM window; malformed mappings are rejected without replacing
the old attachment. Capture reads those words after cycle events, preserving
every pixel bit and applying the CPU's selected endian interpretation. It
creates no CPU bus traffic or hardware DMA. This draws the supplied literal
frame, including pixels deposited by the cel adapter; capture does not infer
VRAM addressing, execute VDL commands, apply CLUTs, interpolate fields or
perform enhancement transforms.

SPORT's bus protocol, NVRAM/SlowBus devices, expansion/debug peripherals and
unimplemented MADAM registers stop execution when selected. Existing modules
still expose their standalone engines. Revision-specific board schematics,
VRAM/SVF and DSP port specifications, clock/reset documentation and timed
hardware captures would settle the missing integration. No retail boot or
hardware timing fidelity is claimed.

## Verification

The ledger names an independent exhaustive test of the five reset paths
and a standalone instruction-budget test; neither calls another core routine.
Composition regressions verify held bus/clock/capture suppression, release
status, limited-reset retention, CPU-issued commands and execution from ROM.
Existing regressions also dirty actual chips and verify reset preservation,
bus faults/CPU exceptions, byte lanes, suppressed writes, timer/video/capture
ordering, IRQ sampling, shared DSP ports and identical profile observations.
The harness also replays a synthetic read/write/idle sequence against actual
`Machine` instances under both profiles. These fixtures are not hardware
captures; ledger status remains `unit`, with no integration trace claimed.

## `machine.picture`

Authority: *Opera Hardware Addresses*, 1993-10-20, DMA stack map, printed/PDF
p.17, MCTL p.9 and section 2.4; *Opera Hardware Specification*, 1993-08-18,
sections 2.2–2.2.1, 2.5, 3.2.3–3.2.4, 3.5.3–3.5.4, 3.15.1–3.15.8,
3.18.1 and 4.0; US 5,502,462, columns 17–18, Table II and Figure 3.
The brief's CLIO-address claim and WO94/10644 display-list citation are
incorrect: MADAM owns these address registers; WO94/10644 is the raster
patent. [Ledger evidence and all choices](../ledger/machine.md#machine.picture).

`Machine::enable_picture()` connects the running machine's video DMA stack,
RAM VDL, existing OMA channels, unchanged `clio.scanout` and unchanged CLIO
colour translation. Software writes MADAM `0x584`, the next CLUT/list address,
and MCTL's CLUT enable. It never supplies host pixel addresses. `0x584` is
CLUT video DMA, **not PPMP**. The four mandatory VDL words supply control,
current/previous framebuffer pointers and the next link. Existing OMA
`ClutControl`, `ClutVideo` and `ClutMidLine` requests move actual VRAM words
and update the shared stack. Video/mid-line notifications update the paired
address registers at `0x590..0x59c`. Direct CPU writes to the video pointers
are also observed. The stack exposes bus bits 23..2; the scanout separately
retains the full VDL pointer's pixel-half selection.

Forced CLUT loads use odd line 5/even line 4. Even-field non-colour effects
wait one line; each near-end load first affects the next displayed line.
The nine-bit scanline wait schedules the next list; zero suspends linking
until the next field. Relative links use the colour-word base after all four
mandatory words (`base + 16` bytes). Palette/body transfers preserve the
actual CLUT/background contents and copy current colours to previous after
each line. Display selector `11` retains its prior setting. The patent's
ColrsOnly command suppresses following non-colour optional words in that
palette. The Opera/SDK blue-LSB mapping takes precedence over the patent's
differently ordered descriptions.

Scanout owns LRFORM order and 240/480 fetch recurrence. The join translates
its current PEN through CLIO and preserves scanout's `output_row`: upper
odd-field rows precede lower even-field rows in the host weave. A completed
picture has the VDL's decoded width and 480 rows. Each row must be
accounted for, with at least one active fetch. Disabled bands supply the
background or blanking colour from CLIO. The published RGB stays stable
while the next field is acquired. `Run::frames` counts completed lower
fields. A separate host counter can advance on either field.

`Machine::picture()` borrows the raw weave. `Runner::frame()` borrows
`Machine::presentation_picture()`, which can reconstruct recognised
shared 240-line layouts in both profiles. It remembers at most two line
address and display-control layouts observed on both parities with vertical
interpolation enabled. The same policy preserves internal CEL subrows in
Optimised and leaves distinct interlaced layouts and 480-line bands woven.
`Runner::advance()` still yields after a completed instruction.

The launcher selects Opera's documented big-endian strapping (section
2.3.0.0), rather than the generic ARM core's little-endian default, and opts
into a documented **clock approximation**. Section 2.2
supplies nominal V25M=24.5454 MHz, CPU=12.5 MHz and 1560 vicks per H.
An integer rational accumulator advances the actual CLIO counters and
supplies H sync at 1560. The nominal NTSC source schedules V sync after alternating 262 and 263
horizontal periods. CLIO accepts pulses in its sync window and reloads
VCNT to four. A pair of fields spans 525 lines. The model approximates
AMY's half-line phase at whole-line boundaries and omits GenLock, physical
synchronizers and arbitration. The boxed old
1592/1593 decodes are not treated as current silicon timing. Existing timer
configuration stays separate; this source replaces the legacy video-count
source while enabled. Accurate AMY timing/board traces would settle that
remaining integration. A clock alone cannot publish a frame.

Un-interpolated CLUT output, deterministic bypass zero-fill/replication,
CVBS transparency neighbour copying, and positional H/V interpolation via
`clio.interpolator` are supported. PAL, surprise-640, external SlipStream
transparent input, random bypass, non-null AMY setup and mixed
active widths refuse completion. Their specifications/input sources
would settle those omissions. No black fallback or approximate title RGB
is published. Physical 1 MiB crossings and invalid/non-VRAM sources are
host errors, not invented hardware aborts. The encoded optional-word length
is accepted because the document's “about 50” total-word warning supplies no
exact cutoff. Reset-stack values and display-latch power-up state are
unspecified: host storage starts zero, pointers require initialization,
stack storage is retained and partial/published frames are discarded on
reset. Existing scanout PFL/previous-half choices remain its documented
limitations. The ledger records these policies and evidence needed to
replace them.

Legacy `attach_scanout` still supports caller-address literal diagnostic
fixtures. It cannot supply the front-end RGB picture or complete an enabled
machine-picture acquisition. New independent tests use real registers,
VRAM, OMA and CLIO without CPU/raster/drive execution, checking links,
waits, field order, two pixel halves, 480 stepping and refused completion.
A Runner composition test executes a RAM branch and verifies a palette
background through actual counters and RGB completion under both profiles.
These are specification vectors, not demonstration-title captures.

## `machine.boot_title`

Authority: Brief 044; *Opera Hardware Specification*, 1993-08-18, sections
2.3.0.0, 2.3.1 and 6.0–6.2; SDK `hardware_addrs.h`; Panasonic FZ-1 Technical
Guide (US), sections 3-1-3 and 4-2–4-3-3. [Ledger evidence and limits](../ledger/machine.md#machine.boottitle).

`Runner::title_boot_report()` only reports opaque-run observations: executed
instructions, machine cycles, completed RGB acquisitions, mounted disc index,
terminal machine stop, and successful reads made through the mounted drive
medium. It neither recognizes ROM/disc contents nor infers a title entry
point. Medium-read totals exclude host CHD decoding performed while mounting;
they record only later `Drive::refill_from_medium` reads.

The 2026-11-22 Road Rash Original/Faster attempt ran 3,029,702 instructions
and 5,976,619 cycles, publishing one genuine 320×480 frame but recording zero
mounted-drive reads and no stop. The frame was the FZ-1 boot animation rather
than the title's start screen. This is a failed C5 gate, recorded in the
compatibility table, not evidence of title boot. C4's complete
drive/filesystem protocol and its title-entry evidence remain required before
rerunning the title gate.
