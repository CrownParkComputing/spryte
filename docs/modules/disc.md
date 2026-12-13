<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Disc contents

`disc::Disc::load` mounts a caller-owned `Read + Seek` stream containing
2048-byte user-data sectors. It exposes immutable volume metadata and a tree;
`resolve(&[b"System", b"name"])` uses exact byte identifiers and `copy_file`
streams exactly the recorded file length into a caller's `Write` sink. The
caller supplies decompression and physical-sector extraction. There is no
CPU/drive register interface, command transport, boot/BIOS execution, timing,
audio-track model, filesystem mutation or machine wiring here.

## `disc.volume`: standard authority

The by-name authority is **ISO/IEC 9660:1988**, first edition. The standard is
not vendored or reproduced. Clause 7.2.3 defines both-byte-order 16-bit numbers;
7.3.3 defines their 32-bit counterparts. Clause 8.1 describes the volume
descriptor set; 8.4 describes the primary volume descriptor (PVD), including
8.4.8 (volume space size), 8.4.12 (logical block size) and 8.4.18 (root directory
record). Descriptor fields used here are offsets from the descriptor's start:

| Offset | Size | Standard field |
|---|---|---|
| 0 | 1 | Descriptor type; 1 is PVD, 255 terminates the set |
| 1 | 5 | `CD001` standard identifier |
| 6 | 1 | Descriptor version 1 |
| 40 | 32 | Volume identifier, retained with space padding |
| 80 | 8 | Volume space size, both orders |
| 120, 124 | 4 each | Volume set size and sequence number, both orders |
| 128 | 4 | Logical block size, both orders |
| 156 | 34 | Root directory record |
| 881 | 1 | File structure version |

Read descriptors starting at logical sector 16, each sector 2048 bytes,
through the terminator. Select the first PVD, skipping boot/supplementary/
partition descriptors; require a PVD and terminator. Logical blocks use the
PVD's size (512, 1024 or 2048), independently of descriptor-sector size.
Reject unequal byte-order halves, truncated volumes and out-of-volume extents.
This is a supported subset, not a general ISO conformance validator: multi-
volume sets, extended attributes, associated files, interleaved files and
multi-extent files return `Unsupported`. Optional descriptors and path tables
are not used to interpret a primary tree. Joliet/Rock Ridge and later editions
are not claimed. A broader format requirement and its normative clauses would
settle further standard features.

Named test:
`crates/core/src/disc.rs::volume::tests::reads_primary_volume_descriptor`.
It checks PVD size, logical block size, root extent and byte-order agreement
using original synthetic metadata at all three supported block sizes. Other
volume tests distinguish the observed label from the PVD and reject missing
terminators, truncation and unobserved root-copy counts.

## `disc.directory`: standard authority

ISO/IEC 9660:1988 clause 6 supplies the volume/directory hierarchy; clause 9.1
supplies directory records: 9.1.1 length, 9.1.2 extended-attribute length,
9.1.3 extent location, 9.1.4 data length, 9.1.6 flags, 9.1.7–9.1.8 interleave
fields, 9.1.9 volume sequence, 9.1.10 identifier length, 9.1.11 identifier,
9.1.12 padding and 9.1.13 system use. At offsets 0/1 are record/attribute
lengths, 2/10 are both-order extent/data length, 25 flags (bit 1 directory),
26/27 interleave fields, 28 both-order volume sequence, 32 identifier length,
and 33 the identifier. Records have even lengths and fit within one logical
sector; a zero record-length byte begins zero sector padding. Continue at the
next sector. Skip identifiers 0 and 1 (self/parent) without traversing them.
Compute byte offsets from extent times logical block size, and copy only data
length bytes. Dates and system-use bytes have no execution semantics here.

The loader walks directory records rather than relying on the path table.
Its explicit-component host API follows children with exact byte identifiers;
it retains ISO version suffixes such as `;1`. Case folding, version selection,
dot traversal, mount prefixes and platform path syntax are not inferred.
This host lookup policy is not a claim about Portfolio's pathname resolver.
An API requirement and the platform filesystem specification would settle
alternative lookup semantics.

Named test:
`crates/core/src/disc.rs::directory::tests::resolves_records_and_copies_exact_data`.
It checks hierarchy/flags, self/parent skipping, zero sector padding followed
by further records, exact identifiers and extent/data length, including a file
crossing a sector boundary with unused bytes excluded. It runs with all three
logical block sizes. Tests require no CPU, device implementation or images;
`rustc --edition=2021 --test crates/core/src/disc.rs` builds them alone.

