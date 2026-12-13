// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: poll byte + disc-read progress across a retail BIOS boot.
//! Headless. Usage: media_probe <rom> <disc> [advances] [interval]

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::{Revision, CLIO_ADDR};
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

/// A host-side CLIO read of POLL is non-destructive (read-only), so it does
/// not perturb the media latch.
fn poll_byte(runner: &mut Runner) -> u8 {
    runner.machine.board.chips.clio.read(CLIO_ADDR + 0x540) as u8
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(args.next().ok_or("usage: media_probe <rom> <disc>")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage: media_probe <rom> <disc>")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(5000);
    let interval: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(250);

    let rom = std::fs::read(&rom_path).map_err(|e| e.to_string())?;
    let disc = Disc::open(&disc_path).map_err(|e| e.to_string())?;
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
    runner.boot(&rom, disc, Profile::Original)?;
    println!(
        "booted; disc={:?}; poll=0x{:02x}",
        runner.title_boot_report().mounted_disc,
        poll_byte(&mut runner)
    );

    let mut stopped: Option<String> = None;
    for i in 0..limit {
        match runner.advance() {
            Ok(_) => {}
            Err(e) => {
                println!("ADVANCE_ERR i={i}: {e}");
                stopped = Some(e);
                break;
            }
        }
        if i % interval == 0 || i == limit - 1 {
            let report = runner.title_boot_report();
            let poll = poll_byte(&mut runner);
            let drive = runner.machine.drive();
            println!(
                "i={i} poll=0x{poll:02x} frames={} instr={} medium_reads={:?} drive_op={:?} data={} status={} stopped={:?}",
                report.frames,
                report.instructions,
                report.medium_reads,
                drive.pending_operation(),
                drive.data_pending(),
                drive.status_pending(),
                report.stopped,
            );
        }
    }
    let report = runner.title_boot_report();
    let poll = poll_byte(&mut runner);
    println!("FINAL poll=0x{poll:02x} {report:?}");
    if stopped.is_none() {
        println!("NO_STOP after {limit} advances");
    }
    Ok(())
}
