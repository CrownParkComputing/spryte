// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The shelf of game spines that stands below the machine: the row the
//! player walks along to pick a title, as the console view has always shown
//! it. Host presentation only — nothing here reads a disc or models any
//! hardware.

use std::collections::HashSet;

use eframe::egui;
use egui::epaint::StrokeKind;

use crate::gui::app::{GuiApp, TEXT_DIM};
use crate::gui::case_art;

/// A spine scan's own proportions: 146 px across a 2156 px tall scan.
const SPINE_ASPECT: f32 = 146.0 / 2156.0;
/// A true 14 mm spine reads at arm's length; a window is further away and
/// the lettering is what suffers, so each spine shows half again as wide.
const SPINE_WIDEN: f32 = 1.5;
/// The most spines drawn at once: enough to fill a wide window edge to edge.
const SHELF_MAX_SPINES: usize = 64;
/// Seconds the machine stands settled before the shelf arrives, and how
/// long it takes to fade in. The console gets the view first.
const SHELF_WAIT: f32 = 0.45;
const SHELF_FADE: f32 = 0.8;
/// The drawn spine's texture, in the slot's own proportions so nothing is
/// stretched when it is painted.
const SPINE_TEX_H: u32 = 800;
const SPINE_TEX_W: u32 = (SPINE_TEX_H as f32 * SPINE_ASPECT * SPINE_WIDEN) as u32;
/// The board the spines stand on, and the room kept above them for a title.
const BOARD_H: f32 = 16.0;
const TITLE_H: f32 = 34.0;
/// Below this the window has no room for a shelf and the machine keeps it all.
const SHELF_MIN_H: f32 = 192.0;
/// The least the console keeps when the shelf is shown.
const MACHINE_MIN_H: f32 = 150.0;

