<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Memory map and bus

`crates/core/src/memory.rs` implements `memory.map` and `memory.bus` from
The 3DO Company's *Opera Hardware Addresses*, 1993-10-20,
sections 1.0–2.4 and 3.0, and `corpus/sdk/hardware_addrs.h`.
The PDF at `corpus/hardware/opera_hardware_addresses_1993-10-20.pdf` is
the authority; the text extraction is a convenience. No other emulator
implementation was consulted.

## Address decode

The documented system range is **26 bits**, `00000000–03FFFFFF`.
Section 2.0's binary patterns have 26 positions, and MADAM's AbortBits
bit 7 records addresses outside that range (section 2.1, p.11).
This corrects the brief's 24-bit statement. High CPU address bits remain
visible to the bus and produce R26E; addresses never wrap into RAM.

| Selection | CPU address range | Evidence |
|---|---|---|
| DRAM | `00000000` + fitted size | SDK base; MADAM RAM sets, pp.8–10 |
| VRAM | `00200000` + fitted size | SDK base; mandatory/optional 1 MiB sets, pp.9–10 |
| ROM | `03000000–030FFFFF` | 20 free address positions, p.6 |
| SLOW0 / SlowBus | `03100000–0313FFFF` | Brooktree, p.21 |
| SLOW1 / NVRAM | `03140000–0317FFFF` | NVRAM, SDK and p.21 |
| SLOW2 / SlowBus | `03180000–031BFFFF` | Additional expansion, p.21 |
| SLOW3 / SlowBus | `031C0000–031FFFFF` | Unique ID, p.21 |
| SPORT / SVF | `03200000–032FFFFF` | 20 free positions, p.6; operations, p.21 |
| MADAM | `03300000–033FFFFF` | p.6, with `*A` subranges on p.20 |
| CLIO | `03400000–03403FFF` | A15:A14 = 00, p.22 |
| Other-1 | `03404000–03407FFF` | A15:A14 = 01, pp.6,22 |
| Other-2 | `03408000–0340BFFF` | A15:A14 = 10, pp.6,22 |
| UNCLE | `0340C000–0340FFFF` | A15:A14 = 11, pp.6,22,36 |
| TRACE | `03600000–036FFFFF` | Specific suggested decode, p.37 |
| SRAM | `03700000–0373FFFF` | Explicit 256 KiB fitted span, p.37 |
| LINK | `037FFF00–037FFFFF` | `37FFFXX` selection, p.37 |
| TRACEBIGRAM | `03800000–03FFFFFF` | 23 free positions, pp.6,37 |

`MemoryMap::windows()` exposes disjoint leaf selections. NVRAM occupies
one quarter of SlowBus; it does not overlap a second leaf. The other
three quarters share the SlowBus backend, keeping offsets relative to
`03100000`. `window(Device::SlowBus)` describes the complete 1 MiB parent.
Other device offsets are relative to their own bases. Hardware selectors
discard A1:A0 (`zz`, p.4); RAM/ROM byte offsets remain intact for storage.
Device-internal registers and additional board decoders belong to backends.

The RAM row on p.6 literally selects only 1 MiB, conflicting with the SDK's
VRAM base and the larger RAM sets described by MADAM. This implementation
chooses the SDK bases and explicit fitted sizes: DRAM 0/1/2 MiB, VRAM
1/2 MiB. Default: 2 MiB DRAM plus 1 MiB VRAM, deliberately chosen rather
than asserted as a machine identity. Larger DRAM placement is unresolved;
unsupported configurations panic instead of overlapping VRAM. RED/GREEN
permit empty and unequal DRAM sets; BLUE's equal-set rule is revision-specific.

