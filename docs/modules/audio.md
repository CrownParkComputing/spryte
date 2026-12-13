<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Audio

`crates/core/src/audio.rs` models the sampled-audio services described in
*Opera Hardware Specification*, 18 August 1993, sections 3.13.1 and 3.13.3,
printed/PDF pages 73-75. The PDF was checked directly. Section 3.13.3 calls
these system DSPP software functions, replaceable by programmers; this module
does not turn them into fixed hardware registers.

## `audio.clock`

`clock::Clock::advance(ticks)` counts one sample boundary per 568 M25M ticks,
retaining the remainder across calls. Section 2.2 (pp.15-16) specifies the
current system tick as 25.000 MHz, 40 ns, and names its divide-by-568 audio
option 44NTGKHz. Section 3.13.1 (pp.73-74) quotes 44.100 kHz and 22.675 µs.
These values disagree: the explicit tick and divider give approximately
44,014.0845 Hz and exactly 22.720 µs. `RATE_HZ` and `PERIOD_NS` use the
explicit tick and divider; `QUOTED_RATE_HZ` and `QUOTED_PERIOD_US` preserve
the document's other numbers. The brief inherits the same disagreement.
The FZ-1 Technical Guide §3-1-8 identifies the separate 16.9344 MHz
X200 crystal used by the board's DAC and CLIO. The machine derives the
serializer's stereo word period from both AUDOUT dividers (Hardware
Addresses p.22). At the retail setting 0xC0050F0F the DAC latches and
AUDLOCK-restores the DSP every 384 crystal cycles. The SDL stream and WAV
capture sample the held DAC output at 44,100 Hz. WRDSTRT selects the
serial bit offset within a word.

Initial phase is deliberately zero, with the first boundary after 568 ticks.
The API returns a count, without allocating output or driving the DSPP. A
caller renders and mixes once per boundary and must split advancement at
intervening source/control changes. Reset phase, event ordering and actual
board clock selection require timing documentation or captures. External
filter clocks, AUDLOCK and DSPP restart timing are outside this model;
§3.13.1 explicitly leaves the programmable down-counter expiry edge unclear.

## `audio.channels`

`channels::Channels` contains exactly twelve independent `Channel` values.
`channels::render` produces one mono value for each channel per sample
boundary, regardless of source rate. A channel owns caller-decoded samples
and linearly interpolates adjacent values at its current source position.
`Channel::new(samples, stored_rate_hz, pitch)` uses
`source_step = stored_rate_hz / clock::RATE_HZ * pitch`; pitch 1 preserves
the stored playback speed. Steps below one insert intermediate values;
steps above one pass over source values. Output timing stays constant.

Section 3.13.3 (pp.74-75) states an interpolation order limit of 40, skipping
one source sample per output period, and a stored-rate floor of 44NTGKHz/10.
It does not define the relationship mathematically. This implementation
deliberately interprets order 40 as up to forty output intervals per source
interval and skipping one as advancing at most two source intervals per
output. Thus source step must be in [1/40, 2]. This is linear interpolation,
not a forty-tap polynomial. The stored-rate floor is checked separately;
pitch can reduce the effective advance below 1/10. DSPP playback documents
or rate/phase traces at these boundaries would settle the interpretation.

Host samples are finite normalized `f64` values in [-1, 1]; interpolation
and position use `f64`, without guessed DSPP rounding or a fixed-point
format. Playback begins at source position zero. Empty clips emit zero,
and completed clips hold their final decoded sample indefinitely. Section
3.13.4 retains the final FIFO word when a nonlooping transfer ends, but
does not fully define decoded clip endings. These are deliberate host
policies. Looping, decoding, reset phase, arithmetic precision and clip-end
behavior require the system DSPP program or corresponding traces. Invalid
samples/rates/pitch return host errors, without claiming hardware faults.

Section 3.13.4 (p.75) puts data FIFOs in CLIO and DMA addresses in MADAM's
DMA stack. It lists twelve RAM-to-DSPP audio channels, one additional
RAM-to-DSPP channel and four DSPP-to-RAM channels for reverberation, with
eight sixteen-bit words per audio FIFO. These are not extra playback
channels. Host sample vectors here are not hardware FIFOs, and no FIFO or
DMA state is duplicated. The machine connects request-driven FIFO DMA, including both halfwords of
each RAM word and the four output FIFOs, under `dsp.fifo_dma` (Brief 059).
DSP instruction and input-port components remain in `dsp`.

## `audio.mix`

`mix::Volume::new(left, right)` accepts the two gains already calculated
by CPU software. No pan parameter or pan law is invented. `mix::mix` applies
each channel's independent gains and sums the twelve stereo contributions.
Its callback performs any remaining caller-defined manipulations; the
function multiplies that result by the independent master left/right gains
last, as §3.13.3 (p.74) requires. Pass `|stereo| stereo` when there are no
remaining effects. The callback is not a reverb or 3D algorithm.

Deliberate host conventions: gains are finite `f64` values in [0, 1], zero
mutes, one is unity, all gains are explicitly supplied, and summation runs
in channel-index order. No intermediate or final clipping, quantization,
overflow emulation or DAC-word conversion is supplied; output may exceed
[-1, 1]. Callers supply finite sample/effect values. The passage supplies
no gain encoding/range, defaults or bit-exact arithmetic. System DSPP code,
gain/output documentation and arithmetic traces would settle those choices.
Invalid gain construction returns a host error.

## Verification and scope

Three ledger-named unit tests check the divider and retained phase, twelve
channels with interpolation on both sides of unity and the stated limits,
independent channel gains, and master gain after a distinguishable effect.
They also check the deliberate host validation and empty/end policies.
They compile independently with
`rustc --edition=2021 --test crates/core/src/audio.rs`.

No machine scheduler, DSPP execution, DMA/FIFO transport, reverb algorithm,
3D imaging, expansion audio, decompression, serial output or DAC is added.
Several are documented capabilities; their omission is scope, not evidence
that hardware lacks them. This is unit evidence, without hardware traces
or whole-machine integration.

Ledger: [audio.clock, audio.channels, audio.mix](../ledger/audio.md).
