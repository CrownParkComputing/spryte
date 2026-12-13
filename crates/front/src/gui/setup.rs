// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The first-run walkthrough: pick the library folder, then a BIOS, and
//! `launcher.conf` is written. Shown when no library is configured, the
//! library folder has gone missing, or no BIOS image is visible; skipping
//! writes the defaults so it does not nag.

use std::path::PathBuf;

use eframe::egui;

use crate::gui::app::{GuiApp, View, TEXT_DIM};
use crate::gui::config;

/// The three step titles of the walkthrough.
pub const SETUP_STEPS: [&str; 3] = ["Welcome", "Library folder", "Choose a BIOS"];

impl GuiApp {
    /// Open the folder picker overlay editing the library folder step.
    pub fn pick_folder_for(&mut self, step: usize) {
        let start = PathBuf::from(self.setup_library.trim());
        let start = if start.is_dir() {
            start
        } else {
            std::env::var("HOME").map_or_else(|_| PathBuf::from("/"), PathBuf::from)
        };
        self.picker = Some(start);
        self.picker_step = step;
    }

    /// Open the folder picker at an explicit start path. Step 1 edits the
    /// walkthrough's library string; step 11 edits the settings draft.
    pub fn open_picker(&mut self, step: usize, at: &str) {
        let start = PathBuf::from(at);
        let start = if start.is_dir() {
            start
        } else {
            std::env::var("HOME").map_or_else(|_| PathBuf::from("/"), PathBuf::from)
        };
        self.picker = Some(start);
        self.picker_step = step;
    }

    /// Write the chosen folder back to wherever the picker step edits.
    pub fn write_picker_target(&mut self, text: String) {
        match self.picker_step {
            1 => self.setup_library = text,
            11 => self.set_library = Some(text),
            _ => {}
        }
    }

    /// Accept the walkthrough values as the live configuration and persist them.
    pub fn finish_setup(&mut self) -> Result<(), String> {
        let path = self.settings_path.clone();
        self.finish_setup_to(&path)
    }

    /// [`Self::finish_setup`] writing to an explicit path, for tests.
    pub fn finish_setup_to(&mut self, path: &std::path::Path) -> Result<(), String> {
        let trimmed = self.setup_library.trim();
        if !trimmed.is_empty() {
            self.cfg.apply_library(PathBuf::from(trimmed));
        }
        self.cfg.bios_choice = self.bios_choice.clone();
        self.cfg.configured = true;
        self.cfg.save_settings_to(path)?;
        self.refresh_library();
        self.state.view = View::Machine;
        self.state.status = "setup complete".to_string();
        Ok(())
    }

