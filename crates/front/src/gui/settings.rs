// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The full-page settings screen: Controller, Video, Paths, System and Wiki.
//! Changes apply at once; launcher.conf is saved when the page closes or when
//! a control explicitly asks for it.

use std::path::PathBuf;

use eframe::egui;
use retro3do_core::profile::Profile;

use crate::gui::app::{
    settings_card, settings_head, GuiApp, SettingsTab, View, BG, CARD, SETTINGS_TABS, TEXT_DIM,
};
use crate::gui::config::{self, Overdrive};
use crate::gui::wiki;
use crate::shell::Speed;

impl GuiApp {
    /// Put persisted video/CPU choices in force. The clean-room core has no
    /// CPU clock register: overclock here runs the host flat out rather than
    /// to wall-clock time.
    pub fn apply_video_settings(&mut self) {
        self.apply_render_settings();
        self.state.speed = if self.cfg.cpu_scale > 100 {
            Speed::Faster
        } else {
            Speed::Regular
        };
    }

    fn apply_render_settings(&mut self) {
        //! Authority: host presentation only (CLEAN-ROOM.md section 6, SCOPE.md
        //! two products); the documented machine is unchanged.
        // "3D resolution" is the one control: Native is the exact path
        // (Original, scale 1); 2x to 4x re-rasterise cels on the host
        // (Optimised). `set_profile` and `set_internal_scale` drop every
        // enhanced surface, so going back to Native leaves nothing behind.
        let scale = self.cfg.resolution_3d.clamp(1, config::MAX_INTERNAL_SCALE) as usize;
        let profile = if scale > 1 {
            Profile::Optimised
        } else {
            Profile::Original
        };
        if self.state.machine().profile() != profile || self.state.scale != scale {
            let machine = self.state.machine_mut();
            machine.set_profile(profile);
            machine
                .set_internal_scale(scale)
                .expect("bounded GUI scale");
            self.state.textures.picture_live = false;
        }
        self.state.profile = profile;
        self.state.scale = scale;
        if self.state.crisp == self.cfg.smooth {
            self.state.crisp = !self.cfg.smooth;
            self.state.textures.picture_live = false;
        }
    }

