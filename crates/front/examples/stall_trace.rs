// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: dump the guest state and bus traffic at a boot stall.
//! Usage: stall_trace <rom> <disc> [advances] [code-dump-path]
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

fn clio_report(runner: &mut Runner, tag: &str) {
    let c = retro3do_core::clio::CLIO_ADDR;
    let clio = &mut runner.machine.board.chips.clio;
    let mut rd = |off: u32| -> u32 { clio.read(c + off) };
    println!(
        "{tag} clio: INT0EN={:08x} INT0PEND={:08x} INT1EN={:08x} INT1PEND={:08x} \
         VCNT={:x} AUDOUT={:x} DSPP_PC={:x} DSPP_GW={:x} SEM={:x} DMAREQEN={:x} \
         SLACK={:x} ADBIO={:x}",
        rd(0x48),
        rd(0x40),
        rd(0x68),
        rd(0x60),
        rd(0x34),
        rd(0x24),
        rd(0x17f4),
        rd(0x17fc),
        rd(0x17d0),
        rd(0x304),
        rd(0x220),
        rd(0x84),
    );
    let dsp = &runner.machine.board.chips.dsp;
    println!("{tag} dsp: pc={:04x} nr={:04x}", dsp.pc(), dsp.nrc());
    let drive = runner.machine.drive();
    println!(
        "{tag} drive: op={:?} cmd={:?}",
        drive.pending_operation(),
        drive.pending_command().map(|c| c.operation)
    );
    let (dma, next, status) = runner.machine.board.chips.cel_state();
    println!("{tag} cel: dma={dma:x?} next={next:x?} status={status:x}");
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(
        args.next()
            .ok_or("usage: stall_trace <rom> <disc> [advances] [code-dump]")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: stall_trace <rom> <disc> [advances] [code-dump]")?,
    );
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2500);
    let code_path = args.next().map(PathBuf::from);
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
    let report = runner.title_boot_report();
    println!(
        "AFTER {limit}: frames={} instr={} reads={:?} stopped={:?}",
        report.frames,
        report.instructions,
        report.medium_reads,
        runner.machine.stopped()
    );
    let pc = runner.machine.cpu.instruction_address();
    let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
    println!("cpu pc={pc:08x} regs={regs:08x?}");
    clio_report(&mut runner, "frozen");

    if let Some(path) = code_path {
        let lo = pc.saturating_sub(0x200) as usize;
        let hi = (pc + 0x200) as usize;
        let dram = &runner.machine.board.chips.dram;
        if hi <= dram.len() {
            std::fs::write(&path, &dram[lo..hi]).map_err(|e| e.to_string())?;
            println!(
                "code dump: {} pc offset={:#x}",
                path.display(),
                pc as usize - lo
            );
        }
    }

    // Bus traffic in the spin: which addresses and values are being polled?
    runner.machine.set_access_trace(true);
    for _ in 0..200_000u64 {
        let r = runner.machine.run(1);
        if r.stopped.is_some() {
            println!("stopped: {:?}", r.stopped);
            break;
        }
    }
    let mut tally: HashMap<(&'static str, u32, bool, u32), u64> = HashMap::new();
    for rec in runner.machine.drain_access_trace() {
        // Bucket the value into a page so a looping counter doesn't explode.
        let v = if rec.value > 0xff {
            rec.value & 0xffff_0000
        } else {
            rec.value
        };
        *tally
            .entry((dev_key(rec.device), rec.address, rec.write, v))
            .or_default() += 1;
    }
    let mut rows: Vec<_> = tally.into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    println!("top bus accesses:");
    for ((dev, addr, write, value), n) in rows.iter().take(24) {
        println!(
            "  {dev} {addr:08x} {} value={value:08x} x{n}",
            if *write { "W" } else { "R" }
        );
    }
    clio_report(&mut runner, "after-spin");
    Ok(())
}

fn dev_key(d: retro3do_core::memory::Device) -> &'static str {
    match d {
        retro3do_core::memory::Device::Dram => "dram",
        retro3do_core::memory::Device::Vram => "vram",
        retro3do_core::memory::Device::Rom => "rom",
        retro3do_core::memory::Device::Clio => "clio",
        retro3do_core::memory::Device::Madam => "madam",
        retro3do_core::memory::Device::Sport => "sport",
        retro3do_core::memory::Device::Nvram => "nvram",
        _ => "other",
    }
}
