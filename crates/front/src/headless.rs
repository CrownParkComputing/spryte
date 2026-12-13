// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Batch verification entry point shared by the CLI and GUI binaries. Same
//! machine construction and same shell as the windowed path; only the host
//! that receives frames differs.

use std::num::NonZeroU64;
use std::path::Path;

use crate::shell::{self, Options, Runner};

/// Run `frames` presented frames without opening a window, writing PPM
/// captures into `output`.
pub fn run(
    rom: &Path,
    disc: &Path,
    output: &Path,
    frames: Option<NonZeroU64>,
    options: Options,
) -> Result<(), String> {
    // The same construction the windowed path uses: one machine, one board
    // choice, one byte order, so a batch capture is evidence about the GUI.
    let mut runner = Runner::new(options.profile);
    let mut options = options;
    options.scale = options.scale.max(1);
    shell::launch_headless(&mut runner, rom, disc, options, output, frames)
}
