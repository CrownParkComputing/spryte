# Introduction

This is a 3DO Interactive Multiplayer emulator written from published
specifications only.

The 3DO Interactive Multiplayer is the console built around three custom
chips — the ARM60 CPU, the CLIO system controller, and the MADAM coprocessor
with its DSPP companion — and a display list processor that feeds it. Their
behaviour is described in a set of patents The 3DO Company published, in the
SDK that shipped to developers, and in ARM's own architecture documentation.
That is the corpus this project works from. No real hardware has been
measured.

## How to read this book

- **[Clean room](clean-room.md)** — the rules, the corpus, and how a routine
  is handed to an implementer.
- **[How this core was built](journey.md)** — the journey to
  the two products, in the order it happened, and how each step is checked.
- **[How a routine is derived](derivation.md)** — the ladder every routine
  climbs, and two of them followed from the passage to the test.
- **[How close to a real 3DO](timing.md)** — which timings follow the
  documents, where the documents run out, and the known differences.
- **[Current retail results](state-of-the-machine.md)** covers the tested movies, audio delivery, controller input and remaining picture faults.
- **[The ledger](ledger.md)** — every routine, where its behaviour comes from,
  and what evidence exists for it.
- **[Modules](modules/clio.md)** — one page per chip, with what the corpus
  says about it and where the work stands.
- **[Golden traces](hardware/traces.md)** — how hardware behaviour is
  captured and replayed as tests.

## The rules, in short

1. Only the corpus: the patents, the SDK and ARM's documentation. Hardware
   measurements would count too; none exist yet.
2. The implementer of a routine has not read an implementation of it.
3. Every routine is tested against the passage it cites. Measurement on
   hardware is the next stage and has not been reached.
4. The ledger is checked by CI, not by memory.
5. The licence is in `LICENSE`; the ledger records each routine's
   licence.
