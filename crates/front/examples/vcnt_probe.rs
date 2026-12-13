// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: VCNT advancement rate vs instructions. Headless, no disc.
use retro3do_core::clio::{Revision, CLIO_ADDR};
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};
use std::num::{NonZeroU64, NonZeroUsize};

fn main() -> Result<(), String> {
    let rom_path = std::env::args()
        .nth(1)
        .ok_or("usage: vcnt_probe <rom> <disc>")?;
    let disc_path = std::env::args().nth(2).ok_or("usage")?;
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
    let mut last_v = 0u32;
    let mut transitions = 0u64;
    for i in 0..2_000_000u64 {
        runner.machine.run(1);
        runner.service_drive()?;
        let v = runner.machine.board.chips.clio.read(CLIO_ADDR + 0x34);
        if v != last_v {
            transitions += 1;
            if transitions % 50 == 1 {
                println!("instr {i}: VCNT {last_v:x} -> {v:x}");
            }
            last_v = v;
        }
    }
    println!("total VCNT transitions in 2M instructions: {transitions}");
    Ok(())
}
