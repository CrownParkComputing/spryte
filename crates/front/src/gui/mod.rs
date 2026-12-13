// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Support modules for the `retro3do-gui` visual front end.
//!
//! Host UI, 3D scene rendering, GPU upscaling, procedural case/boot artwork,
//! gamepad input and bundled clean-room documentation live here so the GUI
//! binary can stay focused on layout and state transitions.

use retro3do_core::pbus::{Pad, Stick};

pub mod android_pad;
pub mod app;
#[cfg(not(target_os = "android"))]
mod audio;
pub mod automation;
pub mod boot_logo;
pub mod case_art;
pub mod config;
pub mod debug;
pub mod entry;
pub mod fz1_3d;
pub mod gpu_cels;
pub mod gpu_scale;
pub mod launcher;
pub mod machine;
pub mod playing_pipeline;
mod repaint_census;
pub mod script;
#[cfg(not(target_os = "android"))]
pub mod sdl_pad;
pub mod settings;
pub mod setup;
pub mod shelf;
pub mod touch_pad;
pub mod wiki;

/// Maximum number of daisy-chained 3DO control pads.
pub const MAX_PADS: u32 = 8;

/// The 11 buttons on a standard 3DO control pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum PadButton {
    Up = 0,
    Down,
    Left,
    Right,
    A,
    B,
    C,
    /// The "P" (Play/Pause) button.
    Play,
    /// The "X" (Stop) button.
    Stop,
    LeftShift,
    RightShift,
}

impl PadButton {
    pub const COUNT: u32 = 11;

    pub const ALL: [PadButton; 11] = [
        PadButton::Up,
        PadButton::Down,
        PadButton::Left,
        PadButton::Right,
        PadButton::A,
        PadButton::B,
        PadButton::C,
        PadButton::Play,
        PadButton::Stop,
        PadButton::LeftShift,
        PadButton::RightShift,
    ];

    pub fn from_index(index: u32) -> Option<Self> {
        Self::ALL.get(index as usize).copied()
    }

    pub const fn mask(self) -> u32 {
        1 << self as u32
    }
}

/// Convert a GUI `PadButton` bitmask into the core's `pbus::Pad` snapshot.
pub fn pad_from_mask(mask: u32) -> Pad {
    let down = |b: PadButton| mask & b.mask() != 0;
    let dx = i8::from(down(PadButton::Right)) - i8::from(down(PadButton::Left));
    let dy = i8::from(down(PadButton::Down)) - i8::from(down(PadButton::Up));
    let stick = match (dx, dy) {
        (0, -1) => Stick::Up,
        (0, 1) => Stick::Down,
        (-1, 0) => Stick::Left,
        (1, 0) => Stick::Right,
        (-1, -1) => Stick::UpLeft,
        (1, -1) => Stick::UpRight,
        (-1, 1) => Stick::DownLeft,
        (1, 1) => Stick::DownRight,
        _ => Stick::Centre,
    };
    Pad {
        stick,
        fire_1: down(PadButton::A),
        fire_2: down(PadButton::B),
        switch_1: down(PadButton::C) || down(PadButton::Play),
        switch_2: down(PadButton::Stop)
            || down(PadButton::LeftShift)
            || down(PadButton::RightShift),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_button_masks_are_distinct_and_roundtrip() {
        let mut seen = 0u32;
        for (idx, &btn) in PadButton::ALL.iter().enumerate() {
            assert_eq!(PadButton::from_index(idx as u32), Some(btn));
            assert_eq!(seen & btn.mask(), 0);
            seen |= btn.mask();
        }
        assert_eq!(seen, (1 << PadButton::COUNT) - 1);
        assert_eq!(PadButton::from_index(PadButton::COUNT), None);
    }

    #[test]
    fn pad_from_mask_maps_directions_and_buttons() {
        let pad =
            pad_from_mask(PadButton::Up.mask() | PadButton::Right.mask() | PadButton::A.mask());
        assert_eq!(pad.stick, Stick::UpRight);
        assert!(pad.fire_1);
        assert!(!pad.fire_2);
        assert!(!pad.switch_1);
        assert!(!pad.switch_2);
    }
}
