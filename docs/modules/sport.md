<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# SPORT — the SVF window

Authority: The 3DO Company's *Opera Hardware Addresses* (1993-10-20),
sections 1.0 (p.4), 2.0 (p.6), 2.1 (p.11) and 2.3 "SVF" (p.21),
`corpus/hardware/opera_hardware_addresses_1993-10-20.pdf`; SDK base address
from `corpus/sdk/hardware_addrs.h`, `SPORT_ADDR = 0x03200000`.

The PDF places both the SVF decode and its shutdown note on printed page 21.
Its contents page points to page 19; the brief repeats that stale reference.

## `sport.transfer`

The memory map names this device `Device::Sport`. It selects the SVF window
at `0x03200000–0x032FFFFF` and supplies a byte offset. `sport::decode` takes
that offset; callers must route a CPU address through the memory map first.

Section 2.3 gives `11 0010 0000 FFF0 SAAA AAAA AAzz`. F is bits 15:13,
S is bit 11, and A is bits 10:2. A is the page number; each page has 512
word addresses. F values 000, 001, 010 and 011 select the read/write SPORT
transfer, colour-register write, flash write and CAS before RAS refresh/reset
(CBR), respectively. The nine A bits are insignificant for the colour
register, so its decoded page is zero. The bottom two address bits do not
reach the decoder (section 1.0).

`sport::transfer` applies the documented data mask to one caller-supplied
32-bit source/destination pair. Each one-bit permits that bit to transfer;
zero-bits preserve destination bits. A zero source bit clears an enabled
destination bit. The same primitive serves either direction when the caller
supplies the operands. It does not select a serial buffer or VRAM address.

The corpus is thin: this page does not specify the read/write handshake,
source/destination mapping, serial-buffer contents or reset state, CPU
readback, read-cycle mask source, transfer granularity, page sequencing or
timing. Colour, flash and CBR are decoded without inventing their execution.
Offsets with fixed bits set, F values 100–111 and the remaining window have
no documented semantics: `decode` returns `None`, without asserting a
hardware abort or mirroring a known selection. An SVF/VRAM controller
specification and hardware traces of these accesses would settle those gaps.

Test: `crates/core/src/sport.rs::transfer::decodes_functions_and_masks_enabled_bits`.
It checks the four printed selections, both sets, page bits, colour's
insignificant address bits, and enabled/disabled mask effects. A further
test covers `zz` and the deliberate rejection of undocumented selections.

## `sport.shutdown`

Section 2.3 warns that an SC shutdown process must be followed to prevent an
erroneous ABORT of the SPORT transfer function. Section 2.1 names AbortBits
bit 8, SPSC, "SPORT while SC". Neither passage supplies that process.

`sport::check_shutdown` checks an explicit caller-supplied completion
condition. Until completion is confirmed, `transfer` returns
`Abort::SportWhileSc` (bit 8) and leaves the destination untouched. This
deterministic rejection, including a zero-mask access, is a conservative
model choice: the warning does not establish exactly when a premature
transfer fails or whether hardware has partial effects. Confirmation allows
the mask operation; it does not execute a shutdown sequence. There is no
assumed initial SC state, register-write shortcut or guessed delay.

The exact SC controls, shutdown order, completion indication, restart/reset
rules, abort timing and partial-transfer behaviour remain unspecified.
SC shutdown documentation and hardware traces with transfers before,
during and after shutdown would settle them. This module reports a fault;
it does not wire it into the bus's MADAM AbortBits register or CPU exceptions.
That requires later device integration and evidence for the fault handshake.

Test: `crates/core/src/sport.rs::shutdown::requires_sc_shutdown_before_transfer`.
It checks the documented prerequisite and SPSC bit, then the explicit model
policy of preserving the destination on rejection. All SPORT tests compile
with `rustc --edition=2021 --test crates/core/src/sport.rs`, independently
of the rest of the core.

## `sport.cbr`

Section 3.1.1 of the *Opera Hardware Specification* (pp.32–33) lists five
features the VRAM supports through the SVF window, and the fifth is the
"CAS before RAS feature reset". It explains why the cycle exists at all: the
part "will remain in that mode forever unless reset", the CBRFR cycle is
"otherwise useless" but clears the mode "under CPU control", and the
software is required to issue the command at VRAM initialisation. Section
6.1.2 step 7 (p.113) repeats it in the power-on reset process: "Perform the
special function reset (CBR) to both banks of VRAM".

The addresses document gives the pattern: `x'3206xxx' 1100100000 0110 SAAA
AAAA AAzz`, where `S` selects the set and `A` is the nine-bit page address.

`sport::cbr` clears the CAS-before-RAS mode of the selected set and does
nothing else. The written word is not a mask — the corpus describes data
bits as masks for the write *transfer* mode, and the CBR cycle carries no
data — so it is ignored. The page address travels with the selection
without selecting anything the corpus names: the mode is a latch of the
part, not of a page.

Section 3.1.1 activates the modes by "performing an access" in the SVF
range, not by writing, so the reset is performed on a read and on a write.
No read data is documented for the function, so a read returns zero.

The mode latch lives in `sport::VramModes`, one `VramSet` per set. The
corpus does not state the part's power-on mode; because the command is
required at initialisation and again after power-on, the model starts each
set latched, so the required command has an effect to observe and the two
sets can be told apart. The corpus documents no readback of the mode, so
none is provided, and no timing, counter or data result is invented.

In the machine, `Device::Sport` accesses are decoded on the way in. A CBR
selection performs the reset and completes; the page read/write transfer
(`0x0000..0x07FF` without CBR), colour register (`0x2000`), and flash write
(`0x4000`) selections execute against the active VRAM arrays, while any
undocumented selection is refused and stops the machine as `UnsupportedAccess`.
A full reset returns both sets to the power-on state, because the reset process
repeats the command to both banks; DR, SR and DIP preserve unrelated chip state
and leave it alone.

Brief 053 measures the ROM's writes of zero to `03206000` and `03206800`:
`Chips::write` → `Chips::sport_access` → `sport::cbr`, exactly two calls,
sets 0 and 1. The run reaches diagnostic publication (`RomFail`, failures
`08`, passed `17`, phase 6), 13,968,277 instructions and 22,598,241 cycles.
`sport.cbr` is `integrated`; no latch readback or physical refresh timing
is inferred. [Exact commands, logs and caller paths](../brief-053.md).

Tests:
- `crates/core/src/sport.rs::cbr::clears_the_selected_set_and_reaches_both`
  checks that the selection carries the set and the nine-bit page address, that
  a CBR clears the named set and leaves the other latched, that the page field
  names no set of its own, and that the latch returns to the power-on state on
  reset.
- `crates/core/src/sport.rs::svf_pages::page_transfer_colour_and_flash_follow_vram_masks`
  checks page read/write transfers, bit-masked flash writes, and full-page
  colour fills across the VRAM page geometry.
- `crates/core/src/machine.rs` route tests verify CBR, SVF page transfers,
  colour fills, flash writes, and refusal of undocumented selections (`0x0320_1000`).
