// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Running a title and saying what happened.
//!
//! Authority: SCOPE.md, C5 and C7; docs/compatibility.md, "What working
//! means for a title"; CLEAN-ROOM.md, section 6.
//!
//! The runner is the project's own measurement policy, not a corpus claim.
//! It boots the machine the way the launcher does — the same board, the same
//! ROM aperture, the same picture delivery — and then watches: how many
//! frames it drew, what it read from the disc, what it drew last, and why
//! it stopped. Every one of those is an observation, and a record keeps them.
//!
//! Two things are deliberately *not* claimed here. A captured frame shows that
//! something was drawn; it does not show that the title reached its own start
//! screen, and the runner does not say that it did. And the runner never
//! decides what the hardware does: it runs the core and reports.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::profile::Profile;
use retro3do_front::image::Image;

use crate::compare::Picture;

/// How long a measurement runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Completed frames to run before the measurement ends.
    pub frames: u64,
    /// A hard bound on instructions, so a machine that never completes a
    /// frame still ends the run.
    pub instructions: u64,
}

impl Budget {
    /// A budget of `frames` completed frames and `instructions` instructions.
    pub fn new(frames: u64, instructions: u64) -> Budget {
        Budget {
            frames,
            instructions,
        }
    }
}

impl Default for Budget {
    fn default() -> Self {
        Budget::new(300, 400_000_000)
    }
}

/// What one run of a title did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// The profile the run was made under.
    pub profile: Profile,
    /// Completed frames.
    pub frames: u64,
    /// Instructions the CPU attempted.
    pub instructions: u64,
    /// CPU cycles the run consumed.
    pub cycles: u64,
    /// Why the run ended early, if it did.
    pub stop: Option<String>,
    /// The last picture the machine drew.
    pub picture: Option<Picture>,
    /// Whether the picture changed between two completed frames.
    pub animated: bool,
    /// Bytes the program read from the disc.
    pub disc_bytes: u64,
}

impl Observation {
    /// A run that never happened, because the machine could not be set up.
    pub fn failed(profile: Profile, reason: impl Into<String>) -> Observation {
        Observation {
            profile,
            frames: 0,
            instructions: 0,
            cycles: 0,
            stop: Some(reason.into()),
            picture: None,
            animated: false,
            disc_bytes: 0,
        }
    }
}

/// A medium that counts what the program reads from it.
struct Counted {
    image: Image,
    bytes: Arc<AtomicU64>,
}

impl Read for Counted {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.image.read(buffer)?;
        self.bytes.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

impl Seek for Counted {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.image.seek(position)
    }
}

/// Boot the machine on `rom`, with `disc` mounted if there is one, and run it.
///
/// The board is the launcher's board: RED CLIO and MADAM, the default two
/// mebibytes of RAM and one of VRAM, a big-endian ARM and the machine's own
/// picture delivery. Nothing here interprets the ROM or the disc.
pub fn observe(
    profile: Profile,
    rom: &[u8],
    disc: Option<&Path>,
    budget: &Budget,
) -> Result<Observation, String> {
    let mut machine = Machine::new(profile, Revision::Red, 0x0102_0000, MemoryMap::default());
    machine.cpu.configuration.big_endian = true;
    machine.enable_picture();

    let disc_bytes = Arc::new(AtomicU64::new(0));
    if let Some(path) = disc {
        let image =
            Image::open(path).map_err(|error| format!("open disc {}: {error}", path.display()))?;
        machine
            .drive()
            .mount(Counted {
                image,
                bytes: Arc::clone(&disc_bytes),
            })
            .map_err(|error| format!("mount disc {}: {error}", path.display()))?;
    }

    let mut observation = Observation {
        profile,
        frames: 0,
        instructions: 0,
        cycles: 0,
        stop: None,
        picture: None,
        animated: false,
        disc_bytes: 0,
    };

    let start = machine
        .boot(rom)
        .map_err(|error| format!("boot the machine: {error}"))?;
    observation.instructions += start.instructions;
    observation.cycles += start.cycles;

    let mut previous: Option<String> = None;
    while observation.frames < budget.frames && observation.instructions < budget.instructions {
        let run = machine.run(1);
        observation.instructions += run.instructions;
        observation.cycles += run.cycles;
        if let Some(reason) = run.stopped {
            observation.stop = Some(format!("{reason:?}"));
            break;
        }
        observation.frames += run.frames;
        if let Some(frame) = machine.picture() {
            let picture = Picture::new(
                usize::from(frame.mode.width),
                frame.height,
                frame.pixels.to_vec(),
            );
            let digest = picture.digest();
            if previous.as_deref() != Some(digest.as_str()) {
                observation.animated = true;
            }
            previous = Some(digest);
            observation.picture = Some(picture);
        }
    }
    if observation.stop.is_none() && observation.instructions >= budget.instructions {
        observation.stop = Some(format!(
            "instruction budget of {} reached",
            budget.instructions
        ));
    }
    observation.disc_bytes = disc_bytes.load(Ordering::Relaxed);
    Ok(observation)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ROM that draws nothing: an endless loop of one instruction.
    ///
    /// Authority: the project's own measurement fixture, not a capture and not
    /// a model of any hardware ROM.
    fn spinning_rom() -> Vec<u8> {
        let mut rom = vec![0u8; 64];
        rom[..4].copy_from_slice(&0xe1a0_0000u32.to_be_bytes()); // MOV r0, r0
        rom
    }

    #[test]
    fn a_rom_that_never_draws_produces_no_picture() {
        //! Authority: SCOPE.md, C7; the project's own measurement policy.
        let observation = observe(
            Profile::Original,
            &spinning_rom(),
            None,
            &Budget::new(2, 1000),
        )
        .expect("the machine runs");
        assert_eq!(observation.frames, 0);
        assert!(observation.picture.is_none(), "no picture was drawn");
        assert!(!observation.animated);
        assert_eq!(observation.disc_bytes, 0);
        assert!(observation.instructions >= 1000);
    }

    #[test]
    fn the_instruction_budget_ends_a_run_that_draws_nothing() {
        //! Authority: SCOPE.md, C7; the project's own measurement policy.
        let observation = observe(
            Profile::Original,
            &spinning_rom(),
            None,
            &Budget::new(10, 500),
        )
        .expect("the machine runs");
        assert!(
            observation.stop.is_some(),
            "a run that cannot finish says so: {:?}",
            observation.stop
        );
        assert!(observation.instructions < 10_000, "the budget held");
    }

    #[test]
    fn both_profiles_run_the_same_rom() {
        //! Authority: CLEAN-ROOM.md, section 6; the project's own measurement policy.
        for profile in [Profile::Original, Profile::Optimised] {
            let observation =
                observe(profile, &spinning_rom(), None, &Budget::new(1, 100)).expect("runs");
            assert_eq!(observation.profile, profile);
        }
    }
}
