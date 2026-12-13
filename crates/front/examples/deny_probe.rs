// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: where is the CPU when a denied expansion access stops the machine?

use std::io::Write;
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
    let rom_path = PathBuf::from(args.next().ok_or("usage: deny_probe <rom> <disc>")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage: deny_probe <rom> <disc>")?);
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
    runner.machine.set_access_trace(true);
    let mut last_pending = None;
    let mut steps = 0u64;
    let mut restarts = 0u32;
    let mut hist = std::collections::HashMap::new();
    let mut pcf = std::io::BufWriter::new(std::fs::File::create("pctrace.txt").unwrap());
    loop {
        let run = runner.machine.run(1);
        steps += 1;
        let pending = runner.machine.drive().pending_operation();
        if pending != last_pending {
            println!(
                "step {steps}: pc={:08x} pending {pending:?} packet={:?}",
                runner.machine.cpu.instruction_address(),
                runner
                    .machine
                    .drive()
                    .pending_command()
                    .map(|c| c.bytes.to_vec())
            );
            last_pending = pending;
        }
        if let Err(error) = runner.service_drive() {
            println!("service_drive: {error} at step {steps}");
            break;
        }
        let pc = runner.machine.cpu.instruction_address();
        if pc == 0 && steps > 3_000_000 {
            println!("restart-or-vector pc={pc:08x} at step {steps}");
            restarts += 1;
            if restarts > 2 {
                break;
            }
        }
        if (0x200..0x400).contains(&pc) && steps > 3_000_000 {
            println!("dipir-slot pc={pc:08x} at step {steps}");
        }
        if steps > 37_076_000 && steps <= 38_200_000 {
            pcf.write_fmt(format_args!("{pc:08x}\n")).ok();
        }
        if pc == 8 && steps > 37_000_000 && steps < 200_000_000 {
            let dram = &runner.machine.board.chips.dram;
            let lr = runner.machine.cpu.register(14) as usize;
            let ins = if lr >= 4 && lr + 4 <= dram.len() {
                u32::from_le_bytes(dram[lr - 4..lr].try_into().unwrap())
            } else {
                0
            };
            let r0 = runner.machine.cpu.register(0);
            println!(
                "swi step={steps} lr={lr:08x} ins={ins:08x} r0={r0:08x} r1={:08x}",
                runner.machine.cpu.register(1)
            );
        }
        if steps > 37_075_000 && steps <= 44_000_000 {
            *hist.entry(pc).or_insert(0u64) += 1;
        }
        if steps == 200_000_000 {
            let mut v: Vec<_> = hist.iter().collect();
            v.sort_by_key(|e| std::cmp::Reverse(*e.1));
            for (p, c) in v.iter().take(40) {
                println!("hist {p:08x}: {c}");
            }
            let dram = &runner.machine.board.chips.dram;
            std::fs::write("dram_idle.bin", dram).expect("dram dump");
            println!("dram dumped at step {steps}");
            break;
        }
        if matches!(
            pc,
            0x2880c | 0x28818 | 0x2883c | 0x28844 | 0x287d4 | 0x28850
        ) && steps < 2_000_000_000
        {
            let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
            let dram = &runner.machine.board.chips.dram;
            let r6 = regs[6] as usize;
            let arg: Vec<u8> = (0..48).map(|i| *dram.get(r6 + i).unwrap_or(&0)).collect();
            let r5 = regs[5] as usize;
            let tab: Vec<u32> = (0..8)
                .map(|i| {
                    let a = r5 + i * 4;
                    if a + 4 <= dram.len() {
                        u32::from_le_bytes(dram[a..a + 4].try_into().unwrap())
                    } else {
                        0
                    }
                })
                .collect();
            println!("giveup-ctx pc={pc:08x} step={steps} r0={:08x} r4={} r5={:08x} r6={:08x} tab={tab:08x?} arg={:?}",
                regs[0], regs[4], regs[5], regs[6], String::from_utf8_lossy(&arg));
        }
        if steps.is_multiple_of(20_000_000) {
            println!("step {steps}: pc={pc:08x}");
        }
        if steps.is_multiple_of(5_000_000) {
            for rec in runner.machine.drain_access_trace() {
                if (0x0340_0500..0x0340_0600).contains(&rec.address) {
                    println!("  {rec:?}");
                }
            }
        }
        if run.stopped.is_some() {
            use retro3do_core::machine::{ResetClock, Stop};
            if run.stopped == Some(Stop::ResetHeld) {
                runner.machine.advance_reset(ResetClock::Mclk, 4);
                runner.machine.advance_reset(ResetClock::Tick, 4);
                let rel = runner.machine.release_reset();
                println!("reset released: {rel:?} at step {steps}");
                continue;
            }
            let pc = runner.machine.cpu.instruction_address();
            println!(
                "stopped: {:?} pc={pc:08x} pending={:?}",
                run.stopped,
                runner.machine.drive().pending_operation()
            );
            println!("trace tail:");
            for rec in runner.machine.access_trace().iter().rev().take(12) {
                println!("  {rec:?}");
            }
            let dram = &runner.machine.board.chips.dram;
            for a in ((pc as usize).saturating_sub(0x40)..(pc as usize) + 0x40).step_by(4) {
                if a + 4 <= dram.len() {
                    let w = u32::from_le_bytes(dram[a..a + 4].try_into().unwrap());
                    println!("  {a:08x}: {w:08x}");
                }
            }
            let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
            println!("regs={regs:08x?}");
            break;
        }
    }
    Ok(())
}
