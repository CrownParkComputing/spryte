// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: dump guest state at a frozen boot spin loop.
//! Usage: stall_probe <rom> <disc> [advances]
//! Headless; writes nothing into the repository.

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

fn dump_state(runner: &Runner, tag: &str) {
    let cpu = &runner.machine.cpu;
    let regs: Vec<u32> = (0..16).map(|r| cpu.register(r)).collect();
    println!(
        "{tag} pc={:08x} regs={:08x?} stopped={:?}",
        cpu.instruction_address(),
        regs,
        runner.machine.stopped()
    );
    let dram = &runner.machine.board.chips.dram;
    let sp = regs[13] as usize;
    let mut hex = String::new();
    for i in 0..64 {
        let a = sp + i * 4;
        if a + 4 <= dram.len() {
            hex.push_str(&format!(
                " {:08x}",
                u32::from_be_bytes(dram[a..a + 4].try_into().unwrap())
            ));
        }
    }
    println!("{tag} stack[sp..sp+0x100]:{hex}");
    // Null-terminated ASCII strings on and just below the stack, and in the
    // 512 bytes around each pointer-looking register.
    let mut ranges: Vec<(usize, usize)> =
        vec![(sp.saturating_sub(0x200), (sp + 0x400).min(dram.len()))];
    for &r in &regs {
        let a = r as usize;
        if (0x1000..dram.len()).contains(&a) {
            ranges.push((a.saturating_sub(0x40), (a + 0x80).min(dram.len())));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for (lo, hi) in ranges {
        let mut start = None;
        for a in lo..=hi {
            let b = dram.get(a).copied().unwrap_or(0);
            if b.is_ascii_graphic() || b == b' ' {
                start.get_or_insert(a);
            } else {
                if let Some(s) = start.take() {
                    if a - s >= 5 {
                        let text = String::from_utf8_lossy(&dram[s..a]).to_string();
                        if seen.insert((s, text.clone())) {
                            println!("{tag} str@{s:08x}: {text:?}");
                        }
                    }
                }
            }
        }
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(
        args.next()
            .ok_or("usage: stall_probe <rom> <disc> [advances]")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: stall_probe <rom> <disc> [advances]")?,
    );
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2500);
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
    // Keep a bounded ring of the last xbus command bytes the guest wrote.
    runner.machine.set_access_trace(true);
    let mut cmds: std::collections::VecDeque<(u64, u64, u8)> =
        std::collections::VecDeque::with_capacity(256);
    for i in 0..limit {
        runner.advance()?;
        for rec in runner.machine.drain_access_trace() {
            if rec.write && rec.offset == 0x580 {
                if cmds.len() == 256 {
                    cmds.pop_front();
                }
                cmds.push_back((i, rec.cycle, rec.value as u8));
            }
        }
    }
    println!("last xbus command bytes (advance, cycle, byte):");
    for (i, cycle, byte) in cmds.iter().skip(cmds.len().saturating_sub(120)) {
        println!("  i={i} c={cycle} byte=0x{byte:02x}");
    }
    let report = runner.title_boot_report();
    println!(
        "AFTER {limit} advances: frames={} instr={} reads={:?} drive_op={:?}",
        report.frames,
        report.instructions,
        report.medium_reads,
        runner.machine.drive().pending_operation()
    );
    dump_state(&runner, "frozen");

    // Confirm the spin with a short PC histogram, breaking at the hottest PC
    // so the register/stack dump is taken inside the loop.
    let mut hist: HashMap<u32, u64> = HashMap::new();
    for _ in 0..500_000u64 {
        let r = runner.machine.run(1);
        if r.stopped.is_some() {
            println!("stopped: {:?}", r.stopped);
            break;
        }
        let pc = runner.machine.cpu.instruction_address();
        *hist.entry(pc).or_default() += 1;
    }
    let mut rows: Vec<_> = hist.into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    println!("top PCs:");
    for (pc, n) in rows.iter().take(8) {
        println!("  {pc:08x} {n}");
    }
    if let Some((pc, _)) = rows.first() {
        let hot = *pc;
        for _ in 0..200_000u64 {
            runner.machine.run(1);
            if runner.machine.cpu.instruction_address() == hot {
                break;
            }
        }
        dump_state(&runner, "at-hot");
    }
    Ok(())
}
