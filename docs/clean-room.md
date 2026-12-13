# Clean-room policy

This is the rulebook for this repository. It exists because the only
credible answer to a provenance question is a process that can be checked by
somebody else.

## 1. The corpus

An implementation may be written **only** from:

- the documents listed in [`spec/authorities.md`](spec/authorities.md), and
- measurements taken from real 3DO hardware, recorded as golden traces in
  [`crates/trace`](crates/trace).

Anything else is out of bounds. In particular: source code of any other 3DO
emulator, disassembly of another emulator, or an issue thread that quotes another
emulator's code.

**Discussion is allowed; source is not.** A forum post saying "register 0x17F0
returns a pseudo-random value" is a fact about hardware and may be used, cited
as an observation. A forum post quoting the generator that produces it is
another implementation and may not.

## 2. Who may implement a routine

The implementer of a routine must not previously have read an implementation
of that routine. This is the part that is easy to get wrong and impossible to
prove afterwards, so it is handled by quarantine:

- Each routine is assigned to an implementer before work starts.
- An implementer works from a brief ([`agents/BRIEF.md`](agents/BRIEF.md))
  containing the specification text and the interface requirements, and
  nothing else.
- Implementers are agents that have no memory of other emulators' code. The
  author of this repository has read some of the earlier cores, so that author
  does not implement those routines, and neither does any agent that has
  seen that code.

Where the author of this repository has read an earlier implementation of a
routine, the ledger row records that fact rather than hiding it.

## 3. Evidence — the documentation decides

**The oracle is the documentation of the hardware.** The 3DO Company's
patents, the SDK, and the 3DO Company's own address and hardware documents
say what the machine does. That is what decides every routine's behaviour,
and every routine cites the passage its behaviour comes from.

A routine moves through stages that follow the derivation, not the
hardware:

| Stage | Means | Evidence required |
|---|---|---|
| `todo` | not started | — |
| `spec` | behaviour identified | a citation to the passage that states it |
| `unit` | implemented from that passage | a unit test that asserts what the passage states |
| `integrated` | used by the rest of the core | another module refers to it |

Two things corroborate the derivation rather than decide it, and both are
optional and recorded in the ledger's `integration` field when they exist:

- **a golden trace** from real 3DO hardware — the machine is too old to
  read from reliably, so these will be rare;
- **a title from the library running correctly** — a retail title that boots,
  plays and draws what it draws on a real 3DO is the clearest possible
  demonstration that the implementation is faithful to the documentation
  along the whole path it exercises.

Where the documentation is silent, the routine does not invent a behaviour
from another emulator's code. It records the gap in its notes, says what
would settle it, and stops there. Where the documentation is silent *and*
the software does not exercise it, the routine stops at `unit` and says so
in its notes. That is an honest gap, and it is better than a guess.

CI enforces the ordering: a row cannot reach `unit` without a test that exists
in the tree, and cannot name a golden trace in `integration` without that
trace file existing under `crates/trace`. `cargo run -p ledger-gen --
--check` is the gate.

## 4. Licensing

> **Publication note.** The licence discussion below records the *provenance
> policy* the work was done under: which files could be shown to derive from
> the corpus alone. It describes how the code was written, not the terms it
> is distributed under. This repository is source-available under
> [LICENSE](LICENSE) (`LicenseRef-Spryte-Source-Available-1.0`); the MIT and
> GPL classifications named in this document and in the ledger's `basis`
> fields are historical provenance statements, not grants.

The tree is GPL-3.0-or-later. A file may carry MIT instead **only** when the
ledger records that it was written from the corpus alone, with no third-party
source consulted for it.

The reasoning: code written from a patent or a published interface
description is the author's own work, because a patent grants permission to
use the disclosed method and a published interface description is not
protectable by copyright. Code that is a *port* of somebody else's expression
is not the author's own work, whatever the specification says, and stays under
that person's licence.

A file that carries over or derives from GPL or LGPL material is GPL (or
LGPL) and says so in its SPDX header and in the ledger. Nothing in this
repository is offered under a licence broader than its origin allows.

## 5. What is deliberately not done

- **No shipping of another emulator's behaviour by imitation.** Where the
  specification is silent — for example the exact sequence of a noise
  generator — this project chooses its own and says so in the ledger, rather
  than matching a known implementation.
