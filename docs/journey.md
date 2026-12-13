# How this core was built

The journey, in the order it happened, and how each step is checked. It is
the long answer to "where does this code come from?"; the short answer is
that every routine in the [ledger](ledger.md) names the passage it was
written from, and the ledger is checked against the tree by the gate.

## The start

The core was started from nothing, in a repository that was deliberately **not**
put online: a new tree, a new process, and a record of where every routine's
behaviour comes from. The git history in this repository starts at that
decision, and the licence in each file says what that file is.

## The corpus came first

Nothing was written until the material the machine is described in was in
the tree. That material is the 3DO Company's own: the SDK headers that
shipped to developers, the patents the company published, and its own
hardware documents — the *Opera Hardware Addresses* document of
1993-10-20, and the *Opera Specification* of 1993-08-18. The vendored ARM60 datasheets cover the processor. Panasonic's technical guide to the FZ-1 is there for the
machine's own board, its CD-ROM interface and its drive.

The corpus is listed in [`corpus/README.md`](../corpus/README.md) and in
[the authorities](../spec/authorities.md), and nothing outside it may
decide what the hardware does.

Two things were deliberately left out. The SDK's *library* and operating
system source is the 3DO Company's implementation, not a description of
the hardware, so it is neither vendored nor read. And **no source from any
other emulator of any kind is in this repository** — see
[the third-party page](third-party.md), which is checked by the same gate
as everything else.

## The briefs

Each routine gets a brief before it gets an implementer. The brief is the
specification text with its citation, the interface the rest of the core
expects, and the constraints — including the one that matters most: the
implementer must not consult any other implementation of the routine, in
this repository or anywhere else, and must not search the internet for
one.

The briefs are in `agents/briefs/`, one per module, and they are
committed. A brief nobody can check is a brief nobody can trust, so the
brief is the evidence: with the brief and the ledger row, a reader can
follow the whole derivation without trusting anybody.

## The implementers were kept apart

A routine is implemented by an agent that has read nothing but the corpus
and its brief. In practice that is a separate copy of the tree per
routine, on its own branch, given only that brief and the standing
constraints in `agents/PROMPT.md`, with its shell sandboxed so it can
write only inside its own copy and with the network switched off so it
cannot fetch another implementation from anywhere.

The project's own author is not eligible for the routines whose earlier
implementation was read while answering the notice. That is recorded in
the ledger row's `implementer` field, not assumed.

## The ledger, and the gate

`spec/ledger.toml` has one row per routine: its authority, its licence
basis, its unit test, its implementer, its stage, and everything the
corpus does not settle. The rows are rendered into this book, and
`ledger-gen --check` proves each row against the tree — a row cannot claim
a test that does not exist, a trace that is not in the repository, a
stage it has not earned, or a module with no page.

`./check.sh` runs everything CI runs, and it is the gate every branch has
to pass before it is merged: the formatter, the linter, the tests, the
ledger against the tree, the generated pages against the ledger, the
demonstration ROM's image against its source, and this book.

## The two products

One implementation of the machine, two ways of running it. The
**standard 3DO** is the machine the 3DO Company built, exactly as the
corpus describes it. The **enhanced 3DO** is the same machine as if it
had been built today: it runs the original games and presents them as a
modern display would — a larger, reconstructed, colour-corrected picture.
The rule between them is in [the clean-room policy](clean-room.md)
section 6, and the golden trace is what keeps them honest: a trace
captured from real hardware must replay identically under both profiles.

See [the two machines](two-products.md) for what the difference is, and
the [enhance module](modules/enhance.md) for what is declared.

## Retail playback and input

At `bc050ff` on November 27, the bundled ROM could show PASS, but a
retail title could draw its logo and then freeze or corrupt its movie.
The November 28 checkpoint at `978879d60a33` followed three discs from
that baseline. The implementation used the approved Opera and Panasonic
documents and the DSP patent. The frame captures and PCM came from this
project’s own builds.

1. **Get movie data through the DSP.** Road Rash’s frozen frame and Need
   for Speed’s stalled intro led to input FIFO reads that lost half of
   each DMA word. Preserving both halfwords and the FIFO order restored
   moving scenes. Correcting AUDLOCK, FIFO status mirrors and write
   counters exposed nonzero audio and populated, noisy Killing Time luma
   buffers. The empty-plane diagnosis belongs to the earlier build.
   [FIFO and DMA comparison](fmv-audio-2026-11-28.md) · [DSP follow-up](fmv-audio-followup-2026-11-28.md)
2. **Deliver the pad and both image rows.** SDL saw Xbox button presses
   and stick movement. The guest needed the production 16-bit controller
   packet to survive the next machine advance. Need for Speed’s half-height
   movie was already half blank in VRAM. Counting both vertical pixels in
   each LRFORM source word restored the lower half with identical audio.
   [Controller wire test](control-pad-2026-11-28.md) · [Paired-row test and captures](nfs-lrform-2026-11-28.md)
