// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: single-step the guest and print the repeating call pattern.
//! Usage: pctrace <rom> <disc> [advances] [steps]
//! Headless; writes nothing into the repository.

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
            .ok_or("usage: pctrace <rom> <disc> [adv] [steps]")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: pctrace <rom> <disc> [adv] [steps]")?,
    );
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1500);
    let steps: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(4000);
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
    for _ in 0..limit {
        runner.advance()?;
    }
    let mut trace: Vec<(u32, u32)> = Vec::with_capacity(steps as usize);
    for _ in 0..steps {
        let pc = runner.machine.cpu.instruction_address();
        let lr = runner.machine.cpu.register(14);
        trace.push((pc, lr));
        let r = runner.machine.run(1);
        if r.stopped.is_some() {
            println!("stopped: {:?}", r.stopped);
            break;
        }
    }
    // Collapse the trace into the repeating pattern: print the last 240
    // entries, which cover several repetitions of the loop body.
    let tail = trace.len().saturating_sub(240);
    for (pc, lr) in &trace[tail..] {
        println!("pc={pc:08x} lr={lr:08x}");
    }
    Ok(())
}
