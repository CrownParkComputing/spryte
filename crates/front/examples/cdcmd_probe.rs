// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: the CD command stream a guest issues, with the advance at
//! which each command was sent, plus the drive state and a PC histogram.
//!
//! Usage: cdcmd_probe <rom> <disc> <advances> [window_instructions]
//!
//! Headless; writes nothing into the repository.

use std::collections::HashMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::{Revision, CLIO_ADDR};
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

const CMDSTAT: u32 = CLIO_ADDR + 0x580;
const POLL: u32 = CLIO_ADDR + 0x540;

fn op_name(code: u8) -> &'static str {
    match code {
        0x01 => "Seek",
        0x02 => "SpinUp",
        0x03 => "SpinDown",
        0x04 => "Diagnostics",
        0x05 => "NoOperation",
        0x06 => "DrawerOpen",
        0x07 => "DrawerClose",
        0x08 => "Abort",
        0x09 => "ModeSet",
        0x0a => "Reset",
        0x0b => "Flush",
        0x10 => "ReadData",
        0x80 => "DataPathCheck",
        0x82 => "ReadError",
        0x83 => "ReadIdentification",
        0x84 => "ModeSense",
        0x85 => "ReadCapacity",
        0x86 => "ReadHeader",
        0x87 => "ReadSubQ",
        0x88 => "ReadUpc",
        0x89 => "ReadIsrc",
        0x8a => "ReadDiscCode",
        0x8b => "ReadDiscInformation",
        0x8c => "ReadToc",
        0x8d => "ReadSessionInformation",
        _ => "unknown",
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(
        args.next()
            .ok_or("usage: cdcmd_probe <rom> <disc> <advances>")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: cdcmd_probe <rom> <disc> <advances>")?,
    );
    let advances: u64 = args
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("usage: cdcmd_probe <rom> <disc> <advances>")?;
    let window: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(200_000);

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
    let mut packet: Vec<u8> = Vec::with_capacity(7);
    let mut commands: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut poll_reads = 0u64;
    for advance in 0..advances {
        runner.advance()?;
        for rec in runner.machine.drain_access_trace() {
            if rec.write && (CMDSTAT..CMDSTAT + 0x40).contains(&rec.address) {
                packet.push(rec.value as u8);
                if packet.len() == 7 {
                    commands.push((advance, packet.clone()));
                    packet.clear();
                }
            } else if !rec.write && rec.address == POLL {
                poll_reads += 1;
            }
        }
    }
    runner.machine.set_access_trace(false);

    println!("poll reads: {poll_reads}; commands: {}", commands.len());
    for (advance, bytes) in &commands {
        let code = bytes[0];
        let m = bytes[1] as u64;
        let s = bytes[2] as u64;
        let f = bytes[3] as u64;
        let msf = (m * 60 + s) * 75 + f;
        let count = (bytes[4] as u64) << 16 | (bytes[5] as u64) << 8 | bytes[6] as u64;
        println!(
            "  adv={advance:5} {code:#04x} {:<20} msf={:02}:{:02}:{:02} lba={} count={} raw={:02x?}",
            op_name(code),
            m,
            s,
            f,
            msf.saturating_sub(150),
            count,
            bytes
        );
    }

    // PC histogram over a bounded window after the run.
    let mut histogram: HashMap<u32, u64> = HashMap::new();
    for _ in 0..window {
        let run = runner.machine.run(1);
        if run.stopped.is_some() {
            println!("stopped: {:?}", run.stopped);
            break;
        }
        *histogram
            .entry(runner.machine.cpu.instruction_address())
            .or_default() += 1;
    }
    let mut rows: Vec<_> = histogram.into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    println!("top PCs over {window} instructions:");
    for (pc, count) in rows.iter().take(25) {
        println!("  {pc:08x}  {count}");
    }
    let drive = runner.machine.drive();
    println!(
        "drive: op={:?} data_pending={} status_pending={} free={} medium_len={:?}",
        drive.pending_operation(),
        drive.data_pending(),
        drive.status_pending(),
        drive.free_buffer_bytes(),
        drive.medium_len()
    );
    println!(
        "poll=0x{:02x} frames={} instr={}",
        runner.machine.board.chips.clio.read(POLL) as u8,
        runner.title_boot_report().frames,
        runner.title_boot_report().instructions
    );
    Ok(())
}
