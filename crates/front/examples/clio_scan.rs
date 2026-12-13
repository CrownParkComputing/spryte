// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: tally every CLIO register the guest touches during a boot.
//! Usage: clio_scan <rom> <disc> [advances]
//! Headless; writes nothing into the repository.

use std::collections::BTreeMap;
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
    let rom_path = PathBuf::from(args.next().ok_or("usage: clio_scan <rom> <disc> [adv]")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage: clio_scan <rom> <disc> [adv]")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1500);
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
    let mut reads: BTreeMap<u32, u64> = BTreeMap::new();
    let mut writes: BTreeMap<u32, u64> = BTreeMap::new();
    let mut other: BTreeMap<u32, u64> = BTreeMap::new();
    for _ in 0..limit {
        runner.advance()?;
        for rec in runner.machine.drain_access_trace() {
            let off = rec.address & 0x3fff;
            if rec.address >= 0x0340_0000 && rec.address < 0x0340_4000 {
                if rec.write {
                    *writes.entry(off).or_default() += 1;
                } else {
                    *reads.entry(off).or_default() += 1;
                }
            } else {
                *other.entry(rec.address >> 12).or_default() += 1;
            }
        }
    }
    println!("CLIO reads:");
    for (off, n) in &reads {
        println!("  {off:04x} x{n}");
    }
    println!("CLIO writes:");
    for (off, n) in &writes {
        println!("  {off:04x} x{n}");
    }
    println!("other device pages (4KiB):");
    for (page, n) in &other {
        println!("  {page:08x} x{n}");
    }
    let report = runner.title_boot_report();
    println!("{report:?}");
    Ok(())
}
