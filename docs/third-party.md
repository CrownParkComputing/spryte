# Third-party material

Vendored code, dependencies and art, with their licences.

## Rust dependencies

| Crate | Version | Licence | Why |
|---|---|---|---|
| `toml` | 0.8 | MIT OR Apache-2.0 | the ledger tool parses `spec/ledger.toml` |
| `sdl3` | 0.20 | MIT | the front end's window, its input and its loop |
| `chd` | 0.4.0 | BSD-3-Clause | reading a CHD disc image |
| `opticaldiscs` | 0.16.3 | MIT | reading an ISO or a BIN/CUE disc image |

Nothing else. The core, the trace format and the harness use the Rust
standard library only.

The `chd` crate is an independent Rust implementation of the CHD
container format, and the `opticaldiscs` dependency is taken with its
`chd` feature **off**: that feature would pull in another emulator's own
CHD core, and no such code is wanted in this tree.

## Vendored source

None. No source from any other 3DO emulator, and no source from any other
emulator of any kind, is present in this repository.

## Art

None at present. The demonstration ROM is this project's own hardware
self-test, not a BIOS: it cannot boot a commercial disc.

## Formats described by third-party documentation

Where a container or a device format is described by somebody else's
documentation rather than by a specification, the ledger row says so.

- The disc's contents are ISO/IEC 9660, cited by name and clause, as ARM's
  architecture manual is; the standard is not redistributed, so the clauses
  used are written down in the ledger row's notes.
- The image containers are the published Red Book layout for a plain disc
  image, the CUE sheet for a track image, and the Compressed Hunks of Data
  layout for a CHD image. The CHD reader is the `chd` crate above, an
  independent implementation; no other emulator's CHD code is in this tree.
- The playlist that lists a title's discs is a plain-text list of file
  names, cited by name.

## Hardware

Measurements taken from a Panasonic FZ-1 are this project's own data. They
are recorded under `crates/trace/` and released with the rest of the tree.