impl GuiApp {
    /// The key a hidden title is remembered by: the disc's own file stem,
    /// which survives the library being rescanned or moved.
    pub fn hidden_key(&self, index: usize) -> Option<String> {
        let game = self.games.get(index)?;
        Some(
            game.path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| game.title.clone()),
        )
    }

    /// Whether this title has been put away.
    pub fn is_hidden(&self, index: usize) -> bool {
        self.hidden_key(index)
            .is_some_and(|key| self.cfg.hidden.contains(&key))
    }

    /// Put a title away, or bring it back.
    pub fn set_hidden(&mut self, index: usize, hidden: bool) {
        let Some(key) = self.hidden_key(index) else {
            return;
        };
        if hidden {
            self.cfg.hidden.insert(key);
        } else {
            self.cfg.hidden.remove(&key);
        }
    }

    /// The titles the shelf shows: everything, or everything not put away.
    pub fn visible_games(&self) -> Vec<usize> {
        (0..self.games.len())
            .filter(|&index| self.show_hidden || !self.is_hidden(index))
            .collect()
    }

    /// How many titles are put away.
    pub fn hidden_count(&self) -> usize {
        (0..self.games.len())
            .filter(|&index| self.is_hidden(index))
            .count()
    }

    /// The drawn spine for `index`, uploaded once and kept.
    pub fn spine_texture(
        &mut self,
        ctx: &egui::Context,
        index: usize,
    ) -> Option<egui::TextureHandle> {
        let game = self.games.get(index)?;
        if let Some(handle) = self.spine_cache.get(&game.path) {
            return Some(handle.clone());
        }
        // Always the built-in spine: header, then the title down the strip.
        let image = case_art::spine(&game.case_art(), SPINE_TEX_W, SPINE_TEX_H);
        let name = format!("retro3do-spine-{}", game.path.display());
        let handle = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
        let path = game.path.clone();
        self.spine_cache.insert(path, handle.clone());
        Some(handle)
    }

    /// The height the shelf asks of a view `available` tall. A window too
    /// short to hold both keeps the machine whole and shows no shelf at all.
    ///
    /// The machine keeps `MACHINE_MIN_H` at the least. A phone held the way
    /// the app is played on is about 410 points tall, and it has to reach the
    /// library: the shelf is the only way to start a disc.
    pub fn shelf_height(&self, available: f32) -> f32 {
        // A disc on its way in means the machine is booting, and a machine
        // that is on is past the library: either way the shelf goes away.
        if self.games.is_empty()
            || self.machine.load.is_some()
            || self.state.pending_boot.is_some()
            || (self.state.running && !self.machine.visiting)
        {
            return 0.0;
        }
        let want = (available * 0.52).clamp(SHELF_MIN_H, 380.0);
        if available - want < MACHINE_MIN_H {
            0.0
        } else {
            want
        }
    }

    /// How far the shelf has arrived: nothing until the machine has stood
    /// settled for `SHELF_WAIT`, then in over `SHELF_FADE`.
    pub fn shelf_alpha(&self) -> f32 {
        ((self.machine.settled - SHELF_WAIT) / SHELF_FADE).clamp(0.0, 1.0)
    }

    /// Draw the shelf across `strip`. Returns the title the pointer named,
    /// if any, so the caller can say what is under the hand.
    pub fn view_shelf(&mut self, ui: &mut egui::Ui, strip: egui::Rect, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let painter = ui.painter_at(strip);
        painter.rect_filled(
            strip,
            0.0,
            egui::Color32::from_rgb(17, 17, 24).gamma_multiply(alpha),
        );
        let board =
            egui::Rect::from_min_max(egui::pos2(strip.min.x, strip.max.y - BOARD_H), strip.max);
        painter.rect_filled(
            board,
            0.0,
            egui::Color32::from_rgb(38, 36, 40).gamma_multiply(alpha),
        );
        painter.line_segment(
            [board.left_top(), board.right_top()],
            egui::Stroke::new(1.0, egui::Color32::from_white_alpha((40.0 * alpha) as u8)),
        );

        let on_shelf = self.visible_games();
        if on_shelf.is_empty() {
            painter.text(
                strip.center(),
                egui::Align2::CENTER_CENTER,
                if self.games.is_empty() {
                    "no discs in the library folder"
                } else {
                    "every title is put away — press Show to bring them back"
                },
                egui::FontId::proportional(13.0),
                TEXT_DIM.gamma_multiply(alpha),
            );
            self.shelf_chrome(ui, strip, alpha);
            return;
        }

        let h = (strip.height() - BOARD_H - TITLE_H).max(40.0);
        let w = (h * SPINE_ASPECT * SPINE_WIDEN).max(22.0);
        let gap = 2.0;
        let total = on_shelf.len() as f32 * (w + gap);
        let room = strip.width() - 40.0;
        if total > room {
            if ui.rect_contains_pointer(strip) {
                let wheel = ui.ctx().input(|input| input.smooth_scroll_delta);
                self.machine.shelf_scroll -= wheel.x + wheel.y;
            }
            // The shelf can also be pulled along by hand, from anywhere on
            // it. The spines are asked after this, so they sit on top and
            // report their own drags below.
            let pull = ui.interact(strip, ui.id().with("shelf-pull"), egui::Sense::drag());
            self.machine.shelf_scroll -= pull.drag_delta().x;
            // Keep a selection the keyboard moved in view: the shelf comes to
            // the player, because the player cannot reach for the shelf.
            if self.machine.shelf_follow {
                if let Some(at) = self
                    .selected
                    .and_then(|sel| on_shelf.iter().position(|&i| i == sel))
                {
                    let left = at as f32 * (w + gap);
                    self.machine.shelf_scroll = self
                        .machine
                        .shelf_scroll
                        .min(left - 20.0)
                        .max(left + w + 20.0 - room);
                }
            }
            self.machine.shelf_scroll = self.machine.shelf_scroll.clamp(0.0, total - room);
        } else {
            self.machine.shelf_scroll = 0.0;
        }
        self.machine.shelf_follow = false;

        let mut x = if total > room {
            strip.min.x + 20.0 - self.machine.shelf_scroll
        } else {
            strip.center().x - total * 0.5
        };
        let mut named: Option<(egui::Pos2, String)> = None;
        let mut open: Option<usize> = None;
        let mut load: Option<usize> = None;
        let mut shown = 0;
        for &index in &on_shelf {
            let slot = egui::Rect::from_min_size(egui::pos2(x, board.min.y - h), egui::vec2(w, h));
            x += w + gap;
            if slot.max.x < strip.min.x || slot.min.x > strip.max.x {
                continue;
            }
            shown += 1;
            if shown > SHELF_MAX_SPINES {
                break;
            }
            let press = ui.interact(
                slot,
                ui.id().with(("spine", index)),
                egui::Sense::click_and_drag(),
            );
            if press.dragged() {
                self.machine.shelf_scroll -= press.drag_delta().x;
            }
            let chosen = self.machine.case_open == Some(index);
            let picked = self.selected == Some(index);
            let lift = if press.hovered() || chosen || picked {
                10.0
            } else {
                0.0
            };
            let rect = slot.translate(egui::vec2(0.0, -lift));
            let faded = self.is_hidden(index);
            let tint = egui::Color32::WHITE.gamma_multiply(if faded { alpha * 0.4 } else { alpha });
            let texture = self.spine_texture(ui.ctx(), index);
            let painter = ui.painter_at(strip);
            match texture {
                Some(handle) => {
                    painter.image(
                        handle.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        tint,
                    );
                }
                None => {
                    painter.rect_filled(rect, 1.0, TEXT_DIM.gamma_multiply(alpha));
                }
            }
            // A sliver of shade down each edge, so the spines read as
            // separate boxes standing side by side.
            painter.rect_stroke(
                rect,
                1.0,
                egui::Stroke::new(1.0, egui::Color32::from_black_alpha((150.0 * alpha) as u8)),
                StrokeKind::Inside,
            );
            if chosen || picked {
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        rect.left_bottom() + egui::vec2(0.0, 3.0),
                        egui::vec2(w, 3.0),
                    ),
                    1.0,
                    egui::Color32::from_rgb(90, 160, 255).gamma_multiply(alpha),
                );
            }
            if press.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                let title = self
                    .games
                    .get(index)
                    .map(|game| case_art::clean_title(&game.title))
                    .unwrap_or_default();
                named = Some((egui::pos2(rect.center().x, strip.min.y + 12.0), title));
            }
            if press.double_clicked() {
                load = Some(index);
            } else if press.clicked() {
                open = Some(index);
            }
        }
        if total > room {
            self.shelf_scroller(ui, strip, board, total, room, alpha);
        }
        self.shelf_chrome(ui, strip, alpha);
        if let Some((at, title)) = named {
            let at = egui::pos2(at.x.clamp(strip.min.x + 120.0, strip.max.x - 120.0), at.y);
            painter.text(
                at,
                egui::Align2::CENTER_CENTER,
                title,
                egui::FontId::proportional(13.0),
                egui::Color32::from_rgb(225, 226, 232),
            );
        }
        // Mid-load the shelf is scenery.
        if self.machine.load.is_none() {
            if let Some(index) = load {
                self.selected = Some(index);
                self.machine_insert(index);
            } else if let Some(index) = open {
                self.selected = Some(index);
                self.open_case(index);
            }
        }
    }

    /// What says the shelf is longer than the window and moves it: an arrow
    /// at each end that scrolls while held, and a bar along the board showing
    /// which part of the row is in view.
    fn shelf_scroller(
        &mut self,
        ui: &mut egui::Ui,
        strip: egui::Rect,
        board: egui::Rect,
        total: f32,
        room: f32,
        alpha: f32,
    ) {
        let painter = ui.painter_at(strip);
        let most = total - room;
        let step = 900.0 * ui.ctx().input(|input| input.stable_dt).min(0.05);
        for (name, left) in [("shelf-left", true), ("shelf-right", false)] {
            let at_end = if left {
                self.machine.shelf_scroll <= 0.0
            } else {
                self.machine.shelf_scroll >= most
            };
            if at_end {
                continue;
            }
            let x = if left {
                strip.min.x
            } else {
                strip.max.x - 22.0
            };
            let spot = egui::Rect::from_min_max(
                egui::pos2(x, strip.min.y + TITLE_H),
                egui::pos2(x + 22.0, board.min.y),
            );
            let press = ui.interact(spot, ui.id().with(name), egui::Sense::click_and_drag());
            let hot = press.hovered();
            painter.rect_filled(
                spot,
                0.0,
                egui::Color32::from_black_alpha(((if hot { 230.0 } else { 170.0 }) * alpha) as u8),
            );
            let (c, d) = (spot.center(), if left { -5.0 } else { 5.0 });
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(d, 0.0),
                    c + egui::vec2(-d, -9.0),
                    c + egui::vec2(-d, 9.0),
                ],
                if hot { egui::Color32::WHITE } else { TEXT_DIM }.gamma_multiply(alpha),
                egui::Stroke::NONE,
            ));
            if hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if press.is_pointer_button_down_on() {
                self.machine.shelf_scroll += if left { -step } else { step };
                ui.ctx().request_repaint();
            }
        }
        self.machine.shelf_scroll = self.machine.shelf_scroll.clamp(0.0, most);
        // The bar: the part of the row in view, along the board.
        let track = board.shrink2(egui::vec2(24.0, (BOARD_H - 4.0).max(0.0) * 0.5));
        painter.rect_filled(
            track,
            2.0,
            egui::Color32::from_black_alpha((120.0 * alpha) as u8),
        );
        let thumb_w = (track.width() * room / total).max(24.0);
        let thumb_x = track.min.x + (track.width() - thumb_w) * self.machine.shelf_scroll / most;
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(thumb_x, track.min.y),
                egui::vec2(thumb_w, track.height()),
            ),
            2.0,
            TEXT_DIM.gamma_multiply(alpha),
        );
    }

    /// The shelf's own furniture: the count of what is put away, and the
    /// switch that brings it back.
    fn shelf_chrome(&mut self, ui: &mut egui::Ui, strip: egui::Rect, alpha: f32) {
        let hidden = self.hidden_count();
        if hidden == 0 && !self.show_hidden {
            return;
        }
        let label = if self.show_hidden {
            format!("{hidden} put away — hide")
        } else {
            format!("{hidden} put away — show")
        };
        let at = egui::Rect::from_min_size(
            egui::pos2(strip.min.x + 8.0, strip.min.y + 4.0),
            egui::vec2(150.0, 20.0),
        );
        let press = ui.interact(at, ui.id().with("shelf-hidden"), egui::Sense::click());
        ui.painter_at(strip).text(
            at.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            TEXT_DIM.gamma_multiply(alpha),
        );
        if press.clicked() {
            self.show_hidden = !self.show_hidden;
        }
    }
}

