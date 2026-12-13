// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// Original host code; no earlier emulator implementation read or adapted.

//! The Spryte iOS app's Rust entry point.
//!
//! The Xcode shell (`ios/`) has a four-line C `main` that calls
//! [`spryte_main`]. winit, under eframe, then takes over `UIApplicationMain`
//! and owns the window, touch and the run loop; SDL3 is initialised without its
//! video subsystem and supplies audio output and game-controller input only.

use retro3do_front::gui::config::Config;
use retro3do_front::gui::entry;

/// Run the Spryte shelf. Never returns on iOS; returns a process exit code on
/// any other target, so the library can be exercised on a desktop.
#[no_mangle]
pub extern "C" fn spryte_main() -> i32 {
    // No command line on iOS: the library is Documents, set by the front end.
    let cfg = match Config::from_args_at(std::iter::empty(), &retro3do_front::gui::config::settings_path()) {
        Ok(cfg) => cfg,
        Err(message) => {
            eprintln!("{message}");
            return 2;
        }
    };
    match entry::run("Spryte", cfg) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("spryte: {error}");
            1
        }
    }
}
