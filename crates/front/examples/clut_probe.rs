// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: what the display's colour table holds while a title runs.
//! A title that draws through the CLUT needs it loaded; one that draws
//! direct colour does not touch it.
//! Usage: clut_probe <rom> <disc> [advances]

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::{ClutBank, Revision};
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom = PathBuf::from(args.next().ok_or("usage: clut_probe <rom> <disc> [adv]")?);
    let disc = PathBuf::from(args.next().ok_or("usage: clut_probe <rom> <disc> [adv]")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2000);

    let image = std::fs::read(&rom).map_err(|e| e.to_string())?;
    let disc = Disc::open(&disc).map_err(|e| e.to_string())?;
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
    runner.boot(&image, disc, Profile::Original)?;
    for _ in 0..limit {
        runner.advance()?;
    }

    let clio = &runner.machine.board.chips.clio;
    for bank in [ClutBank::Previous, ClutBank::Current] {
        let entries: Vec<[u8; 3]> = (0u8..32)
            .map(|pen| clio.clut_colour(bank, pen, false))
            .collect();
        let distinct: std::collections::BTreeSet<[u8; 3]> = entries.iter().copied().collect();
        let nonzero = entries.iter().filter(|c| **c != [0, 0, 0]).count();
        println!(
            "{bank:?}: {nonzero}/32 non-zero, {} distinct",
            distinct.len()
        );
        for (pen, c) in entries.iter().enumerate().take(16) {
            print!(" {pen:02}:{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
            if pen % 8 == 7 {
                println!();
            }
        }
        println!();
    }
    Ok(())
}
