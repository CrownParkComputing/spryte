// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: write the machine's VRAM to a file after a run, so a host
//! can test how the picture is laid out in it.
//! Usage: vram_dump <rom> <disc> <advances> <out>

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
    let rom = PathBuf::from(
        args.next()
            .ok_or("usage: vram_dump <rom> <disc> <adv> <out>")?,
    );
    let disc = PathBuf::from(
        args.next()
            .ok_or("usage: vram_dump <rom> <disc> <adv> <out>")?,
    );
    let limit: u64 = args
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("usage: vram_dump <rom> <disc> <adv> <out>")?;
    let out = PathBuf::from(
        args.next()
            .ok_or("usage: vram_dump <rom> <disc> <adv> <out>")?,
    );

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
    if let Some([previous, current]) = runner.machine.scanout_pointers() {
        println!("display is fetching from previous={previous:#010x} current={current:#010x}");
    } else {
        println!("no picture");
    }
    let vram = runner.machine.board.chips.vram();
    std::fs::write(&out, vram).map_err(|e| e.to_string())?;
    println!("wrote {} bytes of VRAM to {}", vram.len(), out.display());
    Ok(())
}