/// The set of hidden keys, for a caller that wants to inspect them.
pub fn hidden_keys(app: &GuiApp) -> &HashSet<String> {
    &app.cfg.hidden
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::config::Config;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn scratch(name: &str) -> PathBuf {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/shelf-tests")
            .join(format!(
                "{name}-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn app_with(root: &Path, titles: &[&str]) -> GuiApp {
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        for dir in [&cfg.games_dir, &cfg.media_dir, &cfg.bios_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for title in titles {
            std::fs::write(cfg.games_dir.join(format!("{title}.chd")), b"x").unwrap();
        }
        let mut app = GuiApp::new(None, cfg);
        app.settings_path = root.join("launcher.conf");
        app
    }

    /// Every image the shelf painted, so a spine that is claimed on screen
    /// can be counted rather than assumed.
    fn painted_images(shapes: &[egui::epaint::ClippedShape]) -> usize {
        fn walk(shape: &egui::Shape, count: &mut usize) {
            match shape {
                egui::Shape::Mesh(_) => *count += 1,
                egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, count)),
                _ => {}
            }
        }
        let mut count = 0;
        shapes.iter().for_each(|c| walk(&c.shape, &mut count));
        count
    }

    fn draw(app: &mut GuiApp, strip: egui::Rect) -> Vec<egui::epaint::ClippedShape> {
        let ctx = egui::Context::default();
        let mut shapes = Vec::new();
        // The first pass uploads the spine textures; the pass after it paints
        // them, which is the one worth looking at.
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.view_shelf(ui, strip, 1.0);
            });
            shapes = std::mem::take(&mut out.shapes);
            out.textures_delta.clear();
        }
        shapes
    }

    #[test]
    fn a_title_put_away_leaves_the_shelf_and_comes_back_on_show() {
        let root = scratch("hidden");
        let mut app = app_with(&root, &["Battle Chess (USA)", "Doom (USA)"]);
        assert_eq!(app.games.len(), 3, "two titles and the built-in demo");
        assert_eq!(app.visible_games().len(), 3);
        assert_eq!(app.hidden_count(), 0);

        app.set_hidden(0, true);
        assert!(app.is_hidden(0), "the title is put away");
        assert_eq!(app.visible_games(), vec![1, 2], "and off the shelf");
        assert_eq!(app.hidden_count(), 1);

        // "Show" does not un-hide: it puts the whole shelf back on view.
        app.show_hidden = true;
        assert_eq!(app.visible_games(), vec![0, 1, 2]);
        assert!(app.is_hidden(0), "still marked as put away");

        app.set_hidden(0, false);
        app.show_hidden = false;
        assert_eq!(app.visible_games(), vec![0, 1, 2]);
        assert_eq!(app.hidden_count(), 0);
    }

    #[test]
    fn the_shelf_is_remembered_by_disc_stem_not_by_position() {
        //! A rescan can reorder the library; what was put away must stay put
        //! away, so the key is the disc's own name.
        let root = scratch("key");
        let mut app = app_with(&root, &["Alone in the Dark (USA)"]);
        app.set_hidden(0, true);
        assert!(hidden_keys(&app).contains("Alone in the Dark (USA)"));
    }

    #[test]
    fn a_short_window_keeps_the_whole_view_for_the_machine() {
        let root = scratch("height");
        let app = app_with(&root, &["Battle Chess (USA)"]);
        assert_eq!(app.shelf_height(260.0), 0.0, "no room for both");
        // A phone in landscape is about 410 points tall once the status
        // line and the panel's own margins are taken off, and it still has
        // to reach the library.
        let phone = app.shelf_height(409.0);
        assert!(phone >= SHELF_MIN_H, "a phone gets a shelf: {phone}");
        assert!(409.0 - phone >= MACHINE_MIN_H, "and keeps its console");
        let tall = app.shelf_height(900.0);
        assert!(tall >= SHELF_MIN_H, "a tall window gets a shelf: {tall}");
        assert!(tall <= 380.0, "but never more than the strip needs: {tall}");

        // The demo tile is always there, so an empty shelf means clearing
        // the library outright.
        let mut empty = app_with(&scratch("height-empty"), &[]);
        empty.games.clear();
        empty.selected = None;
        empty.machine.tray_open = true;
        assert_eq!(empty.shelf_height(900.0), 0.0, "no discs, no shelf");
    }

    #[test]
    fn the_shelf_arrives_only_once_the_machine_has_settled() {
        let root = scratch("alpha");
        let mut app = app_with(&root, &["Battle Chess (USA)"]);
        app.machine.settled = 0.0;
        assert_eq!(app.shelf_alpha(), 0.0, "held back while the show runs");
        app.machine.settled = SHELF_WAIT;
        assert_eq!(app.shelf_alpha(), 0.0, "still nothing at the wait itself");
        app.machine.settled = SHELF_WAIT + SHELF_FADE * 0.5;
        let half = app.shelf_alpha();
        assert!((0.4..0.6).contains(&half), "half way in: {half}");
        app.machine.settled = SHELF_WAIT + SHELF_FADE * 2.0;
        assert_eq!(app.shelf_alpha(), 1.0, "and no further than fully there");
    }

    #[test]
    fn the_shelf_paints_one_spine_for_each_title_on_it() {
        let root = scratch("paint");
        let mut app = app_with(
            &root,
            &["Battle Chess (USA)", "Doom (USA)", "Flashback (USA)"],
        );
        let strip = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(600.0, 160.0));

        let four = painted_images(&draw(&mut app, strip));
        assert_eq!(four, 4, "one spine drawn per title, the demo included");

        app.set_hidden(1, true);
        let three = painted_images(&draw(&mut app, strip));
        assert_eq!(three, 3, "a title put away is not drawn");

        app.show_hidden = true;
        let back = painted_images(&draw(&mut app, strip));
        assert_eq!(
            back, 4,
            "and is drawn again while hidden titles are on show"
        );
    }

    #[test]
    fn spine_textures_are_uploaded_once_per_title() {
        let root = scratch("cache");
        let mut app = app_with(&root, &["Battle Chess (USA)"]);
        let ctx = egui::Context::default();
        let first = app.spine_texture(&ctx, 0).expect("a spine is drawn");
        let again = app.spine_texture(&ctx, 0).expect("and kept");
        assert_eq!(first.id(), again.id(), "the same texture comes back");
        assert_eq!(app.spine_cache.len(), 1);
        assert!(app.spine_texture(&ctx, 9).is_none(), "no title, no spine");
    }
}
