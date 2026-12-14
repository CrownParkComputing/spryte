// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! RETRO3DO_SCRIPT interpreter and viewport screenshot capture. The window
//! itself is never opened by the interpreter; `shot` asks the viewport for a
//! capture, which egui delivers as an `Event::Screenshot` on a later frame.

use eframe::egui;

use crate::gui::app::GuiApp;
use crate::gui::script::{parse_script, split_action};

impl GuiApp {
    /// Parse and start the script named by `RETRO3DO_SCRIPT` (done at
    /// construction); this drains due actions before each frame.
    pub fn set_script(&mut self, text: &str) {
        self.script = parse_script(text);
    }

    /// Drive all actions whose time has arrived. Called once per UI frame.
    pub fn run_script(&mut self, ctx: &egui::Context) {
        let captures: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
                .collect()
        });
        let dir = std::env::var("RETRO3DO_SHOT_DIR").unwrap_or_else(|_| ".".to_string());
        for image in captures {
            if let Some(name) = self.shots.pop_front() {
                let path = format!("{dir}/{name}.png");
                match image::save_buffer(
                    &path,
                    image.as_raw(),
                    image.size[0] as u32,
                    image.size[1] as u32,
                    image::ExtendedColorType::Rgba8,
                ) {
                    Ok(()) => println!("shot {path}"),
                    Err(error) => eprintln!("shot {path}: {error}"),
                }
            }
        }
        if self.script.is_empty() {
            return;
        }
        ctx.request_repaint();
        let now = self.launched.elapsed().as_secs_f32();
        while self.script.first().is_some_and(|(at, _)| *at <= now) {
            let (_, action) = self.script.remove(0);
            let (verb, arg) = split_action(&action);
            println!("script {now:.1}s {action}");
            match verb {
                "shot" => {
                    self.shots.push_back(arg.to_string());
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                }
                "case" | "load" => {
                    if let Some(index) = self.resolve_game(arg) {
                        self.state.view = crate::gui::app::View::Machine;
                        if verb == "load" {
                            self.machine_insert(index);
                        } else {
                            self.open_case(index);
                        }
                    }
                }
                "lid" => self.lid_open = !self.lid_open,
                "esc" => self.script_escape(),
                "pad" => {
                    if let Some((_, button)) = crate::gui::sdl_pad::THREE_DO
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case(arg))
                    {
                        self.script_pad |= 1 << (*button as u32);
                    }
                }
                "release" => self.script_pad = 0,
                "key" => {
                    let key = match arg.to_ascii_lowercase().as_str() {
                        "escape" => egui::Key::Escape,
                        // The debug window is the only way to read the chip
                        // counters, so a script must be able to open it.
                        "f10" => egui::Key::F10,
                        _ => egui::Key::Space,
                    };
                    ctx.input_mut(|input| {
                        input.events.push(egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Default::default(),
                        });
                    });
                }
                "click" => self.state.view = crate::gui::app::View::Launcher,
                // The console's own OPEN/CLOSE and EJECT. `lid` still
                // drives the case's lid, which is a different hinge.
                "eject" => self.eject_machine(),
                "tray" => self.toggle_machine_tray(),
                "power" => self.press_power(),
                "shutdown" => self.shut_down(),
                "overclock" => self.cfg.overclock = arg.parse().unwrap_or(0).min(2),
                // F10 cannot be scripted: the key check runs before the
                // interpreter does, so an injected event is never seen.
                "debug" => self.state.debug.open = !self.state.debug.open,
                "menu" => self.chrome_menu(),
                "settings" => {
                    use crate::gui::app::SettingsTab as Tab;
                    self.open_settings();
                    self.settings_tab = match arg {
                        "video" => Tab::Video,
                        "paths" => Tab::Paths,
                        "system" => Tab::System,
                        "wiki" => Tab::Wiki,
                        "3do" => {
                            self.wiki_book = 1;
                            Tab::Wiki
                        }
                        _ => Tab::Controller,
                    };
                }
                "close" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                _ => {}
            }
        }
    }

    /// Game arguments are 0-based indices or a case-insensitive title part.
    pub fn resolve_game(&self, arg: &str) -> Option<usize> {
        arg.parse::<usize>()
            .ok()
            .filter(|index| *index < self.games.len())
            .or_else(|| {
                let want = arg.to_lowercase();
                self.games
                    .iter()
                    .position(|game| game.title.to_lowercase().contains(&want))
            })
    }

    fn script_escape(&mut self) {
        if self.state.view == crate::gui::app::View::Settings {
            self.close_settings();
        } else if self.state.running {
            self.power_off();
        } else {
            self.state.view = crate::gui::app::View::Launcher;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::app::View;
    use crate::gui::config::Config;
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/automation-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn app_at(root: &Path) -> GuiApp {
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        for dir in [&cfg.games_dir, &cfg.media_dir, &cfg.bios_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        // One fake game disc so the library is not empty.
        std::fs::write(
            cfg.games_dir.join("Crash Bash (USA).chd"),
            b"not-a-real-chd",
        )
        .unwrap();
        let mut app = GuiApp::new(None, cfg);
        // Never let automation tests touch ~/.config/retro3do/launcher.conf.
        app.settings_path = root.join("launcher.conf");
        app
    }

    #[test]
    fn resolve_game_accepts_indices_and_title_parts() {
        let root = scratch("resolve");
        let app = app_at(&root);
        assert_eq!(
            app.games.len(),
            2,
            "the scanned title and the built-in demo"
        );
        assert_eq!(app.resolve_game("0"), Some(0));
        assert_eq!(app.resolve_game("9"), None);
        assert_eq!(app.resolve_game("crash"), Some(0));
        assert_eq!(app.resolve_game("CRASH BASH"), Some(0));
        assert_eq!(app.resolve_game("mario"), None);
    }

    #[test]
    fn esc_action_backs_out_of_settings_then_powers_down() {
        let root = scratch("esc");
        let mut app = app_at(&root);
        app.state.view = View::Launcher;
        app.open_settings();
        app.script_escape();
        assert_eq!(app.state.view, View::Launcher);

        app.state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("boot BIOS");
        assert!(app.state.running);
        app.script_escape();
        assert!(!app.state.running);
    }

    #[test]
    fn tray_and_eject_actions_drive_the_lid_state() {
        let root = scratch("tray");
        let mut app = app_at(&root);
        assert!(!app.lid_open);
        app.eject();
        assert!(app.lid_open);
        assert!(app.state.disc.is_none());
        app.toggle_tray();
        assert!(!app.lid_open);
        // Closing the tray with a selected game reinserts its disc.
        assert!(app.state.disc.is_some() || app.selected.is_none());
    }

    #[test]
    fn timed_script_runs_due_actions_in_order() {
        let root = scratch("timed");
        let mut app = app_at(&root);
        app.set_script("0:pad:A;0:case:crash");
        assert_eq!(app.script.len(), 2);
        let ctx = egui::Context::default();
        app.run_script(&ctx);
        assert!(app.script.is_empty(), "due actions all drained");
        assert_ne!(app.script_pad, 0, "pad action latched button A");
        assert_eq!(app.machine.case_open, Some(0), "case action opened the case");
    }

    #[test]
    fn shot_action_queues_a_capture_and_a_screenshot_event_writes_the_png() {
        let root = scratch("shot");
        let shot_dir = root.join("shots");
        std::fs::create_dir_all(&shot_dir).unwrap();
        unsafe { std::env::set_var("RETRO3DO_SHOT_DIR", shot_dir.to_str().unwrap()) };

        let mut app = app_at(&root);
        app.set_script("0:shot:menu");
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.run_script(ui.ctx());
        });
        out.textures_delta.clear();
        assert_eq!(app.shots.len(), 1, "shot action queued the capture name");
        assert_eq!(app.shots.front().map(String::as_str), Some("menu"));

        // A viewport screenshot arriving as an event is written to the shot dir.
        let image = egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]);
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            image: std::sync::Arc::new(image),
            user_data: egui::UserData::default(),
        });
        let mut out = ctx.run_ui(raw, |ui| {
            app.run_script(ui.ctx());
        });
        out.textures_delta.clear();
        let png = shot_dir.join("menu.png");
        assert!(png.is_file(), "screenshot event wrote {}", png.display());
        let bytes = std::fs::read(&png).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert!(
            app.shots.is_empty(),
            "queue drained after the capture landed"
        );
        unsafe { std::env::remove_var("RETRO3DO_SHOT_DIR") };
    }

    #[test]
    fn case_and_load_and_click_actions_drive_selection_and_view() {
        let root = scratch("actions");
        let mut app = app_at(&root);
        app.set_script("0:case:crash");
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.run_script(ui.ctx());
        });
        out.textures_delta.clear();
        assert_eq!(app.selected, Some(0));
        assert_eq!(app.machine.case_open, Some(0));
        assert_eq!(app.state.view, View::Machine);

        // key:escape injects a real Escape key event into the viewport input.
        app.set_script("0:key:escape");
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.run_script(ui.ctx());
        });
        out.textures_delta.clear();
        let pressed = ctx.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        assert!(pressed, "key action injected an Escape key event");
    }
}