    /// The modal folder browser. Returns true while it is open.
    pub fn dir_picker_overlay(&mut self, ctx: &egui::Context) -> bool {
        let Some(dir) = self.picker.clone() else {
            return false;
        };
        let mut open = true;
        let mut chosen = false;
        let mut navigate: Option<PathBuf> = None;
        egui::Window::new("Choose library folder")
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(dir.display().to_string()).color(TEXT_DIM));
                // Jump straight to a typed or mounted path: climbing from
                // $HOME to /media/<user>/… one folder at a time is how the
                // NAS library stayed out of reach.
                let typed = ui.ctx().data_mut(|data| {
                    data.get_temp_mut_or_default::<String>(egui::Id::new("picker-typed"))
                        .clone()
                });
                let mut typed = typed;
                let response = ui.horizontal(|ui| {
                    ui.label("path:");
                    let enter = ui
                        .add(egui::TextEdit::singleline(&mut typed).desired_width(320.0))
                        .lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let go = ui.button("go").clicked();
                    (enter || go) && !typed.trim().is_empty()
                });
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::new("picker-typed"), typed.clone())
                });
                if response.inner {
                    let target = PathBuf::from(typed.trim());
                    if target.is_dir() {
                        navigate = Some(target);
                    }
                }
                ui.horizontal(|ui| {
                    for jump in ["/", "/media", "/mnt"] {
                        if ui.button(jump).clicked() {
                            navigate = Some(PathBuf::from(jump));
                        }
                    }
                    if let Ok(home) = std::env::var("HOME") {
                        if ui.button("home").clicked() {
                            navigate = Some(PathBuf::from(home));
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        if ui.button(".. (up)").clicked() {
                            if let Some(parent) = dir.parent() {
                                navigate = Some(parent.to_path_buf());
                            }
                        }
                        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
                            .map(|read| {
                                read.flatten()
                                    .map(|entry| entry.path())
                                    .filter(|path| path.is_dir())
                                    .collect()
                            })
                            .unwrap_or_default();
                        entries.sort();
                        for entry in entries.iter().take(200) {
                            let name = entry
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("?")
                                .to_string();
                            if ui.button(&name).clicked() {
                                navigate = Some(entry.clone());
                            }
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Choose this folder").clicked() {
                        chosen = true;
                    }
                    if ui.button("Cancel").clicked() {
                        open = false;
                    }
                });
            });
        if let Some(next) = navigate {
            self.picker = Some(next);
        } else if chosen {
            let text = dir.display().to_string();
            let from_settings = self.picker_step == 11;
            self.write_picker_target(text);
            self.picker = None;
            if from_settings {
                self.apply_dirs();
                if let Err(error) = self.cfg.save_settings_to(&self.settings_path.clone()) {
                    self.state.status = format!("could not save settings: {error}");
                }
            }
        } else if !open {
            self.picker = None;
        }
        true
    }

    /// The BIOS candidates found under the library folder currently typed
    /// into the walkthrough, by stem.
    fn setup_bios_names(&self) -> Vec<String> {
        let mut names: Vec<String> =
            config::bios_candidates(&PathBuf::from(self.setup_library.trim()))
                .iter()
                .map(|path| config::file_stem(path))
                .collect();
        names.sort();
        names
    }

    /// Draw the walkthrough for the current step.
    pub fn view_setup(&mut self, ui: &mut egui::Ui) {
        let step = self.setup_step.min(2);
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.heading("RETRO 3DO — first-run setup");
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("step {} of 3 — {}", step + 1, SETUP_STEPS[step]))
                    .color(TEXT_DIM),
            );
            if !self.state.status.is_empty() && self.state.status.contains("gone") {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(&self.state.status)
                        .color(egui::Color32::from_rgb(200, 120, 80)),
                );
            }
        });
        ui.add_space(18.0);
        ui.separator();
        ui.add_space(12.0);

        match step {
            0 => {
                ui.label("This walkthrough points the launcher at your library folder.");
                ui.add_space(6.0);
                ui.label("Pick the one folder that holds everything — the launcher scans it for:");
                ui.label("• 3DO BIOS images (panafz1.bin or equivalent)");
                ui.label("• game disc images (.chd, .iso, .cue, .m3u)");
                ui.label("• artwork and docs");
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Nothing is copied; the launcher only remembers where it lives. A tidy \
                         games/bios/media layout and one flat folder with everything mixed \
                         together both work.",
                    )
                    .color(TEXT_DIM),
                );
            }
            1 => {
                ui.label("Where is your library folder?");
                ui.add_space(8.0);
                let mut text = self.setup_library.clone();
                let mut browse = false;
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut text);
                    if ui.button("Browse…").clicked() {
                        browse = true;
                    }
                });
                let missing = text.trim().is_empty() || !PathBuf::from(text.trim()).is_dir();
                self.setup_library = text;
                if browse {
                    self.pick_folder_for(1);
                }
                if missing {
                    ui.label(
                        egui::RichText::new("folder does not exist yet — type or pick a real one")
                            .color(egui::Color32::from_rgb(200, 120, 80)),
                    );
                } else {
                    let names = self.setup_bios_names();
                    ui.label(
                        egui::RichText::new(format!(
                            "found {} BIOS image(s) under this folder",
                            names.len()
                        ))
                        .color(TEXT_DIM),
                    );
                }
            }
            _ => {
                ui.label("Which BIOS boots the machine?");
                ui.add_space(8.0);
                let names = self.setup_bios_names();
                if names.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "no BIOS images under the library folder — go back a step or finish anyway",
                        )
                        .color(egui::Color32::from_rgb(200, 120, 80)),
                    );
                } else {
                    if self.bios_choice.is_none() {
                        self.bios_choice = config::default_bios_choice(&names);
                    }
                    for name in names {
                        let selected = self.bios_choice.as_deref() == Some(name.as_str());
                        if ui.selectable_label(selected, &name).clicked() {
                            self.bios_choice = Some(name);
                        }
                    }
                }
            }
        }

        ui.add_space(18.0);
        ui.separator();
        ui.horizontal(|ui| {
            if step > 0 && ui.button("Back").clicked() {
                self.setup_step -= 1;
            }
            if step < 2 {
                if ui.button("Next").clicked() {
                    self.setup_step += 1;
                }
            } else if ui.button("Finish").clicked() {
                if let Err(error) = self.finish_setup() {
                    self.state.status = error;
                }
            }
            if ui.button("Skip setup").clicked() {
                self.cfg.configured = true;
                let _ = self.cfg.save_settings_to(&self.settings_path.clone());
                self.state.view = View::Machine;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::config::Config;

    fn scratch(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/setup-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn app_at(root: &std::path::Path) -> GuiApp {
        let cfg = Config::with_defaults();
        let mut app = GuiApp::new(None, cfg);
        app.settings_path = root.join("launcher.conf");
        app
    }

    #[test]
    fn walkthrough_picks_one_library_folder_and_finish_persists_config() {
        let root = scratch("wizard");
        let mut app = app_at(&root);
        assert_eq!(app.setup_step, 0);

        app.setup_step = 1;
        let library = root.join("mylibrary");
        std::fs::create_dir_all(library.join("bios")).unwrap();
        std::fs::write(
            library.join("bios").join("panafz10.bin"),
            vec![0u8; 1_048_576],
        )
        .unwrap();
        app.setup_library = library.display().to_string();

        app.setup_step = 2;
        app.bios_choice = Some("panafz10".to_string());
        let conf = root.join("nested").join("launcher.conf");
        app.cfg.configured = false;
        app.finish_setup_to(&conf).expect("finish writes config");
        assert!(conf.is_file());
        let mut reloaded = Config::with_defaults();
        assert!(reloaded.load_settings_from(&conf));
        assert_eq!(reloaded.library_dir, Some(library));
        assert_eq!(reloaded.bios_choice.as_deref(), Some("panafz10"));
        assert_eq!(app.state.view, View::Machine);
    }

    #[test]
    fn folder_picker_choose_writes_back_to_the_library_field() {
        let root = scratch("picker");
        let mut app = app_at(&root);
        let chosen = root.join("chosen");
        std::fs::create_dir_all(&chosen).unwrap();
        app.picker = Some(chosen.clone());
        app.picker_step = 1;
        let text = app.picker.clone().unwrap().display().to_string();
        app.write_picker_target(text);
        assert_eq!(app.setup_library, chosen.display().to_string());
    }

    #[test]
    fn every_wizard_step_renders_headless() {
        let root = scratch("render");
        let mut app = app_at(&root);
        let ctx = egui::Context::default();
        for step in 0..3 {
            app.setup_step = step;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.view_setup(ui);
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty(), "setup step {step} should draw");
        }
        assert_eq!(SETUP_STEPS.len(), 3);
    }
}
