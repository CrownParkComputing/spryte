// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Comparing two captures of the same machine.
//!
//! Authority: CLEAN-ROOM.md, section 6 ("Two profiles, one codebase");
//! docs/compatibility.md, "Declared enhanced presentation".
//!
//! The comparison is between *source* pictures: the hardware's own pixels,
//! at the hardware's own size, before any presentation. The Optimised
//! profile is allowed to present a larger picture, and that difference is
//! declared; it is not allowed to draw a different picture. So the test is
//! whether the two profiles produced the same source frame, pixel for pixel.

use crate::digest;

/// A captured frame: RGB8 code values, row-major, at the source size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 3]>,
}

impl Picture {
    /// A picture of `width` by `height` pixels.
    pub fn new(width: usize, height: usize, pixels: Vec<[u8; 3]>) -> Self {
        Self {
            width,
            height,
            pixels,
        }
    }

    /// The picture's bytes, row-major.
    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.pixels.len() * 3);
        for pixel in &self.pixels {
            bytes.extend_from_slice(pixel);
        }
        bytes
    }

    /// The SHA-256 of the picture's bytes.
    pub fn digest(&self) -> String {
        digest::hex(&self.bytes())
    }
}

/// How two captures differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    /// The same picture, pixel for pixel.
    Identical,
    /// The same size, different pixels.
    Pixels {
        differing: usize,
        /// The first differing pixel, as (x, y).
        first: (usize, usize),
    },
    /// Different sizes: the profiles did not even agree on the picture.
    Geometry {
        original: (usize, usize),
        optimised: (usize, usize),
    },
}

impl Difference {
    /// Whether the two captures are the same picture.
    pub fn is_identical(&self) -> bool {
        matches!(self, Difference::Identical)
    }
}

/// Compare the original profile's picture with the optimised profile's.
///
/// A difference in geometry is reported before any pixel comparison: two
/// pictures of different sizes cannot be compared pixel for pixel, and
/// saying so is more useful than counting the pixels that happen to overlap.
pub fn compare(original: &Picture, optimised: &Picture) -> Difference {
    if original.width != optimised.width || original.height != optimised.height {
        return Difference::Geometry {
            original: (original.width, original.height),
            optimised: (optimised.width, optimised.height),
        };
    }
    let mut differing = 0;
    let mut first = None;
    for index in 0..original.pixels.len().min(optimised.pixels.len()) {
        if original.pixels[index] != optimised.pixels[index] {
            differing += 1;
            if first.is_none() {
                let width = original.width.max(1);
                first = Some((index % width, index / width));
            }
        }
    }
    if differing == 0 && original.pixels.len() == optimised.pixels.len() {
        Difference::Identical
    } else {
        Difference::Pixels {
            differing,
            first: first.unwrap_or((0, 0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize, pixels: Vec<[u8; 3]>) -> Picture {
        Picture::new(width, height, pixels)
    }

    #[test]
    fn the_same_pixels_are_identical() {
        //! Authority: CLEAN-ROOM.md, section 6; the project's own comparison.
        let left = picture(2, 2, vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]);
        let right = picture(2, 2, vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]);
        assert_eq!(compare(&left, &right), Difference::Identical);
        assert!(compare(&left, &right).is_identical());
        assert_eq!(left.digest(), right.digest());
    }

    #[test]
    fn a_different_pixel_is_reported_with_its_position() {
        //! Authority: CLEAN-ROOM.md, section 6; the project's own comparison.
        let left = picture(2, 2, vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]);
        let mut changed = left.clone();
        changed.pixels[3] = [0, 0, 0];
        assert_eq!(
            compare(&left, &changed),
            Difference::Pixels {
                differing: 1,
                first: (1, 1)
            }
        );
        assert_ne!(left.digest(), changed.digest());
    }

    #[test]
    fn a_different_size_is_reported_before_the_pixels() {
        //! Authority: CLEAN-ROOM.md, section 6; the project's own comparison.
        let left = picture(2, 2, vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]);
        let right = picture(4, 2, vec![[0; 3]; 8]);
        assert_eq!(
            compare(&left, &right),
            Difference::Geometry {
                original: (2, 2),
                optimised: (4, 2)
            }
        );
    }
}
