# The hardware

The machine this project emulates, and the evidence taken from it.

The FZ-1 is too old to read from reliably, so the hardware is
corroboration rather than the oracle: the **documentation** decides a
routine's behaviour, and a golden trace shows that the implementation
agrees with the machine. See the [clean-room policy](../CLEAN-ROOM.md)
for why.

- [Golden traces](hardware/traces.md) — what a trace is, and where the
  ones in the tree come from.
- [Capturing a trace](hardware/capture.md) — how to take one from the
  FZ-1.
- [Brief 055's bus observation](hardware/brief-055-bus.txt) — the
  emulated machine's own record of the CPU's register traffic during a
  600-frame FZ-1 boot. **This is not a hardware capture**: it is the
  model observing itself, and it says so on its first line.

The corpus itself — the SDK headers, the patents and the hardware
documents — is vendored under `corpus/`, and
[the third-party material](third-party.md) says where each piece came
from.
