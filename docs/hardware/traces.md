# Golden traces

A routine that changes what the hardware returns is only finished when real
hardware has been asked the same question and the answer kept. That answer
is a **golden trace**: a text file of operations and the values that came
back, captured from a Panasonic FZ-1, committed under `crates/trace/`, and
replayed by `crates/harness` as an integration test.

## The format

One directive per line. Blank lines and `#` comments are ignored.

```
# a comment
device  Panasonic FZ-1
name    clio.reset
captured 2026-11-21T10:00:00Z
source  probe at 0x00c00000 with a bus analyser on the CLIO bus
op w 0x00c00000 4 deadbeef
op r 0x00c00000 4 00000000
op i 64
```

| Directive | Meaning |
|---|---|
| `device` | what the trace was captured from |
| `name` | the routine the trace exercises; matches a ledger id |
| `captured` | when it was captured |
| `source` | how — the rig, the probe, the bus |
| `op w <addr> <len> <hex>` | a write of `len` bytes at `addr` |
| `op r <addr> <len> <hex>` | a read of `len` bytes at `addr`, and the value that came back |
| `op i <cycles>` | let the hardware run for `cycles` cycles |

Addresses are hexadecimal with a `0x` prefix. The byte count must match the
length of the value.

## Capturing one

1. Put the machine in the state the trace is about: power-on reset, or a
   documented sequence of writes.
2. Perform the operation, reading the bus.
3. Record what came back, with the timing if the routine is about timing
   (`op i` between operations lets timers and counters advance).
4. Write the header honestly: what the machine is, when, and how it was
   captured. A trace without a `source` line is not evidence.

## Replaying one

`crates/harness` implements `replay()`, which walks the operations and
compares every read against the value the hardware gave. The first
mismatch is returned as a `Divergence` with the operation index, the
address, the expected value and what the implementation produced.

A routine's ledger row names its trace, and `ledger-gen --check` fails the
build if the named trace is not in the tree.

## What a trace can and cannot settle

A trace settles **what the hardware did**. It cannot settle why, and it
cannot settle a behaviour the hardware does not exhibit — for instance the
exact sequence of a noise generator, which is only observable as "these
values differ from the last ones". Where a routine needs a sequence, the
ledger says the sequence is this project's own choice, and the trace shows
only that successive reads differ.

## Why not record the other emulator's behaviour instead

Because that measures an implementation, not the machine. The
only acceptable substitute is the hardware itself.
