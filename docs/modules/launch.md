<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Launching a disc's own code

`crates/core/src/launch.rs` implements
[launch.boot_launch_me](../ledger/launch.md). It is the join between the
filesystem loader ([`disc.rs`](disc.md)) and the CPU ([`machine.rs`](machine.md)):
mount a disc, find the entry the platform boots, and let that entry's own first
instruction execute.

Authority: [Opera Hardware Specification (1993-08-18)](../../corpus/hardware/opera_specification_1993-08-18.pdf),
section 6.1.2 (printed/PDF p.113: reset executes the installed image's first
instruction); [Opera Hardware Addresses (1993-10-20)](../../corpus/hardware/opera_hardware_addresses_1993-10-20.pdf),
section 2.0 (the ROM aperture the boot path installs into), by name with
[ISO/IEC 9660:1988](../modules/disc.md) for the directory resolution that
`disc.rs` already implements, and the observed Opera directory layout
recorded in [`disc.md`](disc.md#observations-not-specifications).

## launch.boot_launch_me

`boot_launch_me` mounts the caller's sector stream with `disc::Disc::load`,
resolves the root-level byte-exact identifier `LaunchMe` with
`Disc::copy_file`, and hands the exact file bytes to `Machine::boot` — the
already-authoritative boot path used for the retail ROM in `harness::selftest`
and the `realrom` example. The installed image's own first instruction then
executes, and the caller receives the `Run` it reports: instruction count,
cycle count and any stop condition.

Two failure classes stay distinct. A disc that does not contain the entry, or
that the loader cannot mount, returns `Error::Disc` carrying the loader's own
reason — `NotFound` for a missing identifier, `Unsupported` for an unobserved
layout, `Invalid` for a malformed one. A boot failure returns `Error::Boot`.
Nothing is fabricated in either case: no entry point is guessed, no directory
is invented, and a failed instruction fetch is not reported as a success.

The `LaunchMe` identifier is not a corpus statement. The Opera Hardware
Specification describes the ROM's own boot sequence — it copies the ROM's
resident components to fixed RAM addresses ("Transfer Sherry (the kernel)
from ROM to 0x10000", "Transfer Dale to RAM", "jump to Dale") and stores the
kernel address for Dipir — and gives no algorithm for how Dipir or the
kernel chooses a *title's* load address; [`drive.md`](drive.md) and
[`xbus.md`](xbus.md) already record that the corpus supplies no CD
read-command parameter layout that would deliver those bytes over the real
transport. Both are therefore left unmodelled rather than guessed. The name
is an observation of published images: the root directory of Road Rash
contains an entry called `LaunchMe` (observation D2 in
[`disc.md`](disc.md)), and it is the entry the platform boots. This routine
therefore reuses the boot path rather than pretending to be Dipir.

The claim is narrow and literal, and matches the wording of the C4 gate: the
filesystem layer's bytes reach CPU execution, and that code's first
instruction runs. It is **not** a claim that `LaunchMe` runs from its real
hardware RAM address, that Sherry, the kernel or Dipir executed first, or that
the CD transport and its command protocol are modelled. A platform loader
specification — the DIPIR/kernel boot contract and the CD read-command
parameter layout — would settle those gaps and settle where a title's code
belongs in memory.

## Tests and evidence

`crates/core/src/launch.rs::tests::resolves_launch_me_and_executes_its_first_instruction`
builds a minimal standalone ISO/IEC 9660 image (independent of `disc.rs`'s
private fixtures) whose root holds a `LaunchMe` record pointing at one ARM
instruction — `MOV R0, R0`, `0xe1a00000` big-endian, chosen because it is
unambiguous and has no effect — and asserts that `Machine::boot` executes
exactly one instruction with no stop.
`a_disc_without_launch_me_is_reported_rather_than_guessed` builds the same
image without the record and asserts `disc::Error::NotFound`.

`crates/front/tests/launch_chd.rs` is the container-level test: it writes a
synthetic single-track `MODE1` CHD with the `chd` 0.4.0 writer, mounts it
through [`front.image`](front.md#frontimage), resolves `LaunchMe` and executes
its first instruction. It proves the `.chd` → filesystem → CPU path without
shipping any disc content.

Against the real title library (an observation, not part of the test suite and
no hardware claim), `crates/front/examples/title_probe.rs` mounts
`Road Rash (USA).chd` from `~/3do-library/games` — SHA-256
`732b88ee6a8b5239702976fa147873f36be4688dc1da9de77a7f2555831ffd17`, as named
in [`disc.md`](disc.md) — through `front::image::Image`, resolves the root
`LaunchMe` to 490012 bytes whose first big-endian word is `0xe1a00000`, and
executes that instruction:

```
$ cargo run -p retro3do-front --example title_probe -- "$HOME/3do-library/games/Road Rash (USA).chd"
Road Rash (USA).chd: LaunchMe executed instructions=1, cycles=3, pc=00000000, stopped=None
```

That is the C4 gate: a named title's own boot code runs its own first
instruction. Nothing beyond that first instruction is claimed — the
disc-read, DMA and Dipir path a title's second instruction would need is
outside this routine's scope, and the drive's Read Data parameters are not in
the corpus.
