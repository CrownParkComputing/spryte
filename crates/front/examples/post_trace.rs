// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: which POST sub-test fails, and with what values. Headless.
//! Usage: post_trace <rom> <disc>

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
    let rom_path = PathBuf::from(args.next().ok_or("usage")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage")?);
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

    // (pc, label) — report r0/r1 and key memory when first hit.
    let watch: [(u32, &str); 10] = [
        (0x0300041c, "cel-kick returned (r0: 1=idle-ok 0=timeout)"),
        (0x03000430, "vram compare [0x210000] vs const"),
        (0x03000438, "cel test PASS"),
        (0x03000440, "cel test FAIL"),
        (0x03000458, "vdl poll1 returned (r0: 1=beam-ok 0=timeout)"),
        (0x03000470, "vdl poll2 returned"),
        (0x03000488, "vdl test FAIL"),
        (0x3000620_u32, "dspp/beam test PASS"),
        (0x03000628, "dspp/beam test FAIL"),
        (0x03000780, "final cel recheck returned"),
    ];
    let mut seen = [false; 10];
    let mut count = 0u64;
    while count < 40_000_000 {
        let pc = runner.machine.cpu.instruction_address();
        for (idx, (addr, label)) in watch.iter().enumerate() {
            if pc == *addr && !seen[idx] {
                seen[idx] = true;
                let r0 = runner.machine.cpu.register(0);
                let r1 = runner.machine.cpu.register(1);
                let r2 = runner.machine.cpu.register(2);
                println!("instr {count}: {label} r0={r0:08x} r1={r1:08x} r2={r2:08x}");
                if pc == 0x03000430 {
                    let dram = &runner.machine.board.chips.dram;
                    let vram = runner.machine.board.chips.vram();
                    let at = |a: usize| -> u32 {
                        if a + 4 <= vram.len() {
                            u32::from_le_bytes(vram[a..a + 4].try_into().unwrap())
                        } else {
                            0xdead
                        }
                    };
                    println!("   vram[0x100000..]=(le) {:08x} {:08x}; dram0x210000?? len dram {} vram {}",
                        at(0x100000), at(0x100004), dram.len(), vram.len());
                }
            }
        }
        if pc == 0x030001d8 {
            println!("instr {count}: bootfail loop reached");
            break;
        }
        let result = runner.machine.run(1);
        if result.stopped.is_some() {
            println!("stopped at instr {count}: {:?}", result.stopped);
            break;
        }
        runner.service_drive()?;
        count += 1;
    }
    Ok(())
}
