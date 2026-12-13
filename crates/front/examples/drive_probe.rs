// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: what happens to the pending drive command when serviced?

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(
        args.next()
            .ok_or("usage: drive_probe <rom> <disc> [advances]")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: drive_probe <rom> <disc> [advances]")?,
    );
    let advances: u32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(1200);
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
    for _ in 0..advances {
        runner.advance()?;
    }
    // Observe the drive state across further advances.
    for round in 0..40u32 {
        for _ in 0..25 {
            runner.advance()?;
        }
        let drive = runner.machine.drive();
        let op = drive.pending_operation();
        let cmd = drive.pending_command().map(|c| c.bytes.to_vec());
        println!(
            "round {} instr={} op={:?} cmd={:02x?} data_pending={} status_pending={} free={}",
            round,
            runner.instructions,
            op,
            cmd.unwrap_or_default(),
            drive.data_pending(),
            drive.status_pending(),
            drive.free_buffer_bytes()
        );
    }
    Ok(())
}
