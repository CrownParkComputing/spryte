// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The visual case-art library shelf: a cover-art thumbnail grid (with a
//! compact list toggle) backed by `case_art::front_cover` and `ctx.load_texture`.
//! Boot only inserts the disc; Play powers the machine on.

use eframe::egui::{self, TextureOptions};

use crate::gui::app::{GuiApp, View, CARD, TEXT_DIM};
use crate::gui::{case_art, config};

/// Cover tile dimensions in logical points (135:189 ≈ DVD sleeve aspect).
const TILE_ART_W: f32 = 135.0;
const TILE_ART_H: f32 = 189.0;
const TILE_PAD: f32 = 8.0;
const TILE_GAP: f32 = 12.0;
/// 3DO red accent border for the selected case tile.
const TILE_SELECTED: egui::Color32 = egui::Color32::from_rgb(188, 36, 44);
const TILE_BORDER: egui::Color32 = egui::Color32::from_rgb(48, 48, 64);

impl GuiApp {
    /// Rescan games, BIOS images and the explicit artwork name map.
    pub fn refresh_library(&mut self) {
        self.cfg.name_map = config::load_name_map(&self.cfg);
        // The built-in demo is always the last tile, so scanning never
        // moves the indices of real titles.
        self.games = config::library_games(&self.cfg);
        self.cover_cache.clear();
        self.bioses = config::scan_bios(&self.cfg);
        self.media_count = config::scan_media(&self.cfg).len();
        self.docs_count = config::scan_docs(&self.cfg).len();
        if self
            .bios_choice
            .as_ref()
            .is_none_or(|name| !self.bioses.contains(name))
        {
            self.bios_choice = config::default_bios_choice(&self.bioses);
        }
        // The choice is persisted with the folder, not re-guessed on restart.
        self.cfg.bios_choice = self.bios_choice.clone();
        self.state.rom = self.bios_choice.as_ref().and_then(|name| {
            config::bios_candidates(self.cfg.library_root())
                .into_iter()
                .find(|path| &config::file_stem(path) == name)
        });
        self.selected = self.selected.filter(|index| *index < self.games.len());
    }

    /// Insert `index`'s first disc into the drive. When `play` is true, power
    /// the machine on at once; otherwise leave it ready at the shelf.
    pub fn launch_game(&mut self, index: usize, play: bool) {
        let Some(game) = self.games.get(index) else {
            self.state.status = format!("game {index} is not in the library");
            return;
        };
        self.selected = Some(index);
        let demo = game.is_demo();
        let disc = game.path.clone();
        let disc_paths = game.discs.clone();
        let title = game.title.clone();
        let discs = disc_paths.len();
        if demo {
            // The demo is part of the app: its marker path is not a disc, so
            // the drive stays empty.
            self.state.disc = None;
            self.state.disc_paths.clear();
        } else {
            self.state.disc = Some(disc);
            self.state.disc_paths = disc_paths;
        }
        if play {
            if demo {
                return self.play_demo(&title);
            }
            if self.state.rom.is_none() {
                self.state.status = "no BIOS ROM selected".to_string();
                return;
            }
            match self.power_on() {
                Ok(()) => {
                    self.state.status = format!("playing {title} ({discs} disc(s))");
                    self.state.view = View::Playing;
                }
                Err(error) => self.state.status = error,
            }
        } else if demo {
            self.state.status = format!("{title} is ready to play; press Play");
        } else {
            self.state.status = format!("{title} inserted; press Power On to play");
        }
    }

    /// Boot the built-in demo: its own ROM, no BIOS file and no disc.
    fn play_demo(&mut self, title: &str) {
        match self.power_on_demo() {
            Ok(()) => {
                self.state.status = format!("playing {title}");
                self.state.view = View::Playing;
            }
            Err(error) => self.state.status = error,
        }
    }

    /// Stop the machine, empty the drive and open the illustrated tray.
    pub fn eject(&mut self) {
        if self.state.running {
            let _ = self.save_nvram();
        }
        self.power_off();
        self.state.disc = None;
        self.state.disc_paths.clear();
        self.lid_open = true;
        self.state.view = View::Launcher;
        self.state.status = "disc ejected".to_string();
    }

