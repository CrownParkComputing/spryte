// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: boot a retail title and print selected guest DRAM words.
//! Usage: dram_peek <rom> <disc> [advances] <hex-addr> [hex-addr ...]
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
            .ok_or("usage: dram_peek <rom> <disc> [adv] addr...")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: dram_peek <rom> <disc> [adv] addr...")?,
    );
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1500);
    let addrs: Vec<u32> = std::env::args()
        .skip(4)
        .filter_map(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .collect();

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
    let dram = &runner.machine.board.chips.dram;
    {
        let clio = &mut runner.machine.board.chips.clio;
        println!("xbus error: {:?}", clio.xbus_mut().error());
        println!(
            "device0 pending: {:?}",
            clio.xbus_mut().device0_mut().pending()
        );
        println!(
            "device0 poll: 0x{:02x}",
            clio.xbus_mut().device0_mut().host_poll()
        );
        let drive = clio.xbus_mut().device0_mut().drive();
        println!(
            "drive: pending={:?} data={} status={} free={}",
            drive.pending_operation(),
            drive.data_pending(),
            drive.status_pending(),
            drive.free_buffer_bytes()
        );
    }
    for a in addrs {
        let at = a as usize;
        let word = dram
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .unwrap_or(0);
        println!("dram[{a:08x}] = {word:08x}");
    }
    Ok(())
}
