// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: report the CPU registers at chosen instruction addresses,
//! so the arguments a guest passes to a kernel routine can be read directly.
//!
//! Usage: watchpc <rom> <disc> <advance> <window> <pc> [<pc> ...]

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
            .ok_or("usage: watchpc <rom> <disc> <adv> <win> <pc>...")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: watchpc <rom> <disc> <adv> <win> <pc>...")?,
    );
    let at: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(500);
    let window: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(200_000);
    let mut watch: Vec<u32> = Vec::new();
    let dump = std::env::var("REA_DUMP").ok();
    for a in args {
        let v = u32::from_str_radix(a.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
        watch.push(v);
    }
    if watch.is_empty() {
        return Err("no watch addresses".to_string());
    }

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
    let mut counts: Vec<(u32, u64)> = watch.iter().map(|&w| (w, 0)).collect();
    for _ in 0..window {
        let run = runner.machine.run(1);
        if run.stopped.is_some() {
            println!("stopped: {:?}", run.stopped);
            break;
        }
        let pc = runner.machine.cpu.instruction_address();
        for (slot, &w) in watch.iter().enumerate() {
            if pc == w {
                let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
                if counts[slot].1 == 0 {
                    if let Some(path) = &dump {
                        std::fs::write(path, &runner.machine.board.chips.dram)
                            .map_err(|e| e.to_string())?;
                        println!("wrote dram to {path}");
                    }
                }
                if counts[slot].1 < 3 {
                    println!(
                        "pc={w:08x} hit#{} lr={:08x} r0={:08x} r1={:08x} r2={:08x} r3={:08x} r4={:08x} r12={:08x} sp={:08x}",
                        counts[slot].1, regs[14], regs[0], regs[1], regs[2], regs[3], regs[4], regs[12], regs[13]
                    );
                }
                counts[slot].1 += 1;
            }
        }
    }
    for (w, c) in &counts {
        println!("watch {w:08x}: {c} hits");
    }
    Ok(())
}