## Observations, not specifications

**The corpus does not state any of V1–V3 or D1–D3 below.** These are observations
of published images and explicit interpretations of their metadata. No other
emulator's code or the platform BIOS was read. The Opera Hardware Specification
(1993-08-18 PDF, printed/PDF p.77, section 3.14) excludes CD control from the
hardware specification; it supplies none of these disc structures.

Reproduction used `chdman` 0.288. `extractraw -i IMAGE -o OUTPUT -isb BYTE -ib
LENGTH` exposes CHD units; these images have 2448-byte units. Their first
2048 data bytes begin at unit offset 16 except Battle Chess, where they begin
at 0. Only metadata was interpreted. `extractcd` on Road Rash produces a
`MODE1/2352` BIN/CUE: its user-data payload begins 16 bytes into each sector.
These container/extraction facts are observations too; the core accepts only
the resulting 2048-byte payload stream. SHA-256 below hashes the original
named image, including the compressed container, not extracted sectors.

### V1 — intact label

On every successfully converted CHD below, sector 0 begins
`01 5a 5a 5a 5a 5a 01 00`. Offsets below are relative to its user-data start;
all four-byte values are big-endian, unlike ISO's paired byte-order fields.

| Offset | Observed value / interpretation |
|---|---|
| 0–7 | Signature/version/flags bytes above; semantics beyond recognition unknown |
| 8–39 | Comment area, ignored |
| 40–71 | `CD-ROM` followed by zero bytes, interpreted as volume name |
| 72 | Numeric volume identifier, retained only in this observation record |
| 76 | 2048, interpreted as volume block size |
| 80 | Volume block count in the table below |
| 84 | Numeric root identifier |
| 88 | Root directory block count |
| 92 | 2048, interpreted as root block size |
| 96 | Last root-copy index: 6 normally, 0 for Killing Time, 1 for Wing Commander III Disc 1 |
| 100 onward | That index plus one root-copy block addresses |

The volume/root identifiers are opaque observations, not authentication keys.
The tree root is a synthetic host entry with an empty name and directory tags
flags 7/type `*dir`; those tags are not claimed as label bytes. Its identifier
and copy addresses come from the label. A different host API requirement would
settle representation.

Root replicas compare byte-for-byte equal across all listed copies, including
all pages in multi-page roots. The loader deliberately chooses copy zero,
retains every copy address, validates their bounds and performs no fallback,
repair, signature verification or replica voting.

### V2 — disagreement with the brief's ISO premise

At sector 16 none of the ten converted images contains `01 CD001 01` (or even
`CD001` in bytes 1–5). The observed layout is a separate volume/directory
format, not an ISO PVD plus additional directory fields. The loader follows
the observations for these discs because they are the supplied published
images; it separately follows ISO's PVD/record rules when ISO descriptors are
present. It does not pretend that ISO specifies Opera labels or paths.

### V3 — damaged plain ISO and unavailable CHDs

`rr3do.iso` has 672010240 bytes (328130 sectors). At sectors 0, 1, 16, 218127
and 218131, its first 2040 bytes equal Road Rash's user-data bytes 8–2047.
The final eight bytes differ; for sector 0 they are `bc5f274b00000000`.
Its label fields consequently appear eight bytes early: name at 32, volume
block size/count at 68/72, root count/size at 80/84, copy index at 88 and
copy addresses at 92. At root 218131 the surviving header words are
`00000000 00000224 00000014`, with the first record at byte 12 instead of 20.
The intact CHD header is `ffffffff ffffffff 00000000 00000224 00000014`.
This is evidence of a sector-extraction defect, not a new filesystem variant.
The missing bytes include file data as well as metadata; the loader rejects
this image and does not synthesize a signature or missing payload.

`chdman` rejects Doom and Wing Commander III Disc 2 with `Invalid file`.
Their hashes identify precisely the attempted inputs; no structure or format
claim is made for them. Intact/convertible images and converter validation
would settle them. Correct sector extraction from Road Rash would replace
the damaged ISO; its original extraction process is unknown.

### D1 — directory page chains

