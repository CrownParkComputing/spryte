<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# PBUS

The player bus concatenates device shift registers into one serial input
stream. `crates/core/src/pbus.rs` implements [pbus.pad](../ledger/pbus.md).

The production `ControlPad` is specified separately by Opera Hardware
Specification §§3.19.3,3.19.5–3.19.6, pp.98–99. Its sixteen bits are
`1,0,0,Down,Up,Right,Left,A,B,C,S,X,RS,LS,0,0`; pressed buttons are one.
The GUI uses this packet and appends the all-one no-device byte. C, Play,
Stop and both shoulders remain separate. The older `Pad` below remains the
earlier patent's joystick, not the production controller.

Brief 070 also fixes snapshot ownership: GUI reports are no longer replaced
by the runner's legacy report at each advance. Each player-bus transfer
shifts a fresh copy of the latest host snapshot, so a held button persists
across fields without another host update. The existing shifter pipeline,
word counts and interrupts are unchanged.

## What the corpus says

Authority: [WO 94/10636, “Player Bus Apparatus and Method”](../../corpus/patents/wo09410636a1_-_player_bus_apparatus_and_method.pdf),
Detailed Description, printed pp.17–24 (PDF pp.19–26), Fig.4.

The basic joystick sends eight inverted digital inputs: down, up, right,
left, switch-2, switch-1, fire-2, fire-1 (p.22). Bit zero is transmitted
first (p.18). `Pad` uses true for pressed buttons; `Stick` represents the
nine directional positions and the special escape sequence `1100` in
wire order (p.23). The first four transmitted bits also identify the
device; this patent specifies chain position rather than an addressed poll.

Other prefixes are `0001` for glasses, `0010` for a gun, wheel, mouse or
keyboard, and `0011` for expansion devices. `Report::extension` preserves
the raw fifth escape bit and opaque payload. At least eight total bits
are required per device (p.21). Further identification, payload lengths,
escape polarity and a pad expansion field are not specified.

`Chain::load` snapshots reports nearest the host first. `shift` emits their
continuous bit stream without alignment between devices, followed by
zeros. The described field carries 448 bits: two clocks per scan line,
with the first sixteen of 240 lines reserved for synchronization (p.17).
The chain accepts 56 basic pads and rejects reports beyond that field budget.

## Electrical arrangement and timing

The nine signals comprise four analog audio/audio-ground lines, serial
input, serial output, PBClk, supply and digital ground (p.14). Devices
forward signals downstream while their input shift registers form the
return chain (Fig.4, pp.23–24). Data latches on PBClk's positive edge and
shifts on its falling edge. The long clock stays high on lines 1–8 and
low on lines 9–16; reports load at the line 8/9 transition and serial
transfer starts on line 17 (p.17).

This module exposes logical load/shift operations. The caller schedules
them; clock waveforms, electrical loads, analog audio, DMA and device
output commands are outside its scope.

## Choices and verification

The patent specifies trailing nulls/end-of-input but does not settle the
open-chain electrical idle level or reads beyond a field. Both return
zero here. Over-capacity chains and incomplete extension reports return
errors. Complete peripheral specifications or hardware captures would
settle extension formats, escape polarity and disconnected/overlong-chain
behaviour. No analog axes or additional pad buttons are invented.

`pad::reports_are_inverted_lsb_first_and_chained` asserts each directional
and button bit, extension prefixes, unaligned concatenation, snapshot
loading, trailing zeros and the 448-bit limit. It imports only this module.
