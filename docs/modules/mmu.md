<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Protection: fence, ABORT and PRIVINT

`crates/core/src/mmu.rs` implements three standalone protection routines.
Authority: The 3DO Company's *Opera Hardware Specification*, 1993-08-18,
sections 2.4–2.4.3, pp.25–28, and *Opera Hardware Addresses*, 1993-10-20,
section 2.1, pp.9–11,14–15. The PDFs in `corpus/hardware/` are authoritative
and were checked directly. No other emulator implementation was consulted.

## mmu.fence

`fence::Fence` decodes GREEN's MSYSBits VRAMSIZE and DRAMSIZE fields.
MCTL bit 16 (`FENCEEN`) enables both ordinary fencing and system-area
fencing. Bit 19 (`FENCOP`) selects the non-system layout for 5 MiB DRAM.
The caller supplies all 128 fence bits: reset does not change them.
For GREEN, zero means fenced. Only non-privileged CPU writes are blocked;
reads, privileged writes and hardware writes bypass the fence.

| RAM configuration | Bytes per fence bit | Usable bits in that RAM |
|---|---:|---:|
| VRAM 1 MiB | 16 KiB | 64 |
| VRAM 2 MiB | 32 KiB | 64 |
| DRAM 1/2/4/8 MiB | 16/32/64/128 KiB | 64 |
| DRAM 5 MiB, system option | 64 KiB above protected first MiB | 64 |
| DRAM 5 MiB, non-system option | 128 KiB | 40, lowest bits of DRAM half |
| DRAM 16 MiB, VRAM 1/2 MiB | 256 KiB | 60/56 |

The system MiB stays fenced even with all permission bits set. Clearing
FENCEEN disables that protection together with the ordinary fence.
`page` reports `Outside` beyond fitted/visible memory; physical-size
violations must be checked separately and are never treated as permission
to perform an access.

Inputs are a RAM selection and regional byte offset, not CPU addresses.
The missing `OCSPLAD.DOC` would settle detailed fence-to-address ordering.
The explicit host convention puts VRAM in bits 0–63 and DRAM in 64–127,
in increasing regional order, including the visible 16 MiB DRAM portion.
`set_bits` replaces this host map; it does not implement the shared CEL
FIFO's register protocol. Illegal size codes, the obsolete 1 MiB-only
system, and DRAM totals above 16 MiB return `None` at construction.

BLUE has opposite polarity and a separate page-size table on address p.15.
Its full bitmap is not established by that table; this GREEN model does
not silently apply its layout to BLUE, RED or BROWN. The detailed bitmap
and revision-specific decode evidence are needed to extend that scope.

## mmu.abort

`abort::AbortStatus::cycle` accepts one optional decoded generator per
MCLK and returns whether that cycle generates ABORT. The caller must
prevent the access and end the pulse at the current MCLK's end. A later
cycle without an event returns false even while status remains latched.
There is no multi-generator input or invented priority arbitration.

The eight generator classes are MMU/physical-address violations, video
DMA during the first three ROM-access bytes, ROM writes, CREADY timeout,
byte writes to MADAM/CLIO, SPORT while SC is enabled or scheduled to start,
unaligned CPU word accesses, and REGIS-shape/PIP accesses during CEL
processing. MMU subcases distinguish fences, user hardware access,
26-bit overflow, fitted-RAM-size violations and nonexistent hardware.
Producers supply these decoded conditions; no second bus decoder or
timer is introduced.

`read` returns one non-destructive status word; `clear` clears it entirely.
The address document supplies bit positions: ROMF 0, ROMW 1, CLIOT 2,
HARDU 3, FENCEV 5, R26E 7, SPSC 8, BITE 9, BADDEC 10, ARPS 11 and
BWACC 12. ROMF/CLIOT are used for the specification's ROM/video and
CREADY generators, respectively; their differently worded names merit a
revision-specific fault trace. GONE SYSRAM and unimplemented translator
bits are excluded. No status bit is identified for a fitted-RAM-size
violation: that event produces ABORT but deliberately contributes no
invented bit (`Generator::bit()` returns `None`). A complete register
specification or fault capture would settle that encoding.

Reset status is zero. Across separate cycles the model deliberately
accumulates bits with OR, matching the existing bus. The specification's
per-cause flip-flops support retention, but the address document also
calls AbortBits “write once”; the exact cross-cycle behavior needs a
multiple-fault trace. This choice is separate from the explicit
first-event-only rule for PRIVINT.

## mmu.privint

`privint::PrivintRegister` records a violation's address and source/cause.
The generators are SVF/DMA/REGIS above VRAMSIZE, DMA/REGIS outside
DRAMSIZE, and REGIS address-calculation overflow. The specification's
extracted “OMA” is DMA in the scanned register table.

`record` captures only the first event until `clear`. Later calls leave
both original fields intact, regardless of source. Its boolean reports
whether capture occurred; every bad event still requires preventing its
access and generating PRIVINT. `read` does not clear or rearm the latch.
The interface intentionally exposes semantic fields, not a guessed
packed register. Address/source bit positions, source priority when
events coincide, overflow-address representation and interrupt timing
are unspecified. Call order determines the first event, the supplied
address is preserved exactly, and initial state is deliberately empty.
Hardware captures or a complete revision-specific register/interrupt
specification would settle these choices. PrivBits at MADAM+0024 lists
cause flags, but does not define the address/source packing required by
section 2.4.2, nor separate DRAM violation flags.

## Existing bus and verification

`memory.rs` is unchanged. Its `Bus` already routes CPU accesses, prevents
six reachable fault classes, owns a partial AbortBits latch at MADAM+0020,
and implements CPU read/write clearing. These standalone components are
not wired into that latch or the CPU. Future integration must use a
single status owner and propagate clear commands; keeping two independent
latches would lose faults. Device/timing owners must supply concurrent
events, enforce rejected accesses and deliver ABORT/PRIVINT.

Shared flags retain their existing bit positions and chosen OR retention.
The specification additionally forbids unprivileged CPU access throughout
the upper 16 MiB, including ROM; the bus checks decoded peripheral/debug
devices and exempts ROM. The specification limits byte-write aborts to
MADAM/CLIO and expressly permits TRACE bytes; the bus checks every device
it classifies as hardware. The specification requires unaligned-word
aborts at any address and size checks inside the 48 MiB RAM range; the bus
checks alignment only after successful decode and deliberately leaves
unmapped addresses without an abort. Its SDK-fixed DRAM/VRAM map differs
from this routine's regional fence geometry. No bus behavior is changed
to resolve these differences here.

Tests assert documented GREEN page sizes and special layouts, fence
polarity and bypasses, disabled system protection, single-generator
cycles, word read/clear semantics, and first-event PRIVINT capture with
rearming. They run independently of the rest of the core:

```sh
rustc --edition 2021 --test crates/core/src/mmu.rs -o /tmp/mmu-tests
/tmp/mmu-tests
./check.sh
```

No translator is implemented: section 2.4.3 expressly excludes it from
first silicon. No CPU exception entry, electrical interrupt timing,
CREADY timer, SC scheduler, CEL engine or hardware trace validation is
claimed. Ledger status remains `unit`.