Section 3.0's specific suggested layout refines p.6's 2 MiB TRACE umbrella.
SRAM has a 1 MiB selection but only 256 KiB explicitly fitted. The gap
`03740000–037FFEFF` deliberately has no modeled responder. No SRAM/ROM
mirrors are invented. ROM/TRACEBIGRAM fitted capacity and debug-board
presence are unspecified; all listed debug selections remain exposed.
Revision-specific RAM/debug decode specifications or address-line traces
would settle these choices.

## CPU access path

`Bus` returns an outcome and data, using a `Devices` backend for storage
and device registers. Every access is decoded independently. It checks
the following `*A` ranges before dispatch (pp.6,20,22,32):

| Range | Selection |
|---|---|
| `03300800–03300FFF` | MADAM unassigned |
| `03302000–033FFFFF` | End of MADAM |
| `03400C00–034016FF` | CLIO reserved |
| `03410000–034FFFFF` | Reserved CLIO area |
| `03500000–035FFFFF` | Reserved system area |

For the reserved CLIO area, p.22's explicit contiguous interval takes
precedence over p.6's ambiguous `nnn1` pattern. A later decode specification
or trace would settle that discrepancy. The raw map exposes device
apertures; the bus applies these abort overlays.

MADAM's AbortBits at `03300020` starts at zero, reports detected faults on
CPU reads, and clears on successful CPU writes (p.11). Reads preserve it.
The bus records ROMW (bit 1), HARDU (3), R26E (7), BITE (9), BADDEC (10),
and BWACC (12). Faults stop access before backend effects.

When conditions coincide, priority is deliberately: out of range, `*A`,
unmapped, ROM write, user hardware access, byte hardware write, unaligned
word access. Faults accumulate with sticky OR until a write clears the
whole word, regardless of write data. The document does not explain
AbortBits' “write once” qualification, multi-fault priority, or first-fault
versus cumulative capture. Repeated-fault/write traces would settle them.

SlowBus and NVRAM use word transactions with only the low eight data bits
usable (p.21). Read/write data is masked accordingly; undefined upper read
bits are zero (p.4). Four-byte spacing yields 64 KiB actual data per 256 KiB
selection. Backend callbacks receive access width and byte offsets;
normal memory byte values occupy the low eight bits, with storage endian
conversion delegated to the backend.

Unlisted addresses deliberately return `Unmapped`: reads yield zero,
writes have no effect, and no abort is invented. The full-data-driving
rule specifies undefined bits when a source responds; it does not settle
cycles without a responder. Zero/open-bus/timeout behavior needs a trace.
Zero data returned for writes and aborts is an API placeholder.

The HARDU/BITE definition of “hardware” is not bounded in the document.
This model includes all peripheral/debug selections, including debug RAM,
and excludes CPU DRAM, VRAM and ROM. Unaligned words fault in any selected
window. Byte hardware reads are unspecified: the deliberate choice is to
forward their width at the aligned selector and retain the low byte.
Privilege/width/alignment traces would settle those choices.

## Verification and limits

The ledger names `map::an_address_resolves_to_the_device_that_answers_it`
and `bus::an_unmapped_access_aborts`. Companion tests check SDK constants,
literal decode endpoints, disjoint leaves, unsupported fitted sizes,
26-bit overflow, all modeled abort flags, CPU clear/readback, RAM byte
dispatch, and SlowBus data width. Tests compile directly from this file
without other core devices:

```sh
CARGO_MANIFEST_DIR="$PWD/crates/core" rustc --edition 2021 --test crates/core/src/memory.rs -o /tmp/memory-tests
/tmp/memory-tests
./check.sh
```

This is a functional access path. Decoding every transaction preserves
`*A` detection across p.4's 64-word hardware page boundaries. Burst
sequencing, SLTIME delays, timeout/ROM-failure signals, fences/MMU and
concurrent SPORT/SC/REGIS conditions require device/timing state and remain
outside this module. Device-internal register masks, storage capacities
and effects belong to backends. No hardware timing or trace validation is
claimed; detailed choices and evidence needed to settle them are recorded
in both `spec/ledger.toml` rows.
