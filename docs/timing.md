# How close to a real 3DO

The aim is a machine that behaves as the published documents say the
3DO Interactive Multiplayer behaves: not faster where a real console would
be slow, and not smoother. Where a document gives a number, the core uses
that number. Where the documents are silent or approximate, this page says
so.

Nothing here was compared against a console. The project has no hardware
traces of its own; the authorities are the documents in the corpus.

## What follows the documents

Everything is counted in 25 MHz system ticks. The board advances one
12.5 MHz CPU cycle, two ticks, at a time.

- **CPU bus cycles** — Sequential RAM 2 ticks, non-sequential 5 (3 when short), internal 2, ROM 35, CLIO registers 5 or 3, MADAM registers 5 or 2, SlowBus 7 or 13. (Hardware Specification, section 2.2.1)
- **Page breaks** — 3 more ticks for a sequential access at a 64-word boundary, or after another requester has had the bus. (sections 2.2.4, 3.18)
- **Cel engine** — The CPU gets no cycles while a cel list renders: 44 ticks per cel control block and about 9 million rendered pixels a second. (section 3.5)
- **Cel engine and interrupts** — An interrupt pauses the engine at the end of a cel; the program continues the list. (sections 3.5, 3.6.4)
- **Cel engine addresses** — Word addresses only; the low two bits do not exist. (section 3.18)
- **Memory refresh** — A 20-tick burst each scan line, requested at horizontal count 640. (sections 3.20, 3.21)
- **Video transfers** — 18 ticks at the start of each displayed line, 25 when a colour table is loaded with it. (section 3.21)
- **Colour table loads** — Made at the end of the named line, so they affect the next. (section 3.15.6)
- **DMA** — Bursts of up to three words, 5 or 7 ticks for the first and 2 for each further word, at least 14 ticks apart; control-pad exchanges 12 ticks a word. (sections 3.18, 3.21)
- **Timers** — 64-tick unit; a loaded N counts N+1 pulses; zero is ordinary; a timer that underflows without reload rests at -1 with its enable cleared. (section 3.12)
- **Vertical interrupts** — Raised at horizontal count 4 of the chosen line. (section 3.11)
- **Video counters** — 1560 counts a line at 24.5454 MHz; displayed lines 22 to 261. (sections 2.5, 3.2)
- **DSP** — An instruction takes a tick for each program word and each further register operand, and one more for each indirection; a 568-tick frame, restarted by its own counter or by the 44.1 kHz audio clock as AUDLOCK selects. (WO 94/16383)

Where a document names a thing without saying how it behaves, the core
takes a stated reading.

The ledger entries behind these are `machine.bus_timing`,
`machine.cel_bus_hold`, `machine.cel_interrupt_pause`, `dsp.tick_timing`,
`clio.timers` and `clio.video_counters`.

## What it means in play

Output is always 60 fields a second. How often a game draws a new picture
is up to the game, and a real 3DO was often slow: with the timing above a
Road Rash race draws roughly 14 to 20 new pictures a second. An earlier
core that charged no bus time drew about 45. The lower figure is the
documented machine, not a fault.

## Overclock

Settings, System has an Overclock switch. It is off unless chosen, and
with it on the machine is no longer the documented one: no document
describes a faster 3DO.

- **Free bus** — The time the cel engine, refresh, video and DMA hold the bus is not charged to the CPU. Its own bus cycles keep their documented lengths.
- **Full** — As Free bus, and every CPU bus cycle is the two-tick cycle.

The rest of the board keeps its clocks: fields, timers, the DSP and sound
run at their documented rates. Only how much work the CPU does in a field
changes, so a game draws more often and plays at the same speed.

A game that limits its own drawing keeps its limit. Overclock also costs
the host: the CPU does more work in every field, and a host that cannot
keep up shows it as judder.

Measured on a headless Road Rash race on the development machine, counting
fields whose picture differs from the one before, with host speed as a
multiple of real time during the race:

| Setting | New pictures a second | Host speed |
|---|---|---|
| Off | 16 to 19 | about 1.5 |
| Free bus | 22 to 29 | about 1.15 |
| Full | 30, the game's own limit | about 1.0 |

At 1.0 there is no margin, and Full judders on that machine; Free bus has
little to spare. No other
title has been measured.

## Where the documents run out

- **Cel pixel rate** — The only figure is "approximately 9 million rendered pixels per second". No per-pixel time by cel type is given, and this figure decides game frame rates more than any other.
- **Maths engine** — The 4x1, 1x1, CCoB conversion and divide commands are named without their word layout; not implemented. The 3x3, 3x3 with divide and 4x4 commands complete at once, since no tick count is given.
- **MARIA cels** — Painted by a simplified rule; the patent's decision table is not transcribed.
- **Watchdog** — Its time-out is set by a resistor and capacitor on the board. No document says whether the FZ-1 fits them, so it is not modelled.
- **DSP audio output status (0EBh)** — The patent names its flags but not their bit positions; not modelled.
- **Mid-line video requests** — Said to be made for every display-list transfer; no time is given beyond the 25-tick colour table figure.
- **Draft specification** — The hardware specification is a pre-production draft with unfinished sections; a shipped console may differ.

## Known differences

- **CD drive** — Deliberately faster. Data is delivered as soon as it is asked for; the drive's 150/300 KB/s rate and its access times are not imposed.
- **Fields** — Whole 262 and 263-line fields alternate where the document has half lines; the average rate is right.
- **Tick granularity** — The board steps two ticks at a time, so an event can land one tick early or late.
- **DSP pipeline** — An instruction's reads and writes all happen on its first tick; the overlapping fetch, load and compute stages are not simulated tick by tick.
- **Timer stack** — All sixteen timers are processed at one instant rather than one every four ticks.
- **Readings** — Where a sentence allows two readings (the Slack counter's period, the second-priority interrupt bit) the core takes one and the ledger records which.