    /// Toggle the illustrated tray: closing it puts the selected title back.
    pub fn toggle_tray(&mut self) {
        if self.lid_open {
            self.lid_open = false;
            if self.state.disc.is_none() {
                if let Some(index) = self.selected {
                    if let Some(game) = self.games.get(index) {
                        // The demo's marker path is not a file: only a real
                        // title goes back into the drive.
                        if !game.is_demo() {
                            self.state.disc = Some(game.path.clone());
                            self.state.disc_paths = game.discs.clone();
                        }
                    }
                }
            }
            self.state.status = "tray closed".to_string();
        } else {
            self.eject();
        }
    }

    /// Return (and lazily upload) the front-cover texture for library entry
    /// `index`. Uses the scanned cover when available, falling back to
    /// procedural 3DO case art otherwise.
    pub fn cover_texture(
        &mut self,
        ctx: &egui::Context,
        index: usize,
    ) -> Option<egui::TextureHandle> {
        let game = self.games.get(index)?;
        if let Some(handle) = self.cover_cache.get(&game.path) {
            return Some(handle.clone());
        }
        let art = game.case_art();
        let image = case_art::front_cover(&art, case_art::COVER_THUMB_W, case_art::COVER_THUMB_H);
        let name = format!("retro3do-cover-{}", game.path.display());
        let options = TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..TextureOptions::LINEAR
        };
        let handle = ctx.load_texture(name, image, options);
        self.cover_cache.insert(game.path.clone(), handle.clone());
        Some(handle)
    }

    /// Draw the visual case-art library (grid by default, with a list toggle).
    pub fn view_launcher(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("RETRO 3DO");
            ui.add_space(12.0);
            ui.label(egui::RichText::new(format!("{} game(s)", self.games.len())).color(TEXT_DIM));
            ui.add_space(12.0);
            ui.selectable_value(&mut self.launcher_list_view, false, "Grid");
            ui.selectable_value(&mut self.launcher_list_view, true, "List");
            ui.add_space(12.0);
            if ui.button("Machine").clicked() {
                self.state.view = View::Machine;
            }
            if ui.button("Settings").clicked() {
                self.open_settings();
            }
        });
        ui.separator();
        if self.cfg.library_missing() {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "That library folder is gone: {}",
                            self.cfg.library_root().display()
                        ))
                        .color(egui::Color32::from_rgb(200, 120, 80)),
                    );
                    ui.add_space(10.0);
                    if ui.button("Pick library folder…").clicked() {
                        self.settings_tab = crate::gui::app::SettingsTab::Paths;
                        self.open_settings();
                    }
                });
            });
            return;
        }
        if self.games.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(format!(
                    "No games found in {}. Add disc images or run the setup walkthrough.",
                    self.cfg.library_root().display()
                ));
            });
            return;
        }

        let titles: Vec<String> = self.games.iter().map(|game| game.title.clone()).collect();
        let discs: Vec<usize> = self.games.iter().map(|game| game.discs.len()).collect();
        let mut clicked: Option<usize> = None;
        let mut double_clicked: Option<usize> = None;

        if self.launcher_list_view {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (index, title) in titles.iter().enumerate() {
                    let selected = self.selected == Some(index);
                    let label = if discs[index] > 1 {
                        format!("{title}  ·  {} discs", discs[index])
                    } else {
                        title.clone()
                    };
                    let resp = ui.selectable_label(selected, label);
                    if resp.clicked() {
                        clicked = Some(index);
                    }
                    if resp.double_clicked() {
                        double_clicked = Some(index);
                    }
                }
            });
        } else {
            let ctx = ui.ctx().clone();
            let textures: Vec<Option<egui::TextureHandle>> = (0..titles.len())
                .map(|index| self.cover_texture(&ctx, index))
                .collect();
            let card_w = TILE_ART_W + TILE_PAD * 2.0;
            let cols = ((ui.available_width() + TILE_GAP) / (card_w + TILE_GAP))
                .floor()
                .max(1.0) as usize;
            let selected_idx = self.selected;

            egui::ScrollArea::vertical().show(ui, |ui| {
                for row_start in (0..titles.len()).step_by(cols) {
                    let row_end = (row_start + cols).min(titles.len());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TILE_GAP;
                        for index in row_start..row_end {
                            let is_selected = selected_idx == Some(index);
                            let stroke = if is_selected {
                                egui::Stroke::new(2.0, TILE_SELECTED)
                            } else {
                                egui::Stroke::new(1.0, TILE_BORDER)
                            };
                            let frame_resp = egui::Frame::NONE
                                .fill(CARD)
                                .stroke(stroke)
                                .corner_radius(6.0)
                                .inner_margin(TILE_PAD)
                                .show(ui, |ui| {
                                    ui.set_width(TILE_ART_W);
                                    ui.vertical(|ui| {
                                        let mut art_clicked = false;
                                        let mut art_double = false;
                                        if let Some(tex) = &textures[index] {
                                            let img = egui::Image::new(tex)
                                                .fit_to_exact_size(egui::vec2(
                                                    TILE_ART_W, TILE_ART_H,
                                                ))
                                                .corner_radius(4.0)
                                                .sense(egui::Sense::click());
                                            let img_resp = ui.add(img);
                                            art_clicked = img_resp.clicked();
                                            art_double = img_resp.double_clicked();
                                        }
                                        ui.add_space(6.0);
                                        let display_title = case_art::clean_title(&titles[index]);
                                        let display_title = if display_title.is_empty() {
                                            titles[index].as_str()
                                        } else {
                                            display_title.as_str()
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(display_title)
                                                    .strong()
                                                    .size(12.5),
                                            )
                                            .truncate(),
                                        );
                                        let sub = if discs[index] > 1 {
                                            format!("{} discs", discs[index])
                                        } else {
                                            "1 disc".to_string()
                                        };
                                        ui.label(
                                            egui::RichText::new(sub).size(11.0).color(TEXT_DIM),
                                        );
                                        (art_clicked, art_double)
                                    })
                                    .inner
                                });
                            let (art_clicked, art_double) = frame_resp.inner;
                            let card_resp = frame_resp.response.interact(egui::Sense::click());
                            if art_double || card_resp.double_clicked() {
                                double_clicked = Some(index);
                            } else if art_clicked || card_resp.clicked() {
                                clicked = Some(index);
                            }
                        }
                    });
                    ui.add_space(TILE_GAP);
                }
            });
        }

        if let Some(index) = double_clicked {
            self.launch_game(index, true);
        } else if let Some(index) = clicked {
            self.selected = Some(index);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let selected = self.selected;
            if ui
                .add_enabled(selected.is_some(), egui::Button::new("Boot"))
                .clicked()
            {
                if let Some(index) = selected {
                    self.launch_game(index, false);
                }
            }
            if ui
                .add_enabled(selected.is_some(), egui::Button::new("Play"))
                .clicked()
            {
                if let Some(index) = selected {
                    self.launch_game(index, true);
                }
            }
            if ui
                .add_enabled(selected.is_some(), egui::Button::new("Show case"))
                .clicked()
            {
                if let Some(index) = selected {
                    self.open_case(index);
                    self.state.view = View::Machine;
                }
            }
            if ui
                .button(if self.lid_open { "Close tray" } else { "Eject" })
                .clicked()
            {
                self.toggle_tray();
            }
            ui.label(egui::RichText::new(&self.state.status).color(TEXT_DIM));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::config::Config;
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/launcher-tests")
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
        std::fs::write(cfg.games_dir.join("Alone in the Dark (USA).chd"), b"x").unwrap();
        let mut app = GuiApp::new(None, cfg);
        app.settings_path = root.join("launcher.conf");
        app
    }

    #[test]
    fn launcher_renders_headless_with_a_game_on_the_shelf() {
        let root = scratch("render");
        let mut app = app_at(&root);
        assert_eq!(
            app.games.len(),
            2,
            "the scanned title and the built-in demo"
        );
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.view_launcher(ui);
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
    }

    #[test]
    fn boot_inserts_disc_without_powering_on_and_play_needs_a_bios() {
        let root = scratch("boot");
        let mut app = app_at(&root);
        app.launch_game(0, false);
        assert!(app.state.disc.is_some());
        assert!(!app.state.running);
        assert_eq!(app.selected, Some(0));

        // No BIOS image in the empty BIOS folder: play reports instead of panic.
        app.launch_game(0, true);
        assert!(!app.state.running);
        assert!(app.state.status.contains("BIOS"));
    }

    #[test]
    fn the_demo_tile_plays_from_its_own_rom_with_no_disc_and_no_bios() {
        //! A fresh device has no library and no BIOS file; the built-in demo
        //! must still boot, from the app's own ROM.
        let root = scratch("demo");
        let mut app = app_at(&root);
        assert!(app.state.rom.is_none(), "no BIOS file to read");
        let index = app.games.len() - 1;
        assert!(app.games[index].is_demo(), "the demo is the last tile");
        assert!(app.games[index].discs.is_empty(), "and carries no disc");

        app.launch_game(index, false);
        assert_eq!(app.selected, Some(index));
        assert!(!app.state.running, "boot leaves the machine off until Play");
        assert!(app.state.disc.is_none(), "the marker path is not a disc");
        assert!(app.state.disc_paths.is_empty());
        assert!(
            app.state.status.contains("ready to play"),
            "status: {}",
            app.state.status
        );

        app.launch_game(index, true);
        assert!(app.state.running, "status: {}", app.state.status);
        assert!(app.state.disc.is_none(), "no disc in the drive");
        assert!(app.state.disc_paths.is_empty());
        assert_eq!(app.state.status, "playing Spryte Original Hardware Demo");
        assert_eq!(app.state.view, View::Playing);
        assert!(
            app.state.pending_boot.is_none(),
            "the demo never starts a disc boot"
        );
    }

    #[test]
    fn launch_game_out_of_range_reports_without_panicking() {
        let root = scratch("oob");
        let mut app = app_at(&root);
        app.launch_game(7, true);
        assert!(app.state.status.contains("not in the library"));
    }

    #[test]
    fn launcher_grid_uploads_real_and_procedural_cover_textures_and_caches_them() {
        let root = scratch("grid-cache");
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        for dir in [&cfg.games_dir, &cfg.media_dir.join("box2d"), &cfg.bios_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        // Game 1: has a real scanned cover PNG in media/box2d.
        std::fs::write(cfg.games_dir.join("Killing Time (USA).chd"), b"x").unwrap();
        let art_png = image::RgbaImage::from_pixel(135, 190, image::Rgba([30, 140, 210, 255]));
        art_png
            .save(cfg.media_dir.join("box2d").join("Killing Time (USA).png"))
            .unwrap();
        // Game 2: no artwork -> gets procedural 3DO graphite cover.
        std::fs::write(cfg.games_dir.join("Star Control II (USA).chd"), b"x").unwrap();

        let mut app = GuiApp::new(None, cfg);
        assert_eq!(
            app.games.len(),
            3,
            "two scanned titles and the built-in demo"
        );
        assert!(!app.launcher_list_view);
        assert!(app.cover_cache.is_empty());

        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            app.view_launcher(ui);
        });
        assert_eq!(
            app.cover_cache.len(),
            3,
            "both games and the demo should be cached"
        );
        // Both cover textures must be uploaded via ctx.load_texture (User textures).
        let uploaded_covers = out
            .textures_delta
            .set
            .iter()
            .filter(|(id, deltas)| {
                matches!(id, egui::TextureId::Managed(n) if *n > 0)
                    && deltas.iter().any(|delta| {
                        delta.image.size()
                            == [
                                case_art::COVER_THUMB_W as usize,
                                case_art::COVER_THUMB_H as usize,
                            ]
                    })
            })
            .count();
        assert_eq!(
            uploaded_covers, 3,
            "expected 3 cover textures uploaded on first frame"
        );
        out.textures_delta.clear();

        // Second frame reuses cached textures without re-uploading.
        let mut out2 = ctx.run_ui(raw.clone(), |ui| {
            app.view_launcher(ui);
        });
        let reuploaded = out2
            .textures_delta
            .set
            .iter()
            .filter(|(id, _)| matches!(id, egui::TextureId::Managed(n) if *n > 0))
            .count();
        assert_eq!(reuploaded, 0, "second frame should reuse cached textures");
        out2.textures_delta.clear();

        // List view toggle also renders cleanly.
        app.launcher_list_view = true;
        let mut out_list = ctx.run_ui(raw, |ui| {
            app.view_launcher(ui);
        });
        assert!(!out_list.shapes.is_empty());
        out_list.textures_delta.clear();

        // refresh_library clears the cover cache so rescans pick up new art.
        app.refresh_library();
        assert!(app.cover_cache.is_empty());
    }
}