- **No retro-compatibility with another emulator.** A retail game that
  misbehaves under another emulator is not evidence about the hardware. Only
  hardware and the specifications are evidence here.

## 6. Two profiles, one codebase

This project ships **two machines from one codebase**:

- **The standard 3DO.** The machine the 3DO Company built, exactly as the
  3DO Company's own documents describe it. Every instruction, every cycle
  count, every register access as the hardware performs it. Slow, and
  exactly right.
- **The enhanced 3DO.** The same machine, as if it had been built today: it
  runs the original games, and it presents them as a 2026 display would —
  a larger, reconstructed picture, with the presentation corrected for the
  display it is on. Everything the software can read is unchanged.

That is a requirement, not a roadmap item, and it is enforced by this rule:

> The emulated hardware's behaviour is fixed. An optimisation may change how
> the work is done; it may never change what the hardware does.

So the core has one implementation of the machine, and two ways of running
it:

- **Original.** Every instruction, every cycle count, every register access
  as the hardware performs it. Slow, and exactly right.
- **Optimised.** Permitted to skip work whose result is not observable —
  recomputing a value that was already written, skipping a cycle the
  software cannot see, running the raster engine ahead of the beam — and
  permitted to be faster, and to render at a higher resolution. Never
  permitted to change a value the software can read.

**The invariant that keeps the two honest:** a golden trace captured from
the FZ-1 must replay identically under both profiles. The optimisation
changes the timing; the trace must not notice. Every optimisation therefore
arrives with a trace that passes in both modes, or it is not an
optimisation, it is a divergence.

Where an optimisation *is* observable — a higher output resolution is, by
definition — that difference is declared, in the ledger and in the
compatibility list, and it is the only kind that is allowed.

**What "as if it was built today" means, exactly.** The enhanced 3DO is
the standard 3DO with a presentation layer, not a different machine. It
is permitted to:

- present the picture at an integer multiple of the hardware's width;
- reconstruct that larger picture with a filter, because a 320-pixel-wide
  frame shown on a 2026 display is not what a 2026 display shows;
- correct the presented colours for the display they are presented on.

It is not permitted to change the picture the program drew, the colours
the program chose, the timing the program sees, or anything else it can
read. The reconstruction is a presentation-only transformation, applied
after the frame has been drawn, and it is declared in the ledger and in
the compatibility list.

**Neither product may look at another emulator.** The standard 3DO is
built from the corpus alone. The enhanced 3DO's presentation is new work
by this project, and it is specified in this repository — in the briefs,
in the ledger rows and in this policy — not taken from anybody's
implementation. An implementer of an enhancement is held to the same
quarantine as an implementer of a routine: the corpus and the project's
own documents are the only material it may consult.

The enhancements are new work by this project, which is why they are MIT on
that basis rather than as a licence question about someone else's code.

## 7. Where the work lives

Locally, and unpublished, until the core is proven: the library runs, the
behaviour matches the hardware, and the provenance is demonstrated rather than
asserted. `./check.sh` runs the checks CI would run, so the work is never
"done but unchecked" — and nothing is published until there is something to
publish.

Each implementer works in its own git worktree on its own branch, and the
branch is merged into `main` only after the gate passes on it. The operator
who merges is a reviewer, not an implementer: the merge is where the ledger
rows are checked against the citations they claim, and where a routine whose
behaviour the corpus does not settle is caught before it is published.

## 8. Verification by a third party

A reviewer can check the claims in this repository without trusting the
author:

1. `spec/ledger.toml` lists every routine and its authority.
2. `tools/ledger-gen --check` proves each claimed test exists.
3. The trace files under `crates/trace` are the raw measurements, and the
   harness replays them against the implementation.
4. The git history shows who wrote each routine and when, and the briefs in
   `agents/` show what they were given.

What a reviewer cannot check from the repository alone is whether a given
implementer had previously read a prohibited source. That is why briefs are
committed and why routines are quarantined per implementer rather than handed
out freely.

## 9. If this goes wrong

If a claim is made against this repository, the response is to point at the
ledger row, the authority citation, the brief and the trace. A routine without
a citation, without a trace, or with an implementer who had read the
corresponding source, is a defect in this project and is fixed by rewriting
the routine — or by re-licensing it under the licence its origin demands, with
the corresponding source made available to recipients.

That is the whole policy. It is stricter than it needs to be for most
software, and that is the point: it is the policy that makes the answer to a
provenance question checkable instead of rhetorical.