All 656 visited pages across the ten trees have a 20-byte big-endian header:
next-page index at 0, previous-page index at 4, zero at 8, first unused byte
at 12, first record offset 20 at 16. `ffffffff` marks absent links. Noninitial
links are relative to the selected directory replica's base, not the current
page or the whole disc. Road Rash demonstrates chains with header prefixes
`1,ffffffff,0`, `2,0,0`, `ffffffff,1,0`; using current-page-relative links
would read the wrong third page. Header-used lengths vary; bytes after them
are excluded. Only the zero/20 header variant is supported.

### D2 — variable directory entries and contents

Each entry contains big-endian words at 0 flags, 4 opaque identifier,
8 four type bytes, 12 block size, 16 byte length, 20 allocated blocks,
24 burst and 28 gap. Bytes 32–63 hold a NUL-ended name (or all 32 bytes).
At 64 is the last copy index; at 68 are copy addresses. Record size is
`72 + 4 * last_index`, not an ISO record length byte. All 8210 visited entries
have block size 2048, burst 1, gap 0. Low flag values observed are 2 for files,
7 for directories (`*dir` type), and 6 for a `Disc label` entry. High flags
`40000000` and `c0000000` correlate with final records of pages/directories;
the loader preserves them and follows header links, without assigning more
semantics. File extents are interpreted as contiguous blocks beginning at
copy zero, taking only byte length. This is a functional interpretation of
these addresses, lengths and allocations, not a specification of drive reads.

Road Rash root block 218131 contains, relative to its payload start:

| Offset | Flags | Name | Bytes / blocks | Copies |
|---|---|---|---|---|
| 20 | 2 | AppStartup | 160 / 1 | 217886 |
| 92 | 2 | LaunchMe | 490012 / 240 | 217887 |
| 164 | 7 | Rash | 2048 / 1 | 218127, 218128, 318620 |
| 244 | 7 | System | 2048 / 1 | 218129, 218130, 318621 |
| 324 | 2 | rom_tags | 128 / 1 | 1, 226 |
| 400 | 2 | signatures | 335872 / 164 | 227 |
| 472 | c0000006 | Disc label | 132 / 1 | 0, 225 |

### D3 — names are literal metadata

BattleSport includes `eye.anim/new` in directory base 21179, page 0, record
byte 1100, flags 2; `ramp/text.IMAG/half` in base 21184, page 1, byte 308,
flags `c0000002`; `blue/both` in base 16982, page 0, byte 92, flags 2.
Slashes occur inside 32-byte identifier fields. Preserve them and use explicit
byte components, e.g. a single component `b"eye.anim/new"`; do not invent a
separator/escape interpretation for these on-disc names. The platform's
filesystem documentation or observed pathname calls would settle that syntax.

The synthetic observation test
`directory::tests::observed_replicas_and_page_links_are_not_iso_records`
checks big-endian records, multiple copy addresses, page links, nested paths,
a literal slash in an identifier, flag-6 label data and exact byte lengths.
It asserts the recorded interpretation, not an ISO requirement.

### Image identities and measured trees

The following hashes apply to every observation attributed to the named
image above. Counts exclude the synthetic root node; directory counts include
the actual root. Metadata from the first copy of every directory was captured
into temporary sparse user-data streams, then mounted by this loader. All ten
mounts matched the observed entry counts; those streams contained metadata
only and are not claimed as full-game/drive tests. An additional opaque Road Rash file-copy check matched 6276 bytes of
`Rash/BikeSpecs.rsrc` against independently extracted user-data sectors starting
at block 109047, excluding allocation padding. The damaged ISO was rejected.
No images or file payloads are committed.