    /// Open the settings screen, remembering which view to return to.
    pub fn open_settings(&mut self) {
        self.set_library = Some(
            self.cfg
                .library_dir
                .as_ref()
                .map(|dir| dir.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        self.texdir_edit = self
            .cfg
            .texdir
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        self.rebind = None;
        if self.state.view != View::Settings {
            self.settings_back = self.state.view;
        }
        self.state.view = View::Settings;
    }

    /// Close the settings screen, persisting `launcher.conf`.
    pub fn close_settings(&mut self) {
        self.rebind = None;
        if let Some(draft) = self.set_library.as_deref().map(str::trim) {
            if !draft.is_empty()
                && self.cfg.library_dir.as_deref() != Some(std::path::Path::new(draft))
            {
                self.apply_dirs();
            }
        }
        if self.state.view == View::Settings {
            self.state.view = self.settings_back;
        }
        if let Err(error) = self.cfg.save_settings_to(&self.settings_path.clone()) {
            self.state.status = format!("could not save settings: {error}");
        }
    }

    /// Reapply the edited library folder: rescan the library and BIOS list.
    pub fn apply_dirs(&mut self) {
        let Some(library) = self.set_library.clone() else {
            return;
        };
        let trimmed = library.trim();
        if trimmed.is_empty() {
            return;
        }
        self.cfg.apply_library(PathBuf::from(trimmed));
        self.refresh_library();
        self.state.saves_dir = self.cfg.saves_dir.clone();
        self.selected = None;
        self.lid_open = false;
        self.state.status = format!(
            "{} games, {} BIOS files",
            self.games.len(),
            self.bioses.len()
        );
    }

    /// Complete a pending remap with the first newly pressed SDL button.
    fn poll_rebind(&mut self) -> bool {
        let Some(index) = self.rebind else {
            return false;
        };
        let Some(name) = self
            .state
            .io
            .as_ref()
            .and_then(|io| io.pressed(self.cfg.pad_primary))
            .map(str::to_string)
        else {
            return false;
        };
        let button = config::default_bindings()
            .get(index)
            .map(|(three, _)| three.clone())
            .unwrap_or_else(|| {
                crate::gui::sdl_pad::three_name(crate::gui::sdl_pad::THREE_DO[index].1).to_string()
            });
        self.cfg
            .pad_bind
            .retain(|(three, sdl)| three != &button && sdl != &name);
        self.cfg.pad_bind.push((button.clone(), name.clone()));
        if let Some(io) = &mut self.state.io {
            io.set_bindings(&self.cfg.pad_bind);
        }
        self.rebind = None;
        self.state.status = format!("{button} is {name}");
        true
    }

    pub fn view_settings(&mut self, ui: &mut egui::Ui) {
        let mut save = self.poll_rebind();
        let mut apply = false;
        let mut back = false;

        egui::Frame::NONE.fill(BG).show(ui, |ui| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgb(22, 22, 32))
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .button("‹  Back")
                            .on_hover_text("Back to where you came from (Esc)")
                            .clicked()
                        {
                            back = true;
                        }
                        ui.heading("Settings");
                    });
                });
            ui.add_space(14.0);
            let body_height = ui.available_height();
            ui.allocate_ui(egui::vec2(ui.available_width(), body_height), |ui| {
                ui.horizontal_top(|ui| {
                    let nav = (ui.available_width() * 0.26).clamp(150.0, 230.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(nav, ui.available_height()),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            for (tab, name, hint) in SETTINGS_TABS {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 42.0],
                                        egui::Button::selectable(self.settings_tab == tab, name),
                                    )
                                    .on_hover_text(hint)
                                    .clicked()
                                {
                                    self.settings_tab = tab;
                                }
                            }
                        },
                    );
                    ui.add_space(20.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // The row this sits in lays out left to right; the
                            // page itself reads top to bottom.
                            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                let wide = self.settings_tab == SettingsTab::Wiki;
                                ui.set_max_width(if wide { 900.0 } else { 720.0 });
                                match self.settings_tab {
                                    SettingsTab::Controller => save |= self.settings_controller(ui),
                                    SettingsTab::Video => save |= self.settings_video(ui),
                                    SettingsTab::Paths => {
                                        save |= self.settings_paths(ui, &mut apply)
                                    }
                                    SettingsTab::System => save |= self.settings_system(ui),
                                    SettingsTab::Wiki => self.settings_wiki(ui),
                                }
                            });
                        });
                });
            });
        });
        if back {
            self.close_settings();
        } else {
            if apply {
                self.apply_dirs();
                save = true;
            }
            if save {
                if let Err(error) = self.cfg.save_settings_to(&self.settings_path.clone()) {
                    self.state.status = format!("could not save settings: {error}");
                }
            }
        }
    }

    fn settings_controller(&mut self, ui: &mut egui::Ui) -> bool {
        let mut save = false;
        settings_head(
            ui,
            "Controller",
            "Which pad drives the machine, and what each 3DO button answers to.",
        );
        settings_card(ui, "PRIMARY PAD", |ui| {
            let names = self
                .state
                .io
                .as_ref()
                .map(|io| io.pad_names())
                .unwrap_or_default();
            if names.is_empty() {
                ui.label("No pads detected - the keyboard drives pad 0.");
            } else {
                for (index, name) in names.iter().enumerate() {
                    if ui
                        .radio_value(
                            &mut self.cfg.pad_primary,
                            index,
                            format!("{index}   {name}"),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                }
            }
        });
        settings_card(ui, "BUTTONS", |ui| {
            ui.label(
                egui::RichText::new("Click rebind, then press the button on the pad.")
                    .color(TEXT_DIM),
            );
            ui.add_space(10.0);
            egui::Grid::new("pad-bindings")
                .num_columns(3)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for (index, three) in crate::gui::sdl_pad::THREE_DO
                        .iter()
                        .map(|(name, _)| *name)
                        .enumerate()
                    {
                        let bound = self
                            .cfg
                            .pad_bind
                            .iter()
                            .find(|(name, _)| name == three)
                            .map_or("-".to_string(), |(_, sdl)| sdl.clone());
                        ui.label(three);
                        ui.label(egui::RichText::new(bound).monospace());
                        let label = if self.rebind == Some(index) {
                            "press a button"
                        } else {
                            "rebind"
                        };
                        if ui.button(label).clicked() {
                            self.rebind = if self.rebind == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(10.0);
            if ui.button("stock mapping").clicked() {
                self.cfg.pad_bind = config::default_bindings();
                if let Some(io) = &mut self.state.io {
                    io.set_bindings(&self.cfg.pad_bind);
                }
                save = true;
            }
        });
        save
    }

    fn settings_video(&mut self, ui: &mut egui::Ui) -> bool {
        settings_head(
            ui,
            "Video",
            "How the console's picture is put on the screen.",
        );
        let mut save = false;
        settings_card(ui, "Picture", |ui| {
            let mut crisp = !self.cfg.smooth;
            save |= ui.radio_value(&mut crisp, true, "Crisp").clicked();
            ui.label(
                egui::RichText::new("Every framebuffer pixel keeps a hard edge.").color(TEXT_DIM),
            );
            save |= ui
                .radio_value(&mut crisp, false, "As the hardware")
                .clicked();
            ui.label(
                egui::RichText::new(
                    "The 3DO's own display interpolation, which softens the picture.",
                )
                .color(TEXT_DIM),
            );
            if self.cfg.smooth == crisp {
                self.cfg.smooth = !crisp;
                self.apply_render_settings();
            }
        });
        settings_card(ui, "3D resolution", |ui| {
            let before = self.cfg.resolution_3d;
            for (scale, label) in [(1, "Native"), (2, "2x"), (3, "3x"), (4, "4x")] {
                ui.radio_value(&mut self.cfg.resolution_3d, scale, label);
            }
            ui.label(
                egui::RichText::new(
                    "Draws the game's 3D cels at a higher resolution than the console's own. \
                     Native is the exact picture; higher costs host speed and applies at once.",
                )
                .color(TEXT_DIM),
            );
            if self.cfg.resolution_3d != before {
                self.apply_render_settings();
                save = true;
            }
        });
        save
    }

    fn settings_paths(&mut self, ui: &mut egui::Ui, apply: &mut bool) -> bool {
        settings_head(ui, "Library", "The one folder the launcher scans.");
        if self.set_library.is_none() {
            self.set_library = Some(String::new());
        }
        let mut text = self.set_library.clone().expect("just set");
        let mut browse = false;
        settings_card(ui, "Library folder", |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Library").monospace());
                let width = (ui.available_width() - 104.0).max(140.0);
                ui.add_sized([width, 20.0], egui::TextEdit::singleline(&mut text));
                if ui.button("browse…").clicked() {
                    browse = true;
                }
            });
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "games, bios, media and docs are discovered under this one folder.",
                )
                .color(TEXT_DIM),
            );
            ui.add_space(8.0);
            ui.label(egui::RichText::new("saves:").monospace());
            ui.label(self.cfg.saves_dir.display().to_string());
            ui.add_space(8.0);
            if self.cfg.library_missing() {
                ui.label(
                    egui::RichText::new("that folder is gone — browse to pick it again")
                        .color(egui::Color32::from_rgb(200, 120, 80)),
                );
            } else {
                ui.label(format!(
                    "found {} games, {} BIOS images, {} artwork files, {} documents",
                    self.games.len(),
                    self.bioses.len(),
                    self.media_count,
                    self.docs_count,
                ));
            }
        });
        self.set_library = Some(text.clone());
        if browse {
            self.open_picker(11, &text);
        }
        settings_card(ui, "Read them again", |ui| {
            ui.label(
                egui::RichText::new(
                    "The library is scanned when you ask: nothing is read until then.",
                )
                .color(TEXT_DIM),
            );
            if ui
                .add_sized([176.0, 32.0], egui::Button::new("rescan library"))
                .clicked()
            {
                *apply = true;
            }
        });
        false
    }

    fn settings_system(&mut self, ui: &mut egui::Ui) -> bool {
        let mut save = false;
        settings_head(
            ui,
            "System",
            "The ROM the machine boots, and the headroom its CPU is given.",
        );
        settings_card(ui, "BIOS", |ui| {
            if self.bioses.is_empty() {
                ui.label("No BIOS images under the library folder.");
            } else {
                for name in self.bioses.clone() {
                    if ui
                        .radio_value(&mut self.bios_choice, Some(name.clone()), &name)
                        .clicked()
                    {
                        self.cfg.bios_choice = Some(name.clone());
                        self.state.rom = config::bios_candidates(self.cfg.library_root())
                            .into_iter()
                            .find(|path| config::file_stem(path) == name);
                        save = true;
                    }
                }
                ui.label(
                    egui::RichText::new(
                        "A different ROM takes the machine from the next power-on.",
                    )
                    .color(TEXT_DIM),
                );
            }
        });
        settings_card(ui, "Overdrive", |ui| {
            for (mode, label) in [
                (Overdrive::Off, "Off"),
                (Overdrive::Fps30, "30 fps"),
                (Overdrive::Fps60, "60 fps"),
            ] {
                save |= ui
                    .radio_value(&mut self.cfg.overdrive, mode, label)
                    .changed();
            }
            ui.label(egui::RichText::new(
                "Both presets use Full overclock. 30 fps shows every other field. 60 fps interpolates eligible repeats.",
            ).color(TEXT_DIM));
        });
        settings_card(ui, "Manual CPU boost", |ui| {
            if self.cfg.overdrive != Overdrive::Off {
                ui.disable();
            }
            let choices = [
                (
                    0,
                    "Off",
                    "The documented machine. Games draw as slowly as a real 3DO.",
                ),
                (
                    1,
                    "Free bus",
                    "The cel engine and video no longer hold the CPU up. Costs the host little.",
                ),
                (
                    2,
                    "Full",
                    "The CPU never waits at all. Needs a fast host, or the game judders.",
                ),
            ];
            for (value, name, what) in choices {
                if ui
                    .radio_value(&mut self.cfg.overclock, value, name)
                    .clicked()
                {
                    save = true;
                    // Back to the documented machine the checkbox is disabled
                    // and cannot be unticked, so the choice is cleared here
                    // rather than left on to take effect if overclock returns.
                    if value == 0 {
                        self.cfg.frame_generation = false;
                    }
                }
                ui.label(egui::RichText::new(what).color(TEXT_DIM));
            }
            ui.label(
                egui::RichText::new(
                    "A CPU boost gives the game more work per field. The game still controls \
                     its own draw rate. Choose Overdrive 60 for paced, interpolated output.",
                )
                .color(TEXT_DIM),
            );
            // Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
            ui.add_enabled_ui(self.cfg.overclock > 0, |ui| {
                if ui
                    .checkbox(
                        &mut self.cfg.frame_generation,
                        "Frame generation (overclock only)",
                    )
                    .clicked()
                {
                    save = true;
                }
            });
            ui.label(
                egui::RichText::new(
                    "When a game shows the same picture for two video fields (30 fps), the \
                     second is replaced by a motion-interpolated picture, so motion looks \
                     like 60. Needs one picture of look-ahead, so it adds about one field \
                     (17 ms) of latency. Presentation only: the emulated machine is unchanged.",
                )
                .color(TEXT_DIM),
            );
        });
        settings_card(ui, "Fast forward", |ui| {
            let mut scale = self.cfg.cpu_scale;
            if ui
                .add(
                    egui::Slider::new(&mut scale, 100..=150)
                        .suffix(" %")
                        .text("speed"),
                )
                .changed()
            {
                self.cfg.cpu_scale = scale;
                self.apply_video_settings();
                save = true;
            }
            ui.label(
                egui::RichText::new(
                    "Above 100% the host runs the core flat out instead of to wall-clock time.",
                )
                .color(TEXT_DIM),
            );
        });
        #[cfg(not(target_os = "android"))]
        settings_card(ui, "Audio", |ui| {
            let mut enabled = self.cfg.pitch_fallback_enabled();
            if ui
                .checkbox(&mut enabled, "Keep pitch during slowdown")
                .changed()
            {
                self.cfg.pitch_fallback = Some(enabled);
                save = true;
            }
            if self.cfg.pitch_fallback.is_some() && ui.button("Use default").clicked() {
                self.cfg.pitch_fallback = None;
                save = true;
            }
            ui.label(
                egui::RichText::new("Preserves pitch during sustained slowdown. Playback uses the original samples at normal speed.")
                    .color(TEXT_DIM),
            );
        });
        save
    }

    fn settings_wiki(&mut self, ui: &mut egui::Ui) {
        settings_head(
            ui,
            "Wiki",
            "This 3DO core is brand new: written from scratch, from public documentation alone.",
        );
        ui.horizontal(|ui| {
            for (index, (name, _)) in wiki::BOOKS.iter().enumerate() {
                if ui
                    .selectable_label(self.wiki_book == index, *name)
                    .clicked()
                {
                    self.wiki_book = index;
                    self.wiki_page = 0;
                }
            }
        });
        let pages = wiki::BOOKS.get(self.wiki_book).unwrap_or(&wiki::BOOKS[0]).1;
        self.wiki_page = self.wiki_page.min(pages.len() - 1);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (index, (title, _)) in pages.iter().enumerate() {
                ui.selectable_value(&mut self.wiki_page, index, *title);
            }
        });
        ui.add_space(12.0);
        let text = pages[self.wiki_page].1;
        egui::Frame::NONE
            .fill(CARD)
            .inner_margin(12.0)
            .corner_radius(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                wiki::show(ui, text);
            });
        settings_card(ui, "Read more", |ui| {
            for (label, url) in wiki::LINKS {
                if ui
                    .add(egui::Hyperlink::from_label_and_url(label, url))
                    .clicked()
                {
                    wiki::open_in_browser(url);
                }
            }
        });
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
            .join("../../target/settings-tests")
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
        let mut app = GuiApp::new(None, cfg);
        // Every settings test writes here, never to ~/.config/retro3do.
        app.settings_path = root.join("launcher.conf");
        app
    }

    #[test]
    fn open_close_settings_remembers_the_view_and_persists() {
        let root = scratch("open-close");
        let mut app = app_at(&root);
        assert_eq!(
            app.state.view,
            View::Setup,
            "unconfigured library starts in setup"
        );
        app.state.view = View::Launcher;
        app.open_settings();
        assert_eq!(app.state.view, View::Settings);
        assert_eq!(app.settings_back, View::Launcher);
        assert!(app.set_library.is_some());
        app.close_settings();
        assert_eq!(app.state.view, View::Launcher);
        assert!(root.join("launcher.conf").is_file());
    }

    #[test]
    fn every_settings_tab_renders_headless() {
        let root = scratch("tabs");
        let mut app = app_at(&root);
        app.state.view = View::Launcher;
        app.open_settings();
        let ctx = egui::Context::default();
        for tab in [
            SettingsTab::Controller,
            SettingsTab::Video,
            SettingsTab::Paths,
            SettingsTab::System,
            SettingsTab::Wiki,
        ] {
            app.settings_tab = tab;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.view_settings(ui);
            });
            out.textures_delta.clear();
            assert!(
                !out.shapes.is_empty(),
                "settings tab {tab:?} should emit drawable shapes"
            );
        }
    }

    #[test]
    fn apply_video_settings_maps_resolution_and_overclock_to_machine_state() {
        let root = scratch("video");
        let mut app = app_at(&root);
        // The legacy keys select nothing: Native is the default, whatever
        // smooth and internal_scale say.
        app.cfg.smooth = true;
        app.cfg.internal_scale = 3;
        app.cfg.cpu_scale = 150;
        app.apply_video_settings();
        assert_eq!(app.state.scale, 1);
        assert_eq!(app.state.machine().profile(), Profile::Original);
        assert_eq!(app.state.profile, Profile::Original);
        assert_eq!(app.state.speed, Speed::Faster);

        // 3D resolution picks the Optimised re-rasteriser and its scale.
        app.cfg.resolution_3d = 3;
        app.cfg.cpu_scale = 100;
        app.apply_video_settings();
        assert_eq!(app.state.scale, 3);
        assert_eq!(app.state.machine().profile(), Profile::Optimised);
        assert_eq!(app.state.profile, Profile::Optimised);
        assert_eq!(app.state.speed, Speed::Regular);

        // A change of multiple alone keeps the profile and moves the scale.
        app.cfg.resolution_3d = 4;
        app.apply_video_settings();
        assert_eq!(app.state.scale, 4);
        assert_eq!(app.state.machine().profile(), Profile::Optimised);

        // And back to Native is the exact path again.
        app.cfg.resolution_3d = 1;
        app.apply_video_settings();
        assert_eq!(app.state.scale, 1);
        assert_eq!(app.state.profile, Profile::Original);
        assert_eq!(app.state.machine().profile(), Profile::Original);
    }

    #[test]
    fn one_picker_edits_the_single_library_folder_draft() {
        let root = scratch("picker-step");
        let mut app = app_at(&root);
        app.open_settings();
        app.picker_step = 11;
        app.write_picker_target("/one".to_string());
        assert_eq!(app.set_library.as_deref(), Some("/one"));

        app.apply_dirs();
        assert_eq!(app.cfg.library_dir, Some(PathBuf::from("/one")));
        // The derived folders all follow the one picked parent.
        assert_eq!(app.cfg.games_dir, PathBuf::from("/one"));
        assert_eq!(app.cfg.bios_dir, PathBuf::from("/one"));
    }

    #[test]
    fn settings_suite_never_rewrites_the_live_launcher_conf() {
        let live = crate::gui::config::settings_path();
        let before = std::fs::read(&live).ok();
        let stamp = std::fs::metadata(&live)
            .ok()
            .and_then(|meta| meta.modified().ok());

        let root = scratch("no-live-write");
        let mut app = app_at(&root);
        app.state.view = View::Launcher;
        app.open_settings();
        app.apply_dirs();
        app.close_settings();
        app.open_settings();
        app.set_script("0:esc");
        app.run_script(&egui::Context::default());
        app.setup_library = root.display().to_string();
        app.finish_setup()
            .expect("setup writes only to the injected path");

        let after = std::fs::read(&live).ok();
        let after_stamp = std::fs::metadata(&live)
            .ok()
            .and_then(|meta| meta.modified().ok());
        assert_eq!(after, before, "the live launcher.conf must be untouched");
        assert_eq!(
            after_stamp, stamp,
            "the live launcher.conf must not be rewritten"
        );
    }

    #[test]
    fn chosen_folder_and_bios_reopen_without_being_told_again() {
        let root = scratch("restart");
        let library = root.join("library");
        std::fs::create_dir_all(library.join("games")).unwrap();
        std::fs::create_dir_all(library.join("bios")).unwrap();
        std::fs::write(library.join("games").join("Road Rash (USA).chd"), b"x").unwrap();
        std::fs::write(
            library.join("bios").join("panafz1.bin"),
            vec![0u8; 1_048_576],
        )
        .unwrap();
        std::fs::write(
            library.join("bios").join("panafz10.bin"),
            vec![0u8; 1_048_576],
        )
        .unwrap();
        let conf = root.join("launcher.conf");
        let mut cfg = Config::with_defaults();
        cfg.apply_library(library.clone());
        cfg.bios_choice = Some("panafz10".to_string());
        cfg.configured = true;
        cfg.save_settings_to(&conf).unwrap();

        let reloaded = Config::from_args_at(std::iter::empty(), &conf).unwrap();
        let app = GuiApp::new(None, reloaded);
        assert_ne!(
            app.state.view,
            View::Setup,
            "a remembered library reopens on it"
        );
        assert_eq!(app.cfg.library_dir, Some(library.clone()));
        assert_eq!(app.bios_choice.as_deref(), Some("panafz10"));
        assert_eq!(app.cfg.bios_choice.as_deref(), Some("panafz10"));
        assert!(app.state.rom.as_ref().unwrap().ends_with("panafz10.bin"));
        assert_eq!(
            app.games.len(),
            2,
            "the scanned title and the built-in demo"
        );
    }

    #[test]
    fn a_missing_library_says_so_and_opens_on_the_picker_step() {
        let root = scratch("missing");
        let mut cfg = Config::with_defaults();
        cfg.apply_library(root.join("moved-away"));
        cfg.configured = true;
        let app = GuiApp::new(None, cfg);
        assert_eq!(app.state.view, View::Setup);
        assert_eq!(app.setup_step, 1, "the folder picker is the current step");
        assert!(
            app.state.status.contains("gone"),
            "the status is honest: {}",
            app.state.status
        );
        assert!(app.cfg.library_missing());
    }
}
