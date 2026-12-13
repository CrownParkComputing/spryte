# Roadmap

The order the work is done in, and why it is that order.

## The rule the order follows

Every routine needs three things before it can be written: the passage that
authorises it, the ledger row that cites it, and an implementer who has not
read anybody else's version of it. So the order is: **the corpus for a
module, then the brief, then the implementer, then the review.**

The corpus is vendored under `corpus/`. The briefs are in `agents/briefs/`,
one per module, and each names the passages to work from. The ledger
(`spec/ledger.toml`) is the record, and `ledger-gen --check` is the gate.

## The implementers

An implementer is an agent that has read no other implementation of the
routine it writes, and that is arranged rather than hoped for:

- It is given the brief and the standing constraints in `agents/PROMPT.md`,
  and nothing else. The corpus is the only material in the tree that says
  what the hardware does.
- It works in its own clone of the tree, on its own branch, so two
  implementers never touch the same file and neither can read the other's
  work. (A clone and not a worktree: a worktree keeps its metadata in the
  main repository's `.git`, which the sandbox will not let an agent write,
  so the agent could finish its work and not be able to commit it.)
- Its shell runs under a sandbox that can write only in that worktree,
  with the network switched off, so it cannot fetch another emulator's
  source. The prompt forbids it as well.
- It is told to finish by passing `./check.sh`, and the operator - a
  reviewer, not an implementer - merges the branch afterwards with
  `tools/merge-agent.sh`.

`tools/codex-agent.sh` runs one implementer on one brief. Codex is the
implementer the project uses: it starts with no memory of any other
emulator, and its own brief is the only description of the routine it
receives.

## Done

The table below lists the early component milestones. At the November 28
checkpoint the ledger contains 116 unit-stage routines, three integrated
routines and one at specification stage. [Full ledger](ledger.md)

| Module | Routines | Authority |
|---|---|---|
| CLIO | `clio.register_map`, `clio.reset`, `clio.noise`, `clio.interrupts`, `clio.timers`, `clio.video_counters` | *Opera Hardware Addresses*, section 2.4; WO 94/10641 |
| DSPP | `dsp.noise`, `dsp.fifo_cpu_word`, `dsp.fifo_peek`, `dsp.fetch`, `dsp.alu`, `dsp.branches`, `dsp.semaphores` | WO 94/16383 |
| MADAM | `madam.ccb`, `madam.packed_cel_width`, `madam.raster`, `madam.pixel` | WO 94/10644, WO 94/10643 |
| Memory and bus | `memory.map`, `memory.bus` | the SDK address header, *Opera Hardware Addresses* |
| ARM60 | `arm60.core`, `arm60.timing` | the three ARM60 datasheets |
| VDLP | `vdlp.line_order` | US 5,502,462 |
| Buses | `pbus.pad`, `xbus.protocol` | WO 94/10636, WO 94/16382 |
| SPORT | `sport.transfer`, `sport.shutdown` | *Opera Hardware Addresses*, section 2.3 |
| Enhancements | `enhance.resolution`, `enhance.speed` | the DISPMOD bits, CLEAN-ROOM.md section 6 |

## Current work after the retail playback checkpoint

The shell, scanout and bundled demonstration ROM are in use. Retail game
captures now exercise the FZ-1 audio path, input and cel rendering. The
[development history](journey.md#retail-playback-and-input) records how those
paths came together.

- Update the bundled ROM’s DSP initialization order. The reset-before-enable
  experiment passed on the retail checkpoint. [Diagnostic comparison](modules/harness.md#bundled-rom-audio-check-on-november-29)
- Compare the rest of Killing Time's movie with a physical FZ-1 capture.
  The FIFO correction restored the sampled intro.
  [Movie decoding evidence](state-of-the-machine.md#killing-time-intro-decoding-november-29-2026)
- Compare a moving Need for Speed race with a physical FZ-1 capture. The
  seeded Original cockpit replay verifies the road speckle correction.
  [Road rendering evidence](state-of-the-machine.md#need-for-speed-road-rendering-november-29-2026)
- Close the remaining stock-clock and audio queue shortfall during the Road
  Rash race. [Desktop checkpoint](two-products.md#original-vulkan-upload-checkpoint-november-29)
- Continue the held-library tests in both profiles and collect physical
  FZ-1 traces for hardware comparisons. Publication remains deferred.
  [Compatibility criteria](compatibility.md)

## What each routine owes

1. A citation to the passage that states its behaviour.
2. A test that asserts what the passage states — not what the implementer
   believes the hardware does.
3. A note of everything the corpus does not settle, and what would settle
   it.
4. A licence basis. MIT where the corpus alone was consulted; GPL where
   anything else was.

The ledger records each routine’s stage and supporting evidence.