3. **Restore the cockpit in two steps.** A race trace showed MADAM matrix
   commands returning zero. Implementing the signed banked 3×3 transform
   restored the road and cars. The wheel’s highlight then exposed a second
   fault. Its palette mapped index 31 to black with BGND clear. Suppressing
   that destination write preserved the wheel underneath. Controlled left
   input moved its spokes. [MADAM race evidence](madam-av-2026-11-28.md#madam)
4. **Measure what reaches the desktop.** The FZ-1 board crystal and the
   programmed dividers gave 44,100 stereo sample frames per second.
   A live Road Rash recording still had gaps after the game could produce
   PCM. That build submitted audio after each quantum, buffered 75 ms at
   startup and replenished below 25 ms. After the change, an 11.92-second
   PipeWire capture contained no digital silence lasting 10 ms or more.
   [Clock derivation](madam-av-2026-11-28.md#audio-and-field-timing) · [Desktop comparison](madam-av-2026-11-28.md#desktop-road-rash-intro)

5. **Separate motion combing from decoded movie damage.** On Road Rash,
   looking at consecutive fields identified 14 transitions where alternate
   lines came from different movie pictures. In all 14 the next field
   confirmed the new image. Optimised began presenting that image on the first
   field. Three title replays preserved the original PCM and native scanout.
   That build paused playback to refill the reserve when SDL's input queue
   emptied. The desktop audio continuity change supersedes that policy.
   [Field comparison and reproduction](two-products.md#road-rash-movie-fields-and-playback-november-29)

6. **Check the original display and pacing.** The Opera manual separates the
   visible NTSC picture from the framebuffer pitch and specifies bit 5 for
   MADAM's fourth blue-input selection. Synthetic pictures expose both faults.
   Road Rash then reproduced a host playback stall on a full diagnostic pipe.
   Making the trace optional removed that stall. A late repaint with sufficient
   audio queued now returns its first completed field. Both desktop comparison
   runs delivered more fields, with occasional audio queue drains.
   [Original playback measurements](state-of-the-machine.md#original-profile-at-regular-speed-november-29-2026)

7. **Restore The City and its credits.** MADAM's two PIXC modes were reversed.
   The production specification defines their bit positions explicitly. A
   matched city race and title-screen credit roll now show textured buildings
   and solid glyphs. The FMV comparison covers 3,956 unchanged fields.
   [Road Rash native captures](state-of-the-machine.md#road-rash-city-scenery-and-scrolling-credits-november-29-2026)

8. **Reduce work on the stock clock (081).** Reuse source-only CEL shades
   and decoded DSPP operands. In Original, 24.02 guest seconds of The City
   took 38.66 wall seconds before these changes and 31.69 afterward. The
   deterministic race replays matched the native fields and PCM.
   [Race throughput and sound](state-of-the-machine.md#road-rash-race-speed-and-sound-november-29-2026)

9. **Keep SDL playback active (082).** The next run took 30.81 wall seconds
   for the same 24.02 guest seconds. SDL re-primes fell from 87 to zero.
   The equal-duration PipeWire captures showed 21 digital silence intervals
   of 20 ms or longer before the change and one afterward.
   [Desktop audio continuity](state-of-the-machine.md#road-rash-desktop-audio-continuity-november-29-2026)

10. **Keep the race's draw buffers separate (083).** Address and display-control
   histories identify 240-line layouts shared by both fields. The desktop
   can repeat a newly completed field from either known draw buffer, while
   the native weave remains inspectable. The same checkpoint reduces
   repeated CEL work at the selected internal pitch. The unpaced Optimised
   2× core reached 72.6% of the stock rate in the sampled moving race, up
   from 58.0%. The GUI reports distinct picture uploads per second and can
   stretch desktop audio during sustained slowdown. Original's selected
   catch-up budget raised the sampled display rate from about 13–14 to
   22–24 presented FPS. Stock-clock progress was 70.36% versus 74.30% on
   the earlier schedule, with one long digital-silence span versus three.
   [Road Rash motion and FPS](state-of-the-machine.md#road-rash-motion-and-presented-fps-november-29-2026)

11. **Reuse resolved scanlines and compact uploads (084).** CLIO can reuse
    a resolved row when its fetched PENs, both colour tables and display
    control match. Original Vulkan can upload one row from each verified
    identical pair. The stock race replay matched all 2,634 sampled native
    and presented fields and all 2,205,003 stereo samples. Vulkan readback
    matched at 11 viewport and DPI combinations.
    [Vulkan upload checkpoint](two-products.md#original-vulkan-upload-checkpoint-november-29)

12. **Keep desktop audio playing through sustained slowdown.** The Road
    Rash host tap matched the guest DAC and SDL input sample for sample.
    The PipeWire monitor had repeated gaps while SDL ran out of input.
    Pitch-preserving playback is now the Regular desktop default for both
    profiles and uses direct PCM at steady speed. The same race interval
    had no measured monitor silence in the matched adaptive replay.
    [Desktop audio evidence](state-of-the-machine.md#road-rash-desktop-audio-under-load-november-29-2026) · [Brief 085](../agents/briefs/085-road-rash-desktop-audio.md)

13. **Skip identity barrel shifts in the DSPP.** The effective zero shift
    carries the arithmetic result and flags directly to the accumulator.
    Two headless replay pairs used less CPU on the same race
    interval. The 50-second fidelity replay matched pictures, generated
    stereo PCM, and guest state.
    [DSPP throughput](state-of-the-machine.md#road-rash-dspp-throughput-november-29-2026) · [Brief 086](../agents/briefs/086-dspp-zero-shift.md)

14. **Restore Killing Time's movie colours.** The DSPP's EIRAM slot returns
    the held word and refills after a guest read. The movie's four priming
    reads could consume the first source words before this correction.
    The fixed replay matched the luma and chroma expansion from the disc
    and restored the sea, portrait and aircraft shots in native frames.
    [Movie decoding evidence](state-of-the-machine.md#killing-time-intro-decoding-november-29-2026) · [Brief 087](../agents/briefs/087-dspp-eiram-refill.md)

15. **Train the release compiler on three retail replays.** The
    profile-guided Original build ran the headless race interval at
    0.988× and 1.056× real time with identical native pictures, stereo PCM
    and final guest state. The visible run with app capture enabled ran
    the same interval at 0.930×.
    [Stock-clock measurements](state-of-the-machine.md#stock-clock-release-performance-november-29-2026) · [Build recipe](two-products.md#stock-release-build-with-profile-guided-optimisation)

The desktop **CPU** slider selects host **Faster** pacing above 100%.
It removes deliberate wall-time waits. When execution already consumes
all the available wall time, a faster faithful engine must do less host
work per guest cycle to close the measured shortfall. A higher virtual
CPU clock would execute more guest CPU cycles per DSP and video period and
could change what the game observes. It requires a different timing model
and guest validation. The race checkpoints retain the stock CPU, video
and DSP timing relationship. The current priority is full-speed host
execution of the stock ARM60 machine. Native execution and other CPU
routes are deferred. Linear-DRAM instruction fetch and a DSPP barrel-shift
shortcut preserved the replay outputs without improving its measured CPU
time. Both experiments were left out.

The shipped desktop artifacts and their backup are in
`<library>/emulator/bin` and
`<library>/emulator/backups/2026-11-29-road-rash-motion-fps`.
The matching replay measurements are under the emulator's `diagnostics`
directory with the same checkpoint name. [Source paths and gate](../HANDOVER.md)

The November 29 handover check replayed the bundled ROM on both commits.
The corrected non-cyclic reset exposed the diagnostic’s enable-before-reset
sequence. Reversing those two writes in a test ROM restored PASS.
[Diagnostic comparison and command](modules/harness.md#bundled-rom-audio-check-on-november-29)

## Where it stands

The November 28 gate covered 120 ledger routines and passed 531 tests,
with one manual probe ignored. The ledger distinguishes 116 unit-tested
routines, three integrated routines and one at specification stage.
The compatibility catalogue retains its dated batch measurements.
Physical FZ-1 traces and sustained both-profile play remain outstanding.
[Current title results](state-of-the-machine.md) · [Ledger](ledger.md) ·
[Acceptance criteria](compatibility.md)

## Keeping this book current

The book is part of the work, not a summary of it made afterwards. The
ledger pages are generated from the provenance records, and the gate checks
their freshness. Module notes and the development history are maintained
by hand. The roadmap says what is in flight.

What needs a person is the reasoning: a brief the corpus corrected, a gap
a newly vendored document closed, a choice the project made where the
corpus was silent and why. Those go into this page and into
[the derivation page](derivation.md), in the same commit as the work they
describe — because a derivation that lives only in a commit message is a
derivation nobody can check.

## How to follow it yourself

1. Pick a routine in [the ledger](ledger.md) and read its authority.
2. Open the passage it cites in `corpus/` and read it.
3. Read the module's page: what the corpus says, and what it does not.
4. Read the test the row names. It asserts what the passage states — not
   what the hardware is thought to do.
5. Run `./check.sh`. If the ledger and the tree disagree, it fails.

That is the whole claim, and it is checkable by anyone with this
repository and the corpus in it.
