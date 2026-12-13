// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: when does the boot ROM's watchdog-kick loop (0x030001d8)
//! first appear, relative to disc streaming? Headless.
//! Usage: bootfail_probe <rom> <disc> [advances]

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
    let rom_path = PathBuf::from(args.next().ok_or("usage: bootfail_probe <rom> <disc>")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage: bootfail_probe <rom> <disc>")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(3000);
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

    let mut in_loop_since: Option<u64> = None;
    let mut loop_instr = 0u64;
    let mut last_reads = 0u64;
    for i in 0..limit {
        match runner.advance() {
            Ok(_) => {}
            Err(e) => {
                println!("ADVANCE_ERR i={i}: {e}");
                break;
            }
        }
        let pc = runner.machine.cpu.instruction_address();
        let in_loop = (0x030001d8..=0x030001e0).contains(&pc);
        let report = runner.title_boot_report();
        if in_loop && in_loop_since.is_none() {
            in_loop_since = Some(i);
            loop_instr = report.instructions;
            println!(
                "i={i}: ENTER watchdog loop; instr={} medium_reads={:?} frames={}",
                report.instructions, report.medium_reads, report.frames
            );
        }
        if !in_loop && in_loop_since.is_some() {
            println!("i={i}: EXIT watchdog loop (instr={})", report.instructions);
            in_loop_since = None;
        }
        if report.medium_reads.bytes != last_reads {
            println!(
                "i={i}: medium reads {} -> {} (in_loop={})",
                last_reads, report.medium_reads.bytes, in_loop
            );
            last_reads = report.medium_reads.bytes;
        }
    }
    let report = runner.title_boot_report();
    println!(
        "FINAL instr={} medium_reads={:?} frames={} loop_entered_at={:?} loop_instr={}",
        report.instructions, report.medium_reads, report.frames, in_loop_since, loop_instr
    );
    Ok(())
}
