// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: where does the CPU spend its time at a chosen point of a boot?
//! Reports a PC histogram split by memory region (application code below the
//! OS image, OS kernel above it) plus the top individual addresses.
//!
//! Usage: apphist <rom> <disc> <advance_at_which_to_look> [window_instructions]

use std::collections::HashMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

const APP_BASE: u32 = 0x7_0000;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(
        args.next()
            .ok_or("usage: apphist <rom> <disc> <adv> [win]")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: apphist <rom> <disc> <adv> [win]")?,
    );
    let at: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(500);
    let window: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(500_000);
    let dump = args.next();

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
    for _ in 0..at {
        runner.advance()?;
    }
    let report = runner.title_boot_report();
    println!(
        "at advance {at}: frames={} instr={} stopped={:?}",
        report.frames, report.instructions, report.stopped
    );
    if let Some(path) = &dump {
        std::fs::write(path, &runner.machine.board.chips.dram).map_err(|e| e.to_string())?;
        println!("wrote dram to {path}");
    }

    let mut histogram: HashMap<u32, u64> = HashMap::new();
    let mut region = [0u64; 4];
    for _ in 0..window {
        let run = runner.machine.run(1);
        // Keep the CD host servicing the drive while sampling, exactly as
        // Runner::advance does; otherwise the guest stalls on a pending read
        // and the histogram shows an artifact instead of the real hot spots.
        runner.service_drive()?;
        if run.stopped.is_some() {
            println!("stopped: {:?}", run.stopped);
            break;
        }
        let pc = runner.machine.cpu.instruction_address();
        *histogram.entry(pc).or_default() += 1;
        region[if pc >= APP_BASE { 0 } else { 1 }] += 1;
    }
    println!(
        "window {window}: app(>=0x{APP_BASE:x})={} other={}",
        region[0], region[1]
    );
    let mut rows: Vec<_> = histogram.into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    for (pc, count) in rows.iter().take(12) {
        println!("  {pc:08x}  {count}");
    }
    println!("app-region hot PCs:");
    for (pc, count) in rows.iter().filter(|(pc, _)| *pc >= APP_BASE).take(12) {
        println!("  {pc:08x}  {count}");
    }
    Ok(())
}
