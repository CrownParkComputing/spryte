// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// Original host code; no earlier emulator implementation read or adapted.
//
//! egui launcher for the clean-room core. With no arguments the launcher
//! opens with its remembered configuration; `--library` overrides the
//! library folder for this run, and `--resolve` prints the artwork report
//! instead of opening a window.

use retro3do_front::gui::config::{self, Config};

fn main() -> eframe::Result {
    let cfg = match Config::from_args() {
        Ok(cfg) => cfg,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if cfg.resolve {
        config::resolve_report(&cfg);
        std::process::exit(0);
    }
    retro3do_front::gui::entry::run("cleanroom-3do", cfg)
}
