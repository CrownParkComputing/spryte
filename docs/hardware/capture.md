# Capturing a trace

> **The machine is too old to probe reliably**, so these captures will be
> rare. The oracle for a routine's behaviour is the documentation of the
> hardware; a capture from the machine corroborates it, and the library
> running correctly demonstrates it.

The FZ-1 is the oracle. This page is the procedure for getting a measurement
off it and into `crates/trace/`.

There are two tiers, and they answer different questions.

## Tier 1 — what the hardware returns

Use the machine itself to ask the question. A program on a flash cartridge
can read and write any register, and the FZ-1 can show the answer on the
television.

1. Write the program: perform the operation, read the value back, and draw
   it — as hex, as large as the screen allows — using the FZ-1's own font.
   Nothing about the answer passes through a PC.
2. Run it on the real machine, with the real television.
3. Photograph the screen. A frame-grabber card is better than a phone, but
   a photograph of a CRT is enough to read a hex value.
4. Transcribe it into a trace file, and say how it was captured in the
   `source` line.

What this settles: register values, reset behaviour, what an unmapped read
returns, the CLIO revision the machine carries, the power-on state of a
register. It is the tier that most of the ledger's open questions need.

## Tier 2 — when it happens

Use a bus analyser on the CPU bus. The corpus documents the bus: the address
lines, the A15:A14 decode that distinguishes CLIO from everything else, and
the cycle the 3DO runs at.

What this settles: cycle counts, the order of accesses, when an interrupt is
raised, how long a DMA transfer takes. This is the tier the ARM60's timing
routine and the optimised profile's claims need — the optimised profile has
to be faster than the hardware without changing anything observable, and
"observable" includes the timing a program can measure.

## Transcribing

A trace file is text (see [golden traces](traces.md)). Rules:

- **The address and the value are copied by hand, so write them twice.**
  Two independent readings of the photograph, compared.
- **The `source` line says what was done, not what was hoped.** "Photograph
  of the FZ-1's screen, cartridge program `revtest`, 2026-11-21" is
  evidence. "CLIO REV" is a claim.
- **A trace that shows nothing is still a trace.** If the hardware returned
  zero, that is what goes in the file, with a note that says so.
- **Do not tidy the value.** A capture that reads 0x1234 and is written down
  as 0x1234 is the whole point.

## What to capture first

The ledger's open questions, in the order they unblock the most:

| Question | Tier | Which routine |
|---|---|---|
| Which CLIO revision does the machine carry? | 1 | `clio.register_map` — CLIOREV is a parameter until this is known |
| Does a read of an unmapped offset return zero? | 1 | `clio.register_map` |
| After a reset, does the interrupt *enable* register read all ones, or zero? | 1 | `clio.reset` — the model flips depending on the answer |
| Does a reset clear the timers' counters, or only their control bits? | 1 | `clio.reset` |
| What is PONBIT/RODBIT after a real reset? | 1 | `clio.reset` |
| What does the DSPP return for a read of a channel the CPU has written? | 1 | `dsp.fifo_cpu_word` — the contested behaviour |
| Does the DSPP's noise register differ from the CLIO's DSPP-window one? | 1 | `dsp.noise`, `clio.noise` — the project gives them separate state; hardware may say otherwise |
| How many cycles does a CLIO register access take? | 2 | `arm60.timing` |

## A note on the machine

The FZ-1 is a real machine with real hardware in it: a 12.5 MHz ARM60, a
MADAM, a CLIO and a DSPP, and a television attached. Capturing from it is
work — a cartridge has to be built and flashed, a photograph has to be
read. It is also the only thing in this project that cannot be argued with,
which is why the traces are the evidence and the specification is only the
authority for what the trace shows.
