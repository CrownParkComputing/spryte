// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// Original host code; no earlier emulator implementation read or adapted.

//! The one place the launcher window is opened, shared by the desktop
//! `retro3do-gui` binary and the iOS static library (`crates/spryte-ios`).

use eframe::egui;

use crate::gui::app::GuiApp;
use crate::gui::config::Config;

/// Window and surface options. Desktop presents without waiting for vertical
/// blank so the paced emulator loop sets the rhythm; iOS must present on the
/// display link, since a Metal layer has no free-running mode worth having.
pub fn native_options() -> eframe::NativeOptions {
    let present_mode = if cfg!(target_os = "ios") {
        wgpu::PresentMode::AutoVsync
    } else {
        wgpu::PresentMode::AutoNoVsync
    };
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 720.0]),
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            surface: eframe::egui_wgpu::SurfaceConfig {
                present_mode,
                ..eframe::egui_wgpu::SurfaceConfig::HIGH_THROUGHPUT
            },
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Open the launcher with `cfg` and run it until the window closes. On iOS
/// the event loop never returns: winit owns `UIApplicationMain`.
pub fn run(title: &str, cfg: Config) -> eframe::Result {
    eframe::run_native(
        title,
        native_options(),
        Box::new(move |cc| Ok(Box::new(GuiApp::new(Some(cc), cfg)))),
    )
}
