<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# SlowBus and NVRAM

Authority: The 3DO Company's *Opera Hardware Addresses* (1993-10-20),
section 2.2 "SlowBus" (pp.19-21); Panasonic *FZ-1 Technical Guide (US)*,
sections 3-1-1 and 3-1-4 (pp.3-1, 3-3/3-4); *Opera Hardware Specification*
(1993-08-18), section 2.8.2 "NVRAM (SlowBus)" (p.31).

## Device windows

The memory map routes the 1 MiB SlowBus aperture (`0x03100000–0x031FFFFF`) as
four quarter-megabyte selections, with `SLOW1` (`0x03140000–0x0317FFFF`)
exposed as `Device::Nvram` and `SLOW0`, `SLOW2` and `SLOW3` sharing
`Device::SlowBus` at offsets relative to `0x03100000`:

| Window | Address range | Device | Capacity |
|---|---|---|---|
| SLOW0 | `0x03100000–0x0313FFFF` | Brooktree colour encoder | 64 Ki × 8-bit |
| SLOW1 | `0x03140000–0x0317FFFF` | Battery-backed NVRAM (SRAM) | 32 Ki × 8-bit |
| SLOW2 | `0x03180000–0x031BFFFF` | Additional expansion (UART, TOD, front panel, remote) | 64 Ki × 8-bit |
| SLOW3 | `0x031C0000–0x031FFFFF` | Unique ID device | 64 Ki × 8-bit |

Only the low eight bits of each 32-bit word access carry data; A1:A0 (`zz`)
do not reach the decoders, and upper bits read as zero.

## Limits

The corpus names the windows, data widths, and SLOW2 sub-ranges, but gives no
register semantics for the colour encoder, expansion peripherals, or unique ID
device. `crates/core/src/slowbus.rs` models each window as a factual 8-bit store
without inventing device registers or reset contents. For NVRAM (`SLOW1`), the
fitted 32 KiB SRAM occupies the first 32,768 word slots (CPU offsets
`0x00000–0x1FFFC`); accesses beyond 32 KiB read zero and leave the store
unchanged. NVRAM contents persist across machine resets.
