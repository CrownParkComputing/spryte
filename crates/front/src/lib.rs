// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 016, front.shell; Brief 029, front.image / front.playlist;
//! CLEAN-ROOM.md, section 6.
//! Authority: Brief 035, host.thread / host.frame / host.audio, operator clarification.
//! Host UI, worker and disc sources. Resolved scanout remains with the caller.
//! Authority: Brief 034, What the launcher does with it / The renderer.

pub mod battery;
pub mod console;
pub mod framegen;
pub mod gui;
pub mod headless;
pub mod host;
pub mod image;
pub mod playlist;
mod sdl;
pub mod shell;