| Image | SHA-256 |
|---|---|
| Alone in the Dark (USA).chd | `8f70dbb76d072d1b3c8dbd482bb373db240e8b0316c8f03f974c958a8b69b29c` |
| Alone in the Dark 2 (USA).chd | `e655e364e26dd3e3e160833e2684bcfa4bd6b416267c44c877b04e132bebaba1` |
| Battle Chess (USA).chd | `bbcfac3d7b1b6459a5d56ef8919b6336ec9a8a6d59aec9c8ae7c9fb387ec0ec7` |
| BattleSport (USA).chd | `7a586b9635edb38f4148332e5614b65b7c993ecb2aef2fe9c8fc582c174ddc44` |
| Doom (USA).chd | `bc204c4ee8661163842873db578255ffedc8bb1d50f04bbc207276176d290341` |
| Flashback - The Quest for Identity (USA) (En,Fr).chd | `991218de348e73d83cda194cc7cebd8748cb26a0fc3f25885a4979f86703803c` |
| Killing Time (USA) (RE1).chd | `9e46d0fe765679a54db7892a4c03fe6eb361c9e7ed044edefda060a46d695a45` |
| PGA Tour 96 (USA) (RE-1).chd | `03d49f4439427ce9958b87ea7c5c74c4078dac1d529717a9d63e1b970de54844` |
| Road & Track Presents - The Need for Speed (USA, Europe).chd | `847f34c00c2410c0c87c92408daa62eac23c88518cbd2c4423a3342e6de1f3ee` |
| Road Rash (USA).chd | `732b88ee6a8b5239702976fa147873f36be4688dc1da9de77a7f2555831ffd17` |
| Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 1).chd | `ba75b56d7757e04f80403ee9715bfac420f40958e13737dcfc15c8997d1042eb` |
| Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 2).chd | `2f1bb6fd5d229390162be9719776a8de681481d714127dc1d15a985247165b61` |
| rr3do.iso | `c5eb68d89a0b9d9509572a87a13836c4e939a14da904642271406e9eddab4737` |

| Image | Volume ID / root ID (hex) | Volume blocks | Root blocks | Root copies | Directories / pages / entries |
|---|---|---|---|---|---|
| Alone in the Dark (USA).chd | 274e924c / 209c3cbc | 179200 | 5 | 119274, 119279, 119284, 119289, 119294, 160341, 160346 | 15 / 22 / 246 |
| Alone in the Dark 2 (USA).chd | 11e0777b / 1b4d39f3 | 286720 | 9 | 197239, 197248, 197257, 197266, 197275, 204801, 245761 | 22 / 36 / 548 |
| Battle Chess (USA).chd | 11455fd7 / 03121c1d | 133120 | 1 | 122496, 122497, 122498, 122499, 122500, 122501, 122502 | 16 / 27 / 394 |
| BattleSport (USA).chd | 28f4ac9e / 2002c4a7 | 215040 | 1 | 171004, 171005, 171006, 171007, 171008, 171009, 184321 | 258 / 309 / 3963 |
| Flashback - The Quest for Identity (USA) (En,Fr).chd | 320feaec / 0f684499 | 128000 | 1 | 85, 22275, 123605, 123606, 123607, 123608, 123609 | 25 / 33 / 383 |
| Killing Time (USA) (RE1).chd | 0a9b739e / 13a513cb | 329728 | 1 | 328235 | 19 / 19 / 113 |
| PGA Tour 96 (USA) (RE-1).chd | 24df2058 / 0b98f803 | 307200 | 1 | 138517, 138518, 138519, 138520, 175541, 219426, 263311 | 75 / 91 / 1268 |
| Road & Track Presents - The Need for Speed (USA, Europe).chd | 06de0dc2 / 31520f01 | 327680 | 1 | 218399, 218400, 218401, 218402, 218403, 272025, 280867 | 32 / 54 / 877 |
| Road Rash (USA).chd | 2d796e96 / 315af2e6 | 327680 | 1 | 218131, 218132, 218133, 218134, 218135, 318622, 318623 | 37 / 40 / 259 |
| Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 1).chd | 34a1971d / 3f03c29f | 327680 | 1 | 51982, 51983 | 23 / 25 / 159 |

## Deliberate limits and unresolved behaviour

The corpus does not specify Opera labels/flags, root-copy semantics, copy
selection/recovery, integrity/authentication, burst/gap layouts, non-2048
block sizes, other header variants, case/version lookup, pathname escaping
or malformed-image policy. The loader accepts the observed layout, chooses
copy zero, treats identifiers literally, and reports unsupported variants
instead of guessing. It rejects impossible lengths, out-of-volume allocations,
repeated names, page/directory cycles and missing/truncated metadata. Mounting
fails atomically if any subtree fails. Reads and writes propagate I/O errors;
a failed output copy may leave partial bytes in the caller's sink. There is
no fallback to another copy and no interpretation of executable contents.

Host limits are 64 active directories and 100000 entries per mount. These
are explicit resource policies, not console limits. Product requirements
would settle limits and recovery behaviour. A 3DO filesystem specification
or further named/hash-identified metadata and pathname traces would settle
the observed-layout gaps; controller documentation and hardware traces are
required for the drive's registers, handshakes, timing and CPU access. Disc
contents cannot supply that hardware interface.
