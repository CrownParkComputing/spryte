# How a routine is derived

The ladder every routine climbs, and two of them followed all the way
through, so that the claim can be checked rather than taken on trust.

## The ladder

| Stage | Means | Evidence the gate checks |
|---|---|---|
| `todo` | not started | — |
| `spec` | the behaviour is identified | a citation to the passage that states it |
| `unit` | it is written from that passage | a unit test that exists, and that asserts what the passage states |
| `integrated` | the rest of the core uses it | another module refers to it |

The four stages track implementation. The ledger records hardware traces,
retail-title observations and bundled-ROM runs separately as corroboration. A hardware trace is
corroboration: it shows that the implementation agrees with the machine,
and it is rare, because the machine is too old to read from reliably. A
title from the library running correctly is the clearest demonstration
that the implementation is faithful to the documentation along the whole
path it exercises — but it *demonstrates*, it does not decide. A title
failing means the implementation and the documentation disagree, and the
implementation is the one that is wrong until the documentation says
otherwise.

## The citation, and what it has to be

A routine's authority names a document and the passage in it — a page, a
section, a table. Not a topic, and not a project. "The 3DO Company's
*Opera Hardware Addresses*, 1993-10-20, section 2.4 'CLIO', page 24" is an
authority. "The CLIO's registers" is not.

Where the corpus does not settle a behaviour, the routine says so, in a
comment and in the ledger row's notes, and it records what *would* settle
it. It does not fill the gap from memory, and it does not fill it from
another implementation.

## Where the specification and the brief disagreed

The brief is written by the project, and the corpus is the authority. When
they disagree, the corpus wins and the disagreement is recorded. It
happened, and it is worth showing:

**The memory map's address width.** The brief for the memory map said the
CPU sees a 24-bit address space. The corpus says otherwise, three times
over: the decode table in *Opera Hardware Addresses* section 2.0 gives
every window as a 26-bit pattern (page 6), MADAM's abort register has a
bit for "Out of 26 bit address range" (page 11), and the SDK's own ROM and
hardware bases exceed 24 bits. The routine implements the 26-bit decode,
and the ledger row records the correction and the passages that make it.

MADAM's blue-input selection provides another case. WO 94/10643 Table 1.4
leaves selector 3 reserved. Opera Hardware Specification §3.6.2 assigns it
bit 5 for both IPNLSB and CFBDLSB. The SDK hardware header independently
names those encodings IPN5 and CFBD5. The packed-CEL regression selects
each input and checks the final destination colour.
[MADAM module notes](modules/madam.md)

## Two derivations, end to end

### The packed cel's width — a number that arrives from the specification

The brief for `madam.packed_cel_width` asked for the number to be derived
from the specification rather than taken from an implementation that
happens to agree. The corpus gives two independent routes, and the
implementation uses both:

*Route one — the arithmetic.* The image-processing patent (WO 94/10643)
describes a packed source's data layout in terms of a word offset that "is
equivalent to 2048 pixels at 16BPP". A memory word holds 32 bits; a
ten-bit word span is `2^10 = 1024` positions; each word holds
`32 / 16 = 2` sixteen-bit pixels. So `1024 × 2 = 2048` pixel positions.

*Route two — the field.* The same patent's Table 1.6 gives the frame
buffer's horizontal pixel count to an eleven-bit field, storing the count
*minus one*. Its largest count is `2^11 − 1 = 2047`, so the count it
describes is `2047 + 1 = 2048`.

The two routes agree, and neither of them is a constant that was
remembered. The implementation also records what the derivation does *not*
settle: the patents encode a word distance that includes a bias of two,
so the number 2048 describes a bit span and not a stride; and the same
equivalence at 6 BPP gives `floor(2^8 × 32 / 6) = 1365` positions. The
module page says so, and the ledger row says that the choice is this
project's, and what would settle it.

### The video counters — a gap that the corpus later closed

`clio.video_counters` was written from the address document, which does
not say what the counters do beyond their offsets. Its ledger row recorded
the gap and the choice made in it.

Then the *Opera Specification* was vendored, and section 2.5 does say:
"H restart is at count 0. V restart is at count 4. NOTE, V counts of 0,
1, 2, and 3 do not exist", "The H maximum count is 1800. The H window is
from 1400 -> 1800", "The V maximum count is 2047. The V window is 260 ->
2047". The routine was revised against those passages, its row's
authority now points at the specification, and the notes record what the
earlier revision had to guess.

That is the process working: a routine's authority is as good as the
corpus it was written against, so the corpus grows and the routines get
better.

## The test is the part that makes it checkable

A unit test here asserts **what the cited passage states** — not what the
hardware is believed to do, and not what an implementation does. It must
fail if the implementation is wrong, and it must not depend on the rest of
the core.

So the test for the packed width asserts the arithmetic and the field
range, and the test for the counters asserts the counts and the windows
the specification gives. A reader who does not believe the implementation
can read the passage and the test, and see that the test says the same
thing.

## And the licence follows from the derivation

A file written from the corpus alone is this project's own work, and
carries MIT. A file that took anything from elsewhere carries
GPL-3.0-or-later, and the ledger row says what and why. The licence in
each file and the licence in its ledger row are the same claim.
