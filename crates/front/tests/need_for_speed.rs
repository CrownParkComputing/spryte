// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Need for Speed boot regression: the retail disc must reach the title's
//! own code through the launcher's Runner without a CEL refusal halting the
//! machine. A `Stop::Cel` surfaces as `Err("machine stopped: Cel(...)")` from
//! `Runner::advance`, which is exactly what the launcher shows as the CEL
//! error on the status line. This test is skipped when the library is not
//! installed; when it is, it measures the real disc rather than a fixture.
//!
//! Authority: CLEAN-ROOM.md §3 (a title corroborates a routine but is not the
//! specification); Opera Hardware Addresses (1993-10-20) §2.1 pp.11-12,17
//! (CEL command registers); Opera Hardware Specification (1993-08-18) §3.6.4
//! (cold start / stop / continue).

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

/// 900 shell advances at 125,000 cycles each runs past the BIOS boot animation
/// (47 frames) into the title's own 239-line VDL display (70+ frames).
// The BIOS runs from ROM at 35 ticks a bus cycle (Hardware Specification
// §2.2.1), so the boot takes most of this budget before the title draws.
const ADVANCES: u64 = 2400;

fn library_files() -> Option<(PathBuf, PathBuf)> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let rom = home.join("3do-library/bios/panafz1.bin");
    let disc =
        home.join("3do-library/games/Road & Track Presents - The Need for Speed (USA, Europe).chd");
    (rom.exists() && disc.exists()).then_some((rom, disc))
}

#[test]
#[ignore = "manual multi-scale diagnostic probe (takes ~7 min in debug); run with -- --ignored --nocapture"]
fn nfs_paired_probe() {
    let Some((rom_path, disc_path)) = library_files() else {
        return;
    };
    let rom = std::fs::read(&rom_path).unwrap();
    for scale in [1usize, 2] {
        let mut runner = Runner {
            machine: CoreMachine::new(
                Profile::Original,
                Revision::Red,
                0x0102_0000,
                MemoryMap::default(),
            ),
            cycles_per_advance: NonZeroU64::new(125_000).unwrap(),
            pad: Pad::default(),
            media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
            disc: None,
            activity: Default::default(),
            instructions: 0,
            frames: 0,
            read_data_remaining: None,
        };
        runner.machine.cpu.configuration.big_endian = true;
        runner.machine.enable_picture();
        runner.machine.set_internal_scale(scale).unwrap();
        runner
            .boot(&rom, Disc::open(&disc_path).unwrap(), Profile::Original)
            .unwrap();
        for i in 0..3000u64 {
            if let Err(e) = runner.advance() {
                println!("scale={scale} i={i} STOP {e}");
                break;
            }
        }
        let report = runner.title_boot_report();
        println!(
            "scale={scale} frames={} stopped={:?}",
            report.frames,
            runner.machine.stopped()
        );
    }
}

#[test]
fn need_for_speed_boot_does_not_stop_on_a_cel_error() {
    let Some((rom_path, disc_path)) = library_files() else {
        eprintln!("skipped: the local 3DO library is not installed");
        return;
    };
    let rom = std::fs::read(&rom_path).expect("read the FZ-1 BIOS");
    let disc = Disc::open(&disc_path).expect("open the NFS disc");
    let mut runner = Runner {
        machine: CoreMachine::new(
            Profile::Original,
            Revision::Red,
            0x0102_0000,
            MemoryMap::default(),
        ),
        cycles_per_advance: NonZeroU64::new(125_000).unwrap(),
        pad: Pad::default(),
        media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
        disc: None,
        activity: Default::default(),
        instructions: 0,
        frames: 0,
        read_data_remaining: None,
    };
    runner.machine.cpu.configuration.big_endian = true;
    runner.machine.enable_picture();
    runner
        .boot(&rom, disc, Profile::Original)
        .expect("boot the mounted disc");

    for i in 0..ADVANCES {
        runner
            .advance()
            .unwrap_or_else(|error| panic!("advance {i} stopped: {error}"));
    }

    let report = runner.title_boot_report();
    assert!(
        !matches!(
            runner.machine.stopped(),
            Some(retro3do_core::machine::Stop::Cel(_))
        ),
        "the CEL path halted the machine: {:?}",
        runner.machine.stopped()
    );
    assert!(
        report.frames > 47,
        "expected Need for Speed to produce frames past the BIOS's 47 frames in {ADVANCES} advances, got {}",
        report.frames
    );
    assert!(
        report.medium_reads.bytes > 0,
        "the BIOS must reach the disc: {:?}",
        report.medium_reads
    );
}
