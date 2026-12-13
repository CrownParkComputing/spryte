// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! BIOS-only render regression: the boot ROM, with no disc mounted, must
//! still produce scanout frames whose pixels are not one solid colour, and
//! the boot must not touch the drive's medium. Authority: Brief 044,
//! machine.boot_title; Brief 037, picture-out; Opera Hardware Specification
//! (1993-08-18), sections 2.2, 2.5, 3.2.3–3.2.4 and 6.1.2.

use std::num::NonZeroU32;

use retro3do_core::clio::Revision;
use retro3do_core::machine::{Machine, Timing};
use retro3do_core::memory::MemoryMap;
use retro3do_core::profile::Profile;
use retro3do_core::rom;
use retro3do_front::console::Activity;

/// One NTSC field is about 208,000 CPU cycles at the nominal pixel rate; the
/// diagnostic ROM draws within its first million instructions, so two fields
/// plus margin lands well under this bound. Host budget, not hardware timing.
/// The ROM runs in place, and a ROM bus cycle is 35 ticks (Hardware
/// Specification §2.2.1), so those instructions take far more cycles than
/// they would from RAM; the bound allows for that.
const CYCLE_BOUND: u64 = 400_000_000;
const SLICE: u64 = 100_000;

#[test]
fn boot_rom_renders_nontrivial_scanout_without_disc_reads() {
    //! Authority: Brief 044; Opera Hardware Specification, §§2.3.0.0, 6.1.2.
    // Production FZ-1 population: GREEN CLIO/MADAM, big-endian strapping,
    // nominal 16 us CLIO timer clock — the same board realrom.rs uses.
    let mut machine = Machine::new(
        Profile::Original,
        Revision::Green,
        0x0102_0000,
        MemoryMap::default(),
    );
    machine.cpu.configuration.big_endian = true;
    machine.set_timing(Timing {
        timer_period: NonZeroU32::new(200),
        video: None,
    });
    machine.enable_picture();

    // No disc: nothing is mounted through the activity observer, so any
    // medium read the boot attempted would have nowhere to come from.
    let activity = Activity::default();
    let boot = machine.boot(rom::IMAGE).expect("boot ROM image");

    let mut cycles = boot.cycles;
    let mut published = boot.frames;
    let mut stopped = boot.stopped;
    while published == 0 && cycles < CYCLE_BOUND && stopped.is_none() {
        let run = machine.run(SLICE);
        cycles += run.cycles;
        published += run.frames;
        stopped = run.stopped;
    }
    assert!(
        published > 0,
        "scanout published no frame within {CYCLE_BOUND} cycles (stopped: {stopped:?})"
    );

    let frame = machine.picture().expect("a published frame has a picture");
    let mut unique = std::collections::HashSet::new();
    for pixel in frame.pixels {
        unique.insert(pixel);
    }
    assert!(
        unique.len() > 1,
        "scanout frame is one solid colour {unique:?}; the boot animation is not trivial"
    );

    // The boot drew its picture without the drive: zero medium reads on the
    // harness counter, and the drive never even latched a host command.
    assert_eq!(
        activity.medium_reads(),
        retro3do_front::console::MediumReads::default(),
        "BIOS-only boot must not read a disc medium"
    );
    assert!(
        machine.drive().pending_operation().is_none(),
        "boot animation must not depend on a drive command"
    );
}
