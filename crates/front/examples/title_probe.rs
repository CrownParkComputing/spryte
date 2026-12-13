// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Authority: Opera Hardware Specification (1993-08-18), section 6.1.2;
//! disc.rs, ISO/IEC 9660:1988; Brief 029, front.image; core::launch, host
//! test seam.
//!
//! Host demonstration, not additional hardware: mount a `.chd`/`.iso`/
//! `.bin`+`.cue` title image, resolve its "LaunchMe" entry and execute that
//! entry's own first instruction through `Machine::boot`. This is not a
//! DIPIR implementation; see core::launch for the honest limits of that
//! claim. The library/disc image is a read-only input; no contents are
//! interpreted beyond byte-exact filesystem resolution.

use retro3do_core::{
    clio::Revision, launch, machine::Machine, memory::MemoryMap, profile::Profile,
};
use retro3do_front::image::Image;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: title_probe <title.chd|.iso|.bin|.cue>")?;
    let image = Image::open(&path)?;
    // Production FZ-1 uses GREEN MADAM/CLIO (Opera Hardware Addresses,
    // sections 2.1 pp.8-10, 2.4 p.22), strapped big-endian (Opera
    // Hardware Specification, section 2.3.0.0).
    let mut machine = Machine::new(
        Profile::Original,
        Revision::Green,
        0x0102_0000,
        MemoryMap::default(),
    );
    machine.cpu.configuration.big_endian = true;
    let run = launch::boot_launch_me(&mut machine, image)?;
    println!(
        "{path}: LaunchMe executed instructions={}, cycles={}, pc={:08x}, stopped={:?}",
        run.instructions,
        run.cycles,
        machine.cpu.instruction_address(),
        run.stopped
    );
    Ok(())
}
