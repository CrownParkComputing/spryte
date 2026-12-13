// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The machine view: the console standing on the table, its drawer, the disc
//! it wears and the case that holds it, and the controls that work them.
//!
//! The machine is where the app opens. The library shelf is one button away
//! from it, and a disc picked there is put into this machine, which then
//! powers it on.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use eframe::egui;
use eframe::egui_wgpu;

use crate::gui::app::{GuiApp, View, BG, CARD, TEXT_DIM};
use crate::gui::case_art::{self, CaseArt};
use crate::gui::config::Overdrive;
use crate::gui::fz1_3d::{self, ArtSlot, Model};

/// How fast the drawer runs out or shuts, in drawer widths a second.
const TRAY_RATE: f32 = 1.2;
/// How long the spindle takes to come up to speed.
const SPINUP_SECS: f32 = 1.8;
/// The opening show: the console turns, then comes out of its carton.
const INTRO_SECS: f32 = 5.2;
/// How long the console stays in view after POWER while the drive looks
/// for a disc.
pub(crate) const BOOT_DWELL: f32 = 1.8;
/// The part of the show the turn takes.
const SPIN_FRAC: f32 = 0.45;
/// The angle the console is first seen from.
const YAW0: f32 = 0.55;
/// How far the wheel may bring the camera in or out.
const ZOOM_MIN: f32 = 0.45;
const ZOOM_MAX: f32 = 3.0;

/// Ease at both ends, so a show starts and stops without a jolt.
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The steps of putting a disc in, each played at the machine's own pace.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoadStep {
    /// The drawer runs out and whatever disc was in it lifts away.
    Eject,
    /// The new disc comes down onto the platter.
    Place,
    /// The drawer shuts on it.
    Close,
    /// The platter comes up to speed; then the machine is switched on.
    SpinUp,
}

/// A disc on its way into the machine.
pub struct Load {
    /// Which library entry is going in.
    pub game: usize,
    /// How far through the putting-in it has got.
    pub step: LoadStep,
    /// Seconds spent on the current step.
    pub t: f32,
    /// Seconds spent waiting for the disc label to finish decoding.
    pub art_wait: f32,
}

/// Everything the machine view owns: the 3D scene and the state it is
/// animated from, the drawer's own business, and the artwork on its way to
/// the GPU.
pub struct MachineState {
    /// The console, its carton and its case, loaded once.
    pub scene: Vec<Model>,
    /// The renderer built on the first paint.
    pub renderer: Option<fz1_3d::Fz1Renderer>,
    /// The animation the renderer draws from.
    pub anim: fz1_3d::Fz1State,
    /// Whether the models have been asked for yet.
    pub tried: bool,
    /// Whether the drawer is out.
    pub tray_open: bool,
    /// The wheel's own zoom, kept apart from the drawer's so the two do not
    /// fight.
    pub user_zoom: f32,
    /// The disc art on its way to the platter.
    pub disc_art: Option<PathBuf>,
    /// The disc art that has reached the GPU.
    pub disc_uploaded: Option<PathBuf>,
    /// The title whose case art has reached the GPU.
    pub case_for: Option<usize>,
    /// The title whose case is on show.
    pub case_open: Option<usize>,
    /// A disc on its way into the machine.
    pub load: Option<Load>,
    /// The opening show, 0 (sealed, about to turn) to 1 (done).
    pub intro: f32,
    /// Where the opening show is heading: 1 out of the carton, 0 back into
    /// it. Powering the machine off puts it away again.
    pub intro_goal: f32,
    /// Shut down was chosen: the window closes once the carton has shut.
    pub closing: bool,
    /// The player asked for the shelf from a running game: the machine view
    /// stays up until they go back, instead of yielding to the picture.
    pub visiting: bool,
    /// The platter's current speed, so a stopped disc winds down rather
    /// than halting mid-turn.
    pub spin_speed: f32,

    /// Seconds the console stays in view after it is switched on, while
    /// the drive spins up and the ACCESS lamp hunts for a disc. Without
    /// it the BIOS draws so quickly that the machine is gone before the
    /// player has seen it look.
    pub boot_dwell: f32,
    /// Seconds the machine has stood settled on the table. The shelf is
    /// held back this long so the console gets the view first.
    pub settled: f32,
    /// How far the shelf has scrolled when it is wider than the window.
    pub shelf_scroll: f32,
    /// Whether the shelf should scroll to bring the selection into view.
    pub shelf_follow: bool,
    /// Whether the turn in the opening show has finished.
    pub spun: bool,
    /// Whether the hamburger's menu is up.
    pub menu_open: bool,
    /// The tiled badge wallpaper: texture, drift and direction.
    pub wall: Option<egui::TextureHandle>,
    pub wall_drift: f32,
    pub wall_drift_x: f32,
    pub wall_dir: egui::Vec2,
    /// When the player last touched anything.
    pub chrome_woke: Instant,
    /// The opacity of the "drag to turn" hint.
    pub orbit_hint: f32,
    /// Seconds the orbit hint has been on screen.
    pub orbit_seen: f32,
    /// Artwork coming back from the worker thread.
    pub art_rx: Receiver<(ArtSlot, Vec<u8>)>,
    /// The other end of that channel.
    pub art_tx: Sender<(ArtSlot, Vec<u8>)>,
}

impl MachineState {
    /// A machine waiting to be drawn: no scene yet, the camera where the
    /// show starts, and an empty artwork channel.
    pub fn new() -> Self {
        let (art_tx, art_rx) = mpsc::channel();
        let anim = fz1_3d::Fz1State {
            yaw: YAW0,
            pitch: 0.38,
            zoom: 1.0,
            case_yaw: 0.35,
            case_pitch: 0.12,
            case_zoom: 1.0,
            ..Default::default()
        };
        Self {
            scene: Vec::new(),
            renderer: None,
            anim,
            tried: false,
            tray_open: false,
            user_zoom: 1.0,
            disc_art: None,
            disc_uploaded: None,
            case_for: None,
            case_open: None,
            load: None,
            intro: 0.0,
            intro_goal: 1.0,
            closing: false,
            visiting: false,
            spin_speed: 0.0,
            boot_dwell: 0.0,
            settled: 0.0,
            shelf_scroll: 0.0,
            shelf_follow: false,
            spun: false,
            menu_open: false,
            wall: None,
            wall_drift: 0.0,
            wall_drift_x: 0.0,
            wall_dir: egui::vec2(1.0, 1.0),
            chrome_woke: Instant::now(),
            orbit_hint: 1.0,
            orbit_seen: 0.0,
            art_rx,
            art_tx,
        }
    }
}

impl Default for MachineState {
    fn default() -> Self {
        Self::new()
    }
}

/// A small floating square button with a glyph: the chrome's only furniture.
fn icon_button(ui: &mut egui::Ui, glyph: &str, hint: &str) -> bool {
    let size = egui::vec2(34.0, 34.0);
    let (spot, press) = ui.allocate_exact_size(size, egui::Sense::click());
    let hot = press.hovered();
    ui.painter().rect_filled(
        spot,
        6.0,
        egui::Color32::from_black_alpha(if hot { 220 } else { 150 }),
    );
    ui.painter().text(
        spot.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(18.0),
        if hot { egui::Color32::WHITE } else { TEXT_DIM },
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    press.on_hover_text(hint).clicked()
}

/// What a lit chrome button is inked in.
const LIT: egui::Color32 = egui::Color32::from_rgb(240, 196, 40);

/// A chrome button that carries a short word and is lit while its thing is on.
fn word_icon(ui: &mut egui::Ui, word: &str, on: bool, hint: &str) -> bool {
    let size = egui::vec2(34.0, 34.0);
    let (spot, press) = ui.allocate_exact_size(size, egui::Sense::click());
    let hot = press.hovered();
    ui.painter().rect_filled(
        spot,
        6.0,
        egui::Color32::from_black_alpha(if hot { 220 } else { 150 }),
    );
    let ink = if on {
        LIT
    } else if hot {
        egui::Color32::WHITE
    } else {
        TEXT_DIM
    };
    ui.painter().text(
        spot.center(),
        egui::Align2::CENTER_CENTER,
        word,
        egui::FontId::proportional(11.0),
        ink,
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    press.on_hover_text(hint).clicked()
}

/// The Overdrive shortcut cycles through Off, 30 fps and 60 fps.
fn overdrive_icon(ui: &mut egui::Ui, mode: Overdrive) -> bool {
    let size = egui::vec2(34.0, 34.0);
    let (spot, press) = ui.allocate_exact_size(size, egui::Sense::click());
    let hot = press.hovered();
    ui.painter().rect_filled(
        spot,
        6.0,
        egui::Color32::from_black_alpha(if hot { 220 } else { 150 }),
    );
    let ink = if mode != Overdrive::Off {
        LIT
    } else if hot {
        egui::Color32::WHITE
    } else {
        TEXT_DIM
    };
    let c = spot.center() - egui::vec2(if mode != Overdrive::Off { 5.0 } else { 0.0 }, 0.0);
    // Two triangles, tip to tip off-centre: the usual bolt.
    for part in [
        [(2.0, -10.0), (-5.0, 2.0), (1.0, 2.0)],
        [(-2.0, 10.0), (5.0, -2.0), (-1.0, -2.0)],
    ] {
        ui.painter().add(egui::Shape::convex_polygon(
            part.iter().map(|&(x, y)| c + egui::vec2(x, y)).collect(),
            ink,
            egui::Stroke::NONE,
        ));
    }
    if mode != Overdrive::Off {
        ui.painter().text(
            spot.center() + egui::vec2(7.0, 0.0),
            egui::Align2::CENTER_CENTER,
            mode.fps().to_string(),
            egui::FontId::proportional(13.0),
            ink,
        );
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hint = match mode {
        Overdrive::Off => "Overdrive off. Click for 30 fps",
        Overdrive::Fps30 => "Overdrive 30 fps. Click for 60 fps",
        Overdrive::Fps60 => "Overdrive 60 fps. Click to switch off",
    };
    press.on_hover_text(hint).clicked()
}

/// The power mark, drawn: an open ring with a bar through the gap. The
/// bundled fonts carry no glyph for it.
fn power_icon(ui: &mut egui::Ui, hint: &str) -> bool {
    let size = egui::vec2(34.0, 34.0);
    let (spot, press) = ui.allocate_exact_size(size, egui::Sense::click());
    let hot = press.hovered();
    ui.painter().rect_filled(
        spot,
        6.0,
        egui::Color32::from_black_alpha(if hot { 220 } else { 150 }),
    );
    let ink = if hot { egui::Color32::WHITE } else { TEXT_DIM };
    let stroke = egui::Stroke::new(2.0, ink);
    let centre = spot.center() + egui::vec2(0.0, 1.0);
    // The ring, open for 80 degrees at the top.
    let gap = 40.0_f32.to_radians();
    let ring: Vec<egui::Pos2> = (0..=28)
        .map(|i| {
            let angle = gap + (std::f32::consts::TAU - 2.0 * gap) * i as f32 / 28.0;
            centre + 8.0 * egui::vec2(angle.sin(), -angle.cos())
        })
        .collect();
    ui.painter().add(egui::Shape::line(ring, stroke));
    ui.painter().line_segment(
        [
            centre + egui::vec2(0.0, -10.0),
            centre + egui::vec2(0.0, -2.0),
        ],
        stroke,
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    press.on_hover_text(hint).clicked()
}

/// The pair of disc marks: an arrow over the tray's bar. Eject points up and
/// out of the tray, insert points down and into it.
fn tray_icon(ui: &mut egui::Ui, insert: bool, hint: &str) -> bool {
    let size = egui::vec2(34.0, 34.0);
    let (spot, press) = ui.allocate_exact_size(size, egui::Sense::click());
    let hot = press.hovered();
    ui.painter().rect_filled(
        spot,
        6.0,
        egui::Color32::from_black_alpha(if hot { 220 } else { 150 }),
    );
    let ink = if hot { egui::Color32::WHITE } else { TEXT_DIM };
    let cx = spot.center().x;
    let bar = spot.max.y - 9.0;
    ui.painter().rect_filled(
        egui::Rect::from_min_max(egui::pos2(cx - 8.0, bar), egui::pos2(cx + 8.0, bar + 2.0)),
        0.0,
        ink,
    );
    let top = spot.min.y + 7.0;
    let (apex, base) = if insert {
        (bar - 2.0, bar - 8.0)
    } else {
        (top, top + 6.0)
    };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(cx, apex),
            egui::pos2(cx - 4.5, base),
            egui::pos2(cx + 4.5, base),
        ],
        ink,
        egui::Stroke::NONE,
    ));
    let stem = if insert {
        egui::Rect::from_min_max(egui::pos2(cx - 1.5, top), egui::pos2(cx + 1.5, base))
    } else {
        egui::Rect::from_min_max(egui::pos2(cx - 1.5, base), egui::pos2(cx + 1.5, bar - 2.0))
    };
    ui.painter().rect_filled(stem, 0.0, ink);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    press.on_hover_text(hint).clicked()
}

impl GuiApp {
    /// The machine: the console on its table with the panel of controls that
    /// work it, and the corner buttons that reach the library and settings.
    pub fn view_machine(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.view_machine_with(ui, frame.wgpu_render_state());
    }

    /// The machine view, given its GPU rather than the window it is in: the
    /// offscreen capture path has a renderer but no frame.
    pub fn view_machine_with(&mut self, ui: &mut egui::Ui, state: Option<&egui_wgpu::RenderState>) {
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, BG);
        self.wallpaper(ui, area);

        let dt = ui.ctx().input(|input| input.stable_dt).clamp(0.0, 0.1);
        self.animate_machine(dt);
        if self.machine.closing {
            if self.packed_away() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.ctx().request_repaint();
        }

        // The console takes the view; the panel of controls stands to its
        // right, so the machine is never pushed about by its own buttons.
        // The view is the console and the shelf it stands over, and nothing
        // else: the drawer and power are the model's own buttons, a title is
        // opened or put in from the shelf, and the rest lives in the menus.
        let shelf_h = self.shelf_height(area.height());
        let alpha = self.shelf_alpha();
        // The scene keeps the strip's room until the shelf arrives to claim
        // it, so the reveal is never cut off along a line the player cannot
        // see the reason for.
        let scene = egui::Rect::from_min_max(
            area.min,
            egui::pos2(area.max.x, area.max.y - shelf_h * smoothstep(alpha)),
        );
        self.draw_machine(ui, state, scene);
        let hint = if self.state.pending_boot.is_some() {
            "reading the disc - the machine comes on when it is in"
        } else if self.machine.load.is_some() || self.machine.intro < 1.0 {
            ""
        } else if self.state.running {
            "the game is running - the menu button takes you back"
        } else {
            "click a spine to look at the case - double-click to play it"
        };
        if !hint.is_empty() {
            ui.painter().text(
                egui::pos2(scene.center().x, scene.min.y + 14.0),
                egui::Align2::CENTER_CENTER,
                hint,
                egui::FontId::proportional(12.0),
                TEXT_DIM,
            );
        }
        if shelf_h > 0.0 {
            let strip =
                egui::Rect::from_min_max(egui::pos2(area.min.x, area.max.y - shelf_h), area.max);
            self.view_shelf(ui, strip, alpha);
        }
    }

    /// The bounds of the floating controls, when visible.
    pub fn chrome_overlay(&mut self, ui: &mut egui::Ui) -> Option<egui::Rect> {
        let ctx = ui.ctx().clone();
        if !self.chrome_shown(&ctx) {
            return None;
        }
        let case = self.machine.case_open;
        let loaded = self.state.disc.is_some() || self.machine.load.is_some();
        let mut menu = false;
        let mut cog = false;
        let mut off = false;
        let mut insert = false;
        let mut eject = false;
        let mut clock = false;
        let mut fps = false;
        let mut debug = false;
        let overdrive = self.cfg.overdrive;
        let (fps_on, debug_on) = (self.cfg.show_fps, self.state.debug.open);
        let controls = egui::Area::new(egui::Id::new("chrome-icons"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 12.0))
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if case.is_some() {
                        insert = tray_icon(ui, true, "Put the disc in");
                    }
                    if loaded {
                        eject = tray_icon(ui, false, "Take the disc out");
                    }
                    clock = overdrive_icon(ui, overdrive);
                    fps = word_icon(ui, "FPS", fps_on, "Show or hide the frame rate");
                    debug = word_icon(ui, "DBG", debug_on, "Debug window (F10)");
                    menu = icon_button(ui, "\u{2630}", "The menu");
                    cog = icon_button(ui, "\u{2699}", "Settings");
                    off = power_icon(ui, "Shut down: back in its box, then close");
                });
            })
            .response
            .rect;
        // The hamburger is not a dropdown: it IS the menu action — the shelf
        // from a running game, the way back into the game from the shelf,
        // exactly as the reference front end had it. Debug lives on F10,
        // power and the drawer are the console model's own buttons.
        if menu {
            self.chrome_menu();
        }
        if cog {
            self.open_settings();
        }
        if off {
            self.shut_down();
        }
        if clock {
            self.cfg.overdrive = match overdrive {
                Overdrive::Off => Overdrive::Fps30,
                Overdrive::Fps30 => Overdrive::Fps60,
                Overdrive::Fps60 => Overdrive::Off,
            };
        }
        if fps {
            self.cfg.show_fps = !self.cfg.show_fps;
        }
        if clock || fps {
            let _ = self.cfg.save_settings();
        }
        if debug {
            self.state.debug.open = !self.state.debug.open;
        }
        if insert {
            if let Some(index) = case {
                self.machine_insert(index);
            }
        }
        if eject {
            self.eject_machine();
            self.state.view = View::Machine;
        }
        Some(controls)
    }

    /// The hamburger: the shelf from a running game, and the way back into
    /// the game from the launcher over it.
    pub fn chrome_menu(&mut self) {
        if self.state.view == View::Playing {
            // A machine that is running is out of its carton already.
            if self.machine.intro < 1.0 {
                self.skip_intro();
            }
            self.machine.visiting = true;
            self.state.view = View::Machine;
        } else if self.state.running && self.state.view == View::Machine {
            self.machine.visiting = false;
            self.state.view = View::Playing;
        } else {
            self.state.view = View::Machine;
        }
    }

    /// Whether the corner buttons are up: always while the machine is on
    /// show, and for a while after a touch while a game has the window.
    pub fn chrome_shown(&mut self, ctx: &egui::Context) -> bool {
        let touched = ctx.input(|input| {
            input.pointer.any_down()
                || input.pointer.is_moving()
                || input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::PointerButton { .. }
                            | egui::Event::PointerMoved(_)
                            | egui::Event::Key { .. }
                            | egui::Event::MouseWheel { .. }
                    )
                })
        });
        if touched {
            self.machine.chrome_woke = Instant::now();
        }
        // Always on: the hamburger is the only road back to the shelf, and
        // a control that hides itself is a control nobody can find.
        true
    }

    /// The tiled 3DO badge wall behind the console, drifting slowly and
    /// turning round at the bounds rather than snapping back.
    fn wallpaper(&mut self, ui: &mut egui::Ui, area: egui::Rect) {
        const WALL_SPAN: f32 = 1400.0;
        if self.machine.wall.is_none() {
            let img = crate::gui::boot_logo::badge();
            self.machine.wall = Some(ui.ctx().load_texture(
                "3do-badge-wall",
                img,
                egui::TextureOptions::LINEAR,
            ));
        }
        let Some(tex) = self.machine.wall.clone() else {
            return;
        };
        let dt = ui.ctx().input(|input| input.stable_dt).clamp(0.0, 0.1);
        self.machine.wall_drift += dt * 8.0 * self.machine.wall_dir.y;
        self.machine.wall_drift_x += dt * 3.4 * self.machine.wall_dir.x;
        if self.machine.wall_drift.abs() > WALL_SPAN {
            self.machine.wall_dir.y = -self.machine.wall_dir.y;
            self.machine.wall_drift = self.machine.wall_drift.clamp(-WALL_SPAN, WALL_SPAN);
        }
        if self.machine.wall_drift_x.abs() > WALL_SPAN {
            self.machine.wall_dir.x = -self.machine.wall_dir.x;
            self.machine.wall_drift_x = self.machine.wall_drift_x.clamp(-WALL_SPAN, WALL_SPAN);
        }
        let pitch_y = 190.0;
        let badge_h = pitch_y;
        let badge_w = pitch_y * tex.size_vec2().x / tex.size_vec2().y.max(1.0);
        let pitch_x = badge_w * 2.1;
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let tint = egui::Color32::from_white_alpha(18);
        let painter = ui.painter();
        // Tiles are placed by their own index in the wall, not by a counter
        // that restarts at the top of the view: the brick stagger belongs to
        // the row itself, so a row crossing the edge keeps its offset.
        let (ox, oy) = (self.machine.wall_drift_x, self.machine.wall_drift);
        let row0 = ((area.min.y - oy) / pitch_y).floor() as i64 - 1;
        let row1 = ((area.max.y - oy) / pitch_y).ceil() as i64 + 1;
        for row in row0..=row1 {
            let y = oy + row as f32 * pitch_y;
            let stagger = pitch_x * 0.5 * row.rem_euclid(2) as f32;
            let col0 = ((area.min.x - ox - stagger) / pitch_x).floor() as i64 - 1;
            let col1 = ((area.max.x - ox - stagger) / pitch_x).ceil() as i64 + 1;
            for col in col0..=col1 {
                let x = ox + stagger + col as f32 * pitch_x;
                painter.image(
                    tex.id(),
                    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(badge_w, badge_h)),
                    uv,
                    tint,
                );
            }
        }
        ui.ctx().request_repaint();
    }

    /// Paint the console into `rect`. The case stands in for it while a
    /// title's case is on show.
    fn draw_machine(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<&egui_wgpu::RenderState>,
        rect: egui::Rect,
    ) -> bool {
        if !self.ensure_scene(state) {
            self.draw_machine_fallback(ui, rect);
            return false;
        }
        let Some(state) = state else {
            self.draw_machine_fallback(ui, rect);
            return false;
        };
        let ppt = ui.ctx().pixels_per_point();
        let w = (rect.width() * ppt).round().max(1.0) as u32;
        let h = (rect.height() * ppt).round().max(1.0) as u32;
        let boxed = self.machine.anim.unbox < 0.999;
        let (target, which) = match self.machine.case_open {
            Some(_) => (1, 2..3),
            None => (0, if boxed { 0..2 } else { 0..1 }),
        };
        let Some(renderer) = self.machine.renderer.as_mut() else {
            self.draw_machine_fallback(ui, rect);
            return false;
        };
        let Some(tex) = renderer.render_into(
            state,
            &self.machine.scene,
            &self.machine.anim,
            (w, h),
            target,
            which,
        ) else {
            self.draw_machine_fallback(ui, rect);
            return false;
        };
        ui.painter().image(
            tex,
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        ui.ctx().request_repaint();

        let scene = ui.interact(
            rect,
            ui.id().with("fz1-orbit"),
            egui::Sense::click_and_drag(),
        );
        if self.machine.case_open.is_some() {
            if scene.dragged() {
                let drag = scene.drag_delta();
                self.machine.anim.case_yaw += drag.x * 0.01;
                self.machine.anim.case_pitch =
                    (self.machine.anim.case_pitch - drag.y * 0.01).clamp(-1.4, 1.4);
            }
            if scene.hovered() {
                let wheel = ui.ctx().input(|input| input.smooth_scroll_delta.y);
                if wheel != 0.0 {
                    self.machine.anim.case_zoom =
                        (self.machine.anim.case_zoom * (1.0 - wheel * 0.002)).clamp(0.5, 2.5);
                }
            }
            if ui.ctx().input(|input| input.key_pressed(egui::Key::Escape)) {
                self.close_case();
            }
            ui.painter().text(
                egui::pos2(rect.center().x, rect.max.y - 16.0),
                egui::Align2::CENTER_CENTER,
                "drag to turn · wheel to zoom · Esc to return",
                egui::FontId::proportional(11.0),
                TEXT_DIM,
            );
            return true;
        }
        if boxed || self.machine.load.is_some() {
            // The unboxing and the load are shows: a click skips them.
            if scene.clicked() {
                if boxed {
                    self.skip_intro();
                } else {
                    self.finish_load();
                }
            }
            if self.machine.load.is_some() {
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.max.y - 16.0),
                    egui::Align2::CENTER_CENTER,
                    "click to skip",
                    egui::FontId::proportional(11.0),
                    TEXT_DIM,
                );
            }
            return true;
        }
        if scene.dragged() {
            let drag = scene.drag_delta();
            self.machine.anim.yaw += drag.x * 0.01;
            self.machine.anim.pitch = (self.machine.anim.pitch - drag.y * 0.01).clamp(-1.2, 1.2);
            self.machine.orbit_hint = self.machine.orbit_hint.min(0.99);
        }
        if scene.hovered() {
            let wheel = ui.ctx().input(|input| input.smooth_scroll_delta.y);
            if wheel != 0.0 {
                self.machine.user_zoom =
                    (self.machine.user_zoom * (1.0 - wheel * 0.002)).clamp(ZOOM_MIN, ZOOM_MAX);
            }
        }
        self.model_buttons(ui, rect);
        let dt = ui.ctx().input(|input| input.stable_dt).clamp(0.0, 0.1);
        if self.machine.orbit_hint > 0.0 {
            self.machine.orbit_seen += dt;
            if self.machine.orbit_seen > 6.0 || self.machine.orbit_hint < 1.0 {
                self.machine.orbit_hint = (self.machine.orbit_hint - dt / 1.2).max(0.0);
            }
            ui.painter().text(
                egui::pos2(rect.center().x, rect.max.y - 16.0),
                egui::Align2::CENTER_CENTER,
                "drag to turn · wheel to zoom · OPEN/CLOSE and POWER work",
                egui::FontId::proportional(11.0),
                TEXT_DIM.gamma_multiply(self.machine.orbit_hint),
            );
        }
        true
    }

    /// The console's own buttons, wherever the model has turned them to.
    fn model_buttons(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let Some(renderer) = self.machine.renderer.as_ref() else {
            return;
        };
        let mut hit: Option<&'static str> = None;
        for (index, (name, at, depth)) in renderer.screen_points().iter().enumerate() {
            let control = match name.as_str() {
                "PowerButton" => "power",
                "OpenCloseButton" => "tray",
                _ => continue,
            };
            if *depth < 0.0 || *depth > 1.0 {
                continue;
            }
            let centre = egui::pos2(
                rect.min.x + at[0] * rect.width(),
                rect.min.y + at[1] * rect.height(),
            );
            let size = (rect.width() * 0.05).clamp(14.0, 40.0);
            let spot = egui::Rect::from_center_size(centre, egui::vec2(size, size));
            let press = ui.interact(
                spot,
                ui.id().with(("fz1", control, index)),
                egui::Sense::click(),
            );
            if press.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().circle_stroke(
                    centre,
                    size * 0.5,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(235, 195, 95)),
                );
            }
            if press.hovered() && press.clicked_by(egui::PointerButton::Primary) {
                hit = Some(control);
            }
        }
        match (hit, self.state.running) {
            (Some("power"), false) => self.press_power(),
            (Some("power"), true) => self.power_off(),
            (Some("tray"), _) => self.toggle_machine_tray(),
            _ => {}
        }
    }

    /// The console drawn as a plain panel, for when there is no GPU to draw
    /// the model with: the machine is still there, and still says what it
    /// is doing.
    fn draw_machine_fallback(&self, ui: &mut egui::Ui, rect: egui::Rect) {
        let body = egui::Rect::from_center_size(
            rect.center(),
            egui::vec2(rect.width() * 0.62, rect.height() * 0.34),
        );
        ui.painter().rect_filled(body, 6.0, CARD);
        ui.painter().rect_stroke(
            body,
            6.0,
            egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
            egui::StrokeKind::Middle,
        );
        ui.painter().text(
            body.center(),
            egui::Align2::CENTER_CENTER,
            "FZ-1",
            egui::FontId::proportional(28.0),
            egui::Color32::from_gray(190),
        );
        let label = if self.state.running {
            "running"
        } else if self.machine.tray_open {
            "drawer open"
        } else {
            "idle"
        };
        ui.painter().text(
            egui::pos2(body.center().x, body.max.y + 18.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(12.0),
            TEXT_DIM,
        );
    }

    /// Load the scene and build the renderer, once, from egui's own wgpu
    /// device. False where there is no GPU path or no model.
    fn ensure_scene(&mut self, state: Option<&egui_wgpu::RenderState>) -> bool {
        if !self.machine.tried {
            self.machine.tried = true;
            let console = fz1_3d::load_model();
            let carton = fz1_3d::load_carton();
            let case = fz1_3d::load_case();
            if let (Some(console), Some(carton), Some(case)) = (console, carton, case) {
                self.machine.scene = vec![console, carton, case];
            }
        }
        if self.machine.scene.is_empty() {
            return false;
        }
        let Some(state) = state else {
            return false;
        };
        if self.machine.renderer.is_none() {
            self.machine.renderer = fz1_3d::Fz1Renderer::new(state, &self.machine.scene);
            // A fresh renderer has empty slots: everything is asked again.
            self.machine.disc_uploaded = None;
            self.machine.case_for = None;
        }
        self.take_art(state);
        self.machine.renderer.is_some()
    }

    /// Take any artwork that has come back from the worker thread and put it
    /// on its slot.
    fn take_art(&mut self, state: &egui_wgpu::RenderState) {
        while let Ok((slot, rgba)) = self.machine.art_rx.try_recv() {
            if let Some(renderer) = self.machine.renderer.as_mut() {
                renderer.set_art(state, slot, &rgba);
            }
            if slot == ArtSlot::Platter {
                self.machine.disc_uploaded = self.machine.disc_art.clone();
            }
        }
    }

    /// Ask the worker thread for the disc art of `index` (scanned label if
    /// present, otherwise procedural 3DO disc art via `case_art::disc`).
    fn request_platter(&mut self, index: usize) {
        let Some(game) = self.games.get(index) else {
            return;
        };
        let title = game.title.clone();
        let disc = game.disc_art.clone();
        let discs = game.discs.len().max(1);
        let tx = self.machine.art_tx.clone();
        std::thread::spawn(move || {
            let art = CaseArt {
                title,
                disc,
                discs,
                ..CaseArt::default()
            };
            let image = case_art::disc(&art);
            let _ = tx.send((ArtSlot::Platter, image.as_raw().to_vec()));
        });
    }

    /// Ask the worker thread for the sleeve of the case on show.
    fn request_case_art(&mut self, index: usize) {
        let Some(game) = self.games.get(index) else {
            return;
        };
        let art = CaseArt {
            title: game.title.clone(),
            front: game.cover.clone(),
            disc: game.disc_art.clone(),
            discs: game.discs.len(),
            ..CaseArt::default()
        };
        let tx = self.machine.art_tx.clone();
        std::thread::spawn(move || {
            let image = case_art::wrap(&art);
            let _ = tx.send((ArtSlot::Wrap, image.as_raw().to_vec()));
        });
    }

    /// Move the machine on by `dt`: the drawer, the disc, the lamps and the
    /// unboxing.
    pub fn animate_machine(&mut self, dt: f32) {
        let running = self.state.running;
        // A visit to the shelf only means something while a game runs, and
        // ends when another disc is on its way in.
        if !running || self.machine.load.is_some() {
            self.machine.visiting = false;
        }
        // The machine has drawn: the console steps aside and the picture
        // takes the view. Until then the player watches the drawer shut
        // and the ACCESS lamp hunt, which is what the hardware does.
        self.machine.boot_dwell = (self.machine.boot_dwell - dt).max(0.0);
        if self.state.running
            && self.state.view == View::Machine
            && self.state.textures.picture_live
            && self.machine.boot_dwell <= 0.0
            && self.machine.load.is_none()
            && !self.machine.visiting
        {
            self.state.view = View::Playing;
            self.state.status = match self.state.disc.as_ref() {
                Some(_) => "playing".to_string(),
                None => "no disc — the BIOS has the machine".to_string(),
            };
        }
        // The shelf waits on the machine standing settled: out of its
        // carton, with the opening show over.
        if self.machine.intro >= 1.0 && self.machine.anim.unbox >= 0.999 {
            self.machine.settled += dt;
        } else {
            self.machine.settled = 0.0;
        }
        // A machine still in its carton keeps its drawer shut: nothing opens
        // until it is out and standing on the table.
        let boxed = self.machine.anim.unbox < 0.999;
        let goal = if self.machine.tray_open && !boxed {
            1.0
        } else {
            0.0
        };
        let step = dt * TRAY_RATE;
        let gap = goal - self.machine.anim.tray;
        self.machine.anim.tray += gap.clamp(-step, step);
        self.machine.anim.tray_goal = goal;

        let platter = self.platter_game();
        self.machine.anim.disc_shown = platter.is_some();
        if self.machine.load.is_none() {
            self.machine.anim.disc_drop = if platter.is_some() { 1.0 } else { 0.0 };
        }
        // The platter takes a moment to reach speed and coasts down when
        // the machine stops, rather than halting mid-turn.
        let spin_goal = if running { 1.5 } else { 0.0 };
        let spin_step = dt * 1.2;
        self.machine.spin_speed +=
            (spin_goal - self.machine.spin_speed).clamp(-spin_step, spin_step);
        self.machine.anim.spin += dt * self.machine.spin_speed;
        self.machine.anim.lit = running;
        // The ACCESS lamp only ever shows the drive at work: spinning up,
        // the BIOS reading the disc, the drawer running.
        let spinning_up = self
            .machine
            .load
            .as_ref()
            .is_some_and(|load| load.step == LoadStep::SpinUp);
        let booting =
            running && (!self.state.textures.picture_live || self.machine.boot_dwell > 0.0);
        let drawer = (self.machine.anim.tray - goal).abs() > 0.001;
        self.machine.anim.access = if spinning_up || booting || (running && drawer) {
            ((self.machine.anim.spin * 2.0).fract() < 0.6) as u8 as f32
        } else {
            0.0
        };

        // The opening show: the turn, then the way out of the carton.
        let was = self.machine.intro;
        let step = dt / INTRO_SECS;
        let goal = self.machine.intro_goal;
        self.machine.intro = if self.machine.intro < goal {
            (self.machine.intro + step).min(goal)
        } else {
            (self.machine.intro - step).max(goal)
        };
        if was < 1.0 && self.machine.intro >= 1.0 {
            self.intro_done();
        }
        self.machine.anim.unbox =
            ((self.machine.intro - SPIN_FRAC) / (1.0 - SPIN_FRAC)).clamp(0.0, 1.0);
        if !self.machine.spun {
            let s = (self.machine.intro / SPIN_FRAC).clamp(0.0, 1.0);
            self.machine.anim.yaw = YAW0 + smoothstep(s) * std::f32::consts::TAU;
            self.machine.spun = s >= 1.0;
        }
        self.machine.anim.zoom = self.machine.user_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.advance_load(dt);
    }

    /// Out of the box: an empty machine opens its drawer for a disc.
    fn intro_done(&mut self) {
        // The machine arrives shut and empty, as one does. POWER is what
        // opens the drawer; nothing is put in for the player.
    }

    /// Skip the opening show: the console is out and standing.
    fn skip_intro(&mut self) {
        self.machine.intro = 1.0;
        self.machine.anim.unbox = 1.0;
        self.machine.anim.yaw = YAW0;
        self.machine.spun = true;
        self.intro_done();
    }

    /// The disc the platter carries this frame, if any.
    pub fn platter_game(&self) -> Option<usize> {
        match &self.machine.load {
            Some(load) => Some(load.game),
            None => self.selected.filter(|_| {
                self.state.disc.is_some() || self.machine.tray_open || self.state.running
            }),
        }
    }

    /// Start putting `index` in the machine: the drawer runs out, the old
    /// disc lifts away, the new one comes down, the drawer shuts, the platter
    /// spins up and the machine comes on.
    pub fn machine_insert(&mut self, index: usize) {
        if self.games.get(index).is_none() {
            return;
        }
        self.selected = Some(index);
        self.machine.case_open = None;
        if self.state.running {
            let _ = self.save_nvram();
            self.power_off();
        }
        self.state.disc = None;
        self.state.disc_paths.clear();
        self.state.status = "putting the disc in".to_string();
        self.machine.tray_open = true;
        self.machine.load = Some(Load {
            game: index,
            step: LoadStep::Eject,
            t: 0.0,
            art_wait: 0.0,
        });
        if self.games[index].is_demo() {
            // The demo has no disc, so there is no label to paint on the
            // platter; clearing both means the drop never waits for art.
            self.machine.disc_art = None;
            self.machine.disc_uploaded = None;
            return;
        }
        // Get the new disc's picture decoding while the drawer runs out.
        let art_key = self.games[index]
            .disc_art
            .clone()
            .unwrap_or_else(|| self.games[index].path.clone());
        if self.machine.disc_art.as_ref() != Some(&art_key) {
            self.machine.disc_art = Some(art_key);
            self.request_platter(index);
        }
    }

    /// The machine's own OPEN/CLOSE. Shutting an empty drawer is just that;
    /// opening it is a real eject.
    pub fn toggle_machine_tray(&mut self) {
        if self.machine.load.is_none() && self.machine.tray_open {
            self.machine.tray_open = false;
            if self.state.disc.is_none() {
                // Shutting it on nothing is the user taking the disc away,
                // and the machine comes up on its own BIOS, as it does.
                self.machine.disc_art = None;
                self.machine.disc_uploaded = None;
                self.machine.anim.disc_drop = 0.0;
                self.boot_what_is_in_the_drawer();
            } else {
                self.boot_what_is_in_the_drawer();
            }
        } else {
            self.eject_machine();
        }
    }

    /// Come on with whatever the shut drawer holds: the title where there
    /// is a disc, the machine's own BIOS where there is not.
    fn boot_what_is_in_the_drawer(&mut self) {
        if self.state.disc.is_some() || !self.state.disc_paths.is_empty() {
            let title = self
                .selected
                .and_then(|index| self.games.get(index))
                .map_or_else(|| "the disc".to_string(), |game| game.title.clone());
            let discs = self.state.disc_paths.len().max(1);
            self.start_disc_boot(&title, discs);
            return;
        }
        let demo = self
            .selected
            .and_then(|index| self.games.get(index))
            .is_some_and(|game| game.is_demo());
        if demo {
            // The demo brings its own ROM and needs no disc or BIOS.
            match self.power_on_demo() {
                Ok(()) => {
                    self.state.status = "playing the Spryte Original Hardware Demo".to_string();
                    self.state.textures.picture_live = false;
                    self.machine.boot_dwell = BOOT_DWELL;
                    self.state.view = View::Machine;
                }
                Err(error) => self.state.status = error,
            }
            return;
        }
        match self.power_on() {
            Ok(()) => {
                // Stay on the console while the drive spins up and the
                // ACCESS lamp hunts for a disc. The view follows the
                // picture, once the machine has actually drawn one.
                self.state.status = match self.state.disc.as_ref() {
                    Some(_) => "reading the disc".to_string(),
                    None => "no disc — the BIOS has the machine".to_string(),
                };
                self.state.textures.picture_live = false;
                self.machine.boot_dwell = BOOT_DWELL;
                self.state.view = View::Machine;
            }
            Err(error) => self.state.status = error,
        }
    }

    /// Shut down: save, switch off, shut the drawer and put the machine
    /// back in its carton. The window closes when the lid is down. POWER
    /// before then calls it off and brings the machine back out.
    pub fn shut_down(&mut self) {
        let _ = self.save_nvram();
        self.power_off();
        self.machine.tray_open = false;
        self.machine.case_open = None;
        self.machine.load = None;
        self.machine.visiting = false;
        self.machine.intro_goal = 0.0;
        self.machine.closing = true;
        self.state.view = View::Machine;
        self.state.status = "shutting down".to_string();
    }

    /// Whether the machine is back in its sealed carton.
    pub fn packed_away(&self) -> bool {
        self.machine.intro_goal <= 0.0 && self.machine.intro <= 0.0
    }

    /// The console's POWER button: the only thing that starts the machine.
    /// With a disc in the drawer the title boots; with the drawer shut on
    /// nothing the BIOS comes up on its own, which is what the hardware
    /// does. Either way the view follows the picture.
    pub fn press_power(&mut self) {
        if self.state.running {
            // Off, and the machine puts itself away.
            let _ = self.save_nvram();
            self.power_off();
            self.machine.tray_open = false;
            self.machine.case_open = None;
            self.machine.intro_goal = 0.0;
            self.state.view = View::Machine;
            self.state.status = "powered off".to_string();
            return;
        }
        if self.machine.intro_goal < 1.0 || self.machine.intro < 1.0 {
            // Still in its carton: POWER brings it out, drawer first.
            self.machine.closing = false;
            self.machine.intro_goal = 1.0;
            self.machine.tray_open = true;
            self.state.status = "drawer open — put a disc in, or shut it for the BIOS".to_string();
            return;
        }
        if self.machine.tray_open {
            // Shutting the drawer is what boots it, disc or no disc.
            self.toggle_machine_tray();
        } else {
            self.machine.tray_open = true;
            self.state.status = "drawer open — put a disc in, or shut it for the BIOS".to_string();
        }
    }

    /// Take the disc out, whatever stage the machine had reached.
    pub fn eject_machine(&mut self) {
        let cancelled = self.machine.load.take().is_some();
        // The console comes back into view and the platter winds down.
        self.state.view = View::Machine;
        self.machine.case_open = None;
        if self.state.running {
            let _ = self.save_nvram();
            self.power_off();
        }
        self.state.disc = None;
        self.state.disc_paths.clear();
        self.machine.tray_open = true;
        self.state.status = if cancelled {
            "load cancelled - the disc came out".to_string()
        } else {
            "disc ejected - it is waiting on the drawer".to_string()
        };
    }

    /// Stand the case of `index` on the table in place of the console.
    pub fn open_case(&mut self, index: usize) {
        if self.games.get(index).is_none() {
            return;
        }
        self.selected = Some(index);
        if self.machine.case_for != Some(index) {
            self.machine.anim.case_yaw = 0.35;
            self.machine.anim.case_pitch = 0.12;
            self.machine.anim.case_zoom = 1.0;
            self.request_case_art(index);
            self.machine.case_for = Some(index);
        }
        self.machine.case_open = Some(index);
    }

    /// Put the console back in place of the case.
    pub fn close_case(&mut self) {
        self.machine.case_open = None;
    }

    /// Skip whatever is left of the load: straight to the machine on.
    pub fn finish_load(&mut self) {
        let Some(load) = self.machine.load.take() else {
            return;
        };
        self.machine.tray_open = false;
        self.machine.anim.tray = 0.0;
        self.machine.anim.disc_drop = 1.0;
        let Some(game) = self.games.get(load.game) else {
            return;
        };
        let title = game.title.clone();
        let discs = game.discs.len();
        let demo = game.is_demo();
        if demo {
            // Nothing to read: the demo boots from the app's own ROM.
            match self.power_on_demo() {
                Ok(()) => {
                    self.state.status = format!("playing {title}");
                    self.state.view = View::Playing;
                }
                Err(error) => self.state.status = error,
            }
            return;
        }
        self.state.disc = Some(game.path.clone());
        self.state.disc_paths = game.discs.clone();
        self.start_disc_boot(&title, discs);
    }

    /// Open the disc in `state.disc`/`state.disc_paths` on a worker and boot
    /// when it arrives. Every disc boot goes this way: the whole-disc decode
    /// on the UI thread stops the window answering the compositor.
    pub fn start_disc_boot(&mut self, title: &str, discs: usize) {
        // The whole-disc decode is minutes of CPU frozen inside power_on if
        // it runs here. It goes to a worker; the machine boots when the
        // memory-resident image arrives in poll_pending_boot.
        let paths = self.state.disc_paths.clone();
        let single = self.state.disc.clone();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = if !paths.is_empty() {
                crate::shell::Disc::from_discs(paths)
                    .map_err(|error| format!("open disc set: {error}"))
            } else {
                match single {
                    Some(path) => crate::shell::Disc::open(&path)
                        .map_err(|error| format!("open disc {}: {error}", path.display())),
                    None => Err("no disc".to_string()),
                }
            };
            let _ = send.send(result);
        });
        self.state.pending_boot = Some(receive);
        self.state.status = format!("reading {title} ({discs} disc(s))");
        self.state.view = View::Machine;
    }

    /// Step the load along. The drawer moves on its own clock; each step
    /// waits for it.
    fn advance_load(&mut self, dt: f32) {
        let Some(load) = self.machine.load.as_mut() else {
            return;
        };
        load.t += dt;
        let tray = self.machine.anim.tray;
        match load.step {
            LoadStep::Eject => {
                if tray < 0.999 {
                    load.t = 0.0;
                    return;
                }
                load.step = LoadStep::Place;
                load.t = 0.0;
                self.machine.anim.disc_drop = 0.0;
            }
            LoadStep::Place => {
                // The disc only comes down once its picture is on it, but it
                // never waits forever for a scan that will not arrive.
                if self.machine.disc_uploaded != self.machine.disc_art && load.art_wait < 4.0 {
                    load.art_wait += dt;
                    load.t = 0.0;
                    return;
                }
                let e = (load.t / 2.2).min(1.0);
                self.machine.anim.disc_drop = e;
                if e >= 1.0 && load.t > 2.8 {
                    load.step = LoadStep::Close;
                    load.t = 0.0;
                    self.machine.tray_open = false;
                }
            }
            LoadStep::Close => {
                if tray <= 0.001 {
                    load.step = LoadStep::SpinUp;
                    load.t = 0.0;
                }
            }
            LoadStep::SpinUp => {
                if load.t >= SPINUP_SECS {
                    self.finish_load();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::config::Config;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/machine-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn app_at(root: &std::path::Path) -> GuiApp {
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        cfg.configured = true;
        for dir in [&cfg.games_dir, &cfg.media_dir, &cfg.bios_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(cfg.bios_dir.join("panafz10.bin"), retro3do_core::rom::IMAGE).unwrap();
        std::fs::write(cfg.games_dir.join("Saga (Disc 1).iso"), [0x11u8; 2048]).unwrap();
        GuiApp::new(None, cfg)
    }

    #[test]
    fn the_machine_is_where_the_app_opens() {
        let root = scratch("landing");
        let app = app_at(&root);
        assert_eq!(app.state.view, View::Machine);
    }

    #[test]
    fn the_drawer_opens_and_closes_again() {
        let root = scratch("drawer");
        let mut app = app_at(&root);
        assert!(!app.machine.tray_open);
        app.toggle_machine_tray();
        assert!(app.machine.tray_open);
        app.toggle_machine_tray();
        assert!(!app.machine.tray_open);
    }

    #[test]
    fn shut_down_packs_the_machine_away_and_power_calls_it_off() {
        let root = scratch("shutdown");
        let mut app = app_at(&root);
        for _ in 0..200 {
            app.animate_machine(0.05);
        }
        assert!(
            app.machine.anim.unbox >= 0.999,
            "it starts out of the carton"
        );
        app.shut_down();
        assert!(app.machine.closing && !app.state.running);
        assert!(!app.packed_away(), "the lid is not down yet");
        for _ in 0..200 {
            app.animate_machine(0.05);
        }
        assert!(app.packed_away(), "the carton has closed over it");
        assert!(app.machine.anim.unbox <= 0.001);
        // POWER brings it back out and the window stays.
        app.press_power();
        assert!(!app.machine.closing);
        assert_eq!(app.machine.intro_goal, 1.0);
    }

    #[test]
    fn putting_a_disc_in_walks_the_machine_to_the_game() {
        let root = scratch("insert");
        let mut app = app_at(&root);
        app.machine_insert(0);
        assert_eq!(
            app.machine.load.as_ref().map(|load| load.step),
            Some(LoadStep::Eject)
        );
        assert!(app.machine.tray_open);
        // The load runs on the machine's own clock.
        for _ in 0..600 {
            app.animate_machine(0.05);
            if app.machine.load.is_none() {
                break;
            }
        }
        assert!(app.machine.load.is_none(), "the load should have finished");
        app.complete_pending_boot();
        assert!(app.state.running, "the machine should have come on");
        assert!(app.state.disc.is_some());
        // The console stays in view while the drive looks for the disc; the
        // picture takes over once the machine has drawn one.
        assert_eq!(app.state.view, View::Machine);
        assert!(app.machine.boot_dwell > 0.0, "the lamp has time to hunt");
    }

    #[test]
    fn the_console_comes_out_of_its_carton_shut_and_empty() {
        //! Nothing is loaded or opened for the player: the machine stands
        //! there until POWER is pressed.
        let root = scratch("unbox");
        let mut app = app_at(&root);
        for _ in 0..120 {
            app.animate_machine(0.05);
        }
        assert!(app.machine.anim.unbox >= 0.999, "it is out of the carton");
        assert!(!app.machine.tray_open, "and its drawer is shut");
        assert!(app.state.disc.is_none(), "with nothing in it");
        assert!(!app.state.running, "and switched off");
    }

    #[test]
    fn shutting_the_drawer_on_a_disc_boots_that_disc() {
        //! The empty drawer brings up the BIOS; a drawer with a disc in it
        //! boots the disc. Only the first half was covered, so a change
        //! that stopped the second from booting went unnoticed.
        let root = scratch("close-on-disc");
        let mut app = app_at(&root);
        for _ in 0..120 {
            app.animate_machine(0.05);
        }

        app.press_power();
        assert!(app.machine.tray_open, "POWER runs the drawer out");

        // Put a disc in the open drawer without closing it.
        let game = app.games.first().expect("a title in the library").clone();
        app.state.disc = Some(game.path.clone());
        app.state.disc_paths = game.discs.clone();
        assert!(!app.state.running, "nothing has booted yet");

        app.toggle_machine_tray();
        assert!(!app.machine.tray_open, "the drawer is shut");
        app.complete_pending_boot();
        assert!(app.state.running, "and the disc in it booted");
        assert_eq!(
            app.state.disc.as_ref(),
            Some(&game.path),
            "the disc that booted is the one in the drawer"
        );
        assert_eq!(
            app.state.view,
            View::Machine,
            "the console holds the view while the drive reads"
        );
    }

    #[test]
    fn power_boots_the_demo_from_rom_with_no_disc_in_the_drawer() {
        //! With the demo selected and the drawer shut on nothing, POWER
        //! boots the app's own ROM instead of asking for a BIOS or a disc.
        let root = scratch("demo-power");
        let mut app = app_at(&root);
        for _ in 0..120 {
            app.animate_machine(0.05);
        }
        let demo = app.games.len() - 1;
        assert!(app.games[demo].is_demo(), "the demo is the last tile");
        app.selected = Some(demo);
        assert!(app.state.disc.is_none());

        app.press_power();
        assert!(app.machine.tray_open, "POWER runs the drawer out");
        app.press_power();
        assert!(app.state.running, "status: {}", app.state.status);
        assert!(app.state.disc.is_none(), "no disc in the drive");
        assert!(
            app.state.pending_boot.is_none(),
            "the demo never starts a disc boot"
        );
    }

    #[test]
    fn finishing_a_demo_load_powers_on_without_a_disc_boot() {
        //! The load animation ends with the machine on: for the demo there
        //! is no disc to read, so no disc boot is started.
        let root = scratch("demo-load");
        let mut app = app_at(&root);
        let demo = app.games.len() - 1;
        app.machine_insert(demo);
        assert!(app.machine.load.is_some(), "the drawer is running");
        assert!(
            app.machine.disc_art.is_none(),
            "nothing is painted on the platter"
        );
        assert!(app.state.disc.is_none());

        app.finish_load();
        assert!(app.state.running, "status: {}", app.state.status);
        assert!(app.state.disc.is_none());
        assert!(
            app.state.pending_boot.is_none(),
            "the demo never starts a disc boot"
        );
        assert_eq!(app.state.view, View::Playing);
    }

    #[test]
    fn the_platter_winds_down_instead_of_stopping_dead() {
        let root = scratch("spindown");
        let mut app = app_at(&root);
        for _ in 0..120 {
            app.animate_machine(0.05);
        }
        app.press_power();
        app.toggle_machine_tray();
        for _ in 0..40 {
            app.animate_machine(0.05);
        }
        let spinning = app.machine.spin_speed;
        assert!(spinning > 0.5, "the platter is up to speed: {spinning}");

        app.power_off();
        app.animate_machine(0.05);
        let coasting = app.machine.spin_speed;
        assert!(coasting > 0.0, "it does not halt mid-turn: {coasting}");
        assert!(coasting < spinning, "but it is slowing: {coasting}");
        for _ in 0..60 {
            app.animate_machine(0.05);
        }
        assert_eq!(app.machine.spin_speed, 0.0, "and comes to rest");
    }

    #[test]
    fn the_corner_buttons_stay_up_when_nothing_is_running() {
        let root = scratch("chrome");
        let mut app = app_at(&root);
        let ctx = egui::Context::default();
        assert!(app.chrome_shown(&ctx));
    }

    #[test]
    fn the_machine_view_draws_without_a_gpu() {
        let root = scratch("render");
        let mut app = app_at(&root);
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            // The 3D layer needs a window; the view itself must not.
            app.view_machine_with(ui, None);
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
    }

    #[test]
    fn case_view_opens_requests_art_and_closes_back_to_console() {
        let root = scratch("case");
        let mut app = app_at(&root);
        assert_eq!(app.machine.case_open, None);
        app.open_case(0);
        assert_eq!(app.machine.case_open, Some(0));
        assert_eq!(app.machine.case_for, Some(0));
        // The worker thread renders a procedural wrap sleeve even with no cover scan.
        let (slot, rgba) = app
            .machine
            .art_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("procedural case wrap should arrive");
        assert_eq!(slot, ArtSlot::Wrap);
        assert!(!rgba.is_empty());
        app.close_case();
        assert_eq!(app.machine.case_open, None);
    }

    #[test]
    fn load_place_times_out_cleanly_without_gpu_art_upload() {
        let root = scratch("art-timeout");
        let mut app = app_at(&root);
        app.skip_intro();
        app.machine_insert(0);
        assert!(app.machine.disc_art.is_some());
        assert_eq!(app.machine.disc_uploaded, None);
        // Without a GPU renderer, disc_uploaded stays None, yet LoadStep::Place
        // must time out after 4s and finish booting instead of looping forever.
        for _ in 0..400 {
            app.animate_machine(0.05);
            if app.machine.load.is_none() {
                break;
            }
        }
        assert!(
            app.machine.load.is_none(),
            "load must not hang waiting on art"
        );
        app.complete_pending_boot();
        assert!(app.state.running);
        assert_eq!(
            app.state.view,
            View::Machine,
            "console first, picture after"
        );
    }

    // Operator report: the frontend animations run too fast. Each test below
    // pins one animated quantity so the machine's motion has a real pace.

    #[test]
    fn drawer_travel_is_not_racing() {
        let root = scratch("tray-speed");
        let mut app = app_at(&root);
        app.skip_intro();
        app.machine.tray_open = false;
        app.machine.anim.tray = 0.0;
        app.machine.tray_open = true;
        // Half a second must not fling the drawer all the way out.
        for _ in 0..10 {
            app.animate_machine(0.05);
        }
        let tray = app.machine.anim.tray;
        assert!(tray < 0.8, "drawer still racing out: tray={tray}");
        // It still opens fully, just more gently.
        for _ in 0..20 {
            app.animate_machine(0.05);
        }
        assert!(
            app.machine.anim.tray >= 0.999,
            "drawer must still open fully"
        );
    }

    #[test]
    fn disc_spin_advances_slowly_once_it_is_up_to_speed() {
        let root = scratch("spin-speed");
        let mut app = app_at(&root);
        app.skip_intro();
        app.state.running = true;
        // The platter winds up first; the rate under test is the settled one.
        for _ in 0..40 {
            app.animate_machine(0.05);
        }
        app.machine.anim.spin = 0.0;
        app.animate_machine(0.1);
        let spin = app.machine.anim.spin;
        assert!(
            (spin - 0.15).abs() < 0.01,
            "disc spin should advance 0.15 per 0.1s, got {spin}"
        );
    }

    #[test]
    fn opening_show_is_not_rushed() {
        let root = scratch("intro-speed");
        let mut app = app_at(&root);
        // Three seconds in, the old 2.6s show was over; the paced one is not.
        for _ in 0..60 {
            app.animate_machine(0.05);
        }
        let intro = app.machine.intro;
        assert!(intro < 0.9, "intro still rushing: intro={intro}");
        // It still finishes eventually.
        for _ in 0..60 {
            app.animate_machine(0.05);
        }
        assert!(app.machine.intro >= 0.999, "intro must still finish");
    }

    #[test]
    fn load_spin_up_step_takes_longer() {
        let root = scratch("spinup-speed");
        let mut app = app_at(&root);
        app.skip_intro();
        app.machine.load = Some(Load {
            game: 0,
            step: LoadStep::SpinUp,
            t: 0.0,
            art_wait: 0.0,
        });
        // One second in, the old 0.9s spin-up had already booted; the paced
        // one is still spinning.
        for _ in 0..20 {
            app.animate_machine(0.05);
        }
        assert!(
            app.machine.load.is_some(),
            "spin-up should still be running at 1s"
        );
        // It still finishes once the longer spin-up elapses.
        for _ in 0..20 {
            app.animate_machine(0.05);
        }
        assert!(app.machine.load.is_none(), "spin-up must still finish");
    }

    #[test]
    fn the_shelf_goes_away_once_a_disc_is_on_its_way_in() {
        //! Specified: the shelf is offered while the drawer stands open,
        //! "and then hide it again after we have inserted the disk". The
        //! drawer is still open during the putting-in, so an open drawer
        //! alone cannot be the whole condition.
        let root = scratch("shelf-hides");
        let mut app = app_at(&root);
        app.skip_intro();
        app.toggle_machine_tray();
        assert!(app.machine.tray_open);
        assert!(
            app.shelf_height(1000.0) > 0.0,
            "the titles are on offer while the drawer waits"
        );

        app.machine_insert(0);
        assert!(app.machine.tray_open, "the drawer is still open mid-load");
        assert!(
            app.shelf_height(1000.0) == 0.0,
            "but the shelf is gone: a disc is on its way in"
        );
    }

    #[test]
    fn eject_brings_the_console_back_and_winds_the_platter_down() {
        //! Specified: "if user presses eject icon during playing game the
        //! 3do will reappear the disc will open and the cdrom will slow
        //! down to a stop from spinning. user then selects another game
        //! and vice versa."
        let root = scratch("eject-winddown");
        let mut app = app_at(&root);
        app.skip_intro();

        // Put a disc in and let the machine come up on it.
        app.machine_insert(0);
        for _ in 0..400 {
            app.animate_machine(0.05);
            if app.machine.load.is_none() {
                break;
            }
        }
        app.complete_pending_boot();
        assert!(app.state.running, "the title booted");

        // Let it reach the picture, and the platter reach speed.
        app.state.textures.picture_live = true;
        for _ in 0..80 {
            app.animate_machine(0.05);
        }
        assert_eq!(app.state.view, View::Playing, "the picture has the view");
        let spinning = app.machine.spin_speed;
        assert!(spinning > 1.0, "the platter is up to speed: {spinning}");

        // EJECT.
        app.eject_machine();
        assert_eq!(
            app.state.view,
            View::Machine,
            "the console comes back into view"
        );
        assert!(app.machine.tray_open, "and the drawer runs out");
        assert!(app.state.disc.is_none(), "the disc is out of the drive");
        assert!(!app.state.running, "and the machine has stopped");
        assert!(
            app.state.status.contains("waiting on the drawer"),
            "it says where the disc went: {:?}",
            app.state.status
        );

        // The disc stays on show while the drawer is open. Asserting
        // disc_drop straight after the eject proves nothing - it was
        // already 1.0 all through play - so this checks it is still shown
        // once the machine has stopped and the animation has caught up,
        // which is what keeps the ejected disc visible to the player.
        app.animate_machine(0.05);
        assert!(
            app.machine.anim.disc_shown,
            "the ejected disc is still on the drawer, in view"
        );
        assert_eq!(app.machine.anim.disc_drop, 1.0, "lying flat on it");

        // It coasts down rather than stopping dead.
        app.animate_machine(0.05);
        let coasting = app.machine.spin_speed;
        assert!(
            coasting < spinning && coasting > 0.0,
            "the platter slows but is still turning: {spinning} -> {coasting}"
        );
        for _ in 0..200 {
            app.animate_machine(0.05);
        }
        assert_eq!(app.machine.spin_speed, 0.0, "and in its own time it stops");

        // And the player can pick another title: the drawer is open and
        // nothing is on its way in.
        assert!(
            app.shelf_height(1000.0) > 0.0,
            "the shelf is back for the next choice"
        );
    }

    #[test]
    fn a_cold_machine_comes_out_of_its_box_drawer_first_and_boots_its_own_bios() {
        //! The console's whole start-up sequence, as the hardware does it
        //! and as this launcher is specified to show it:
        //!
        //! 1. A machine nobody has touched is in its carton with an empty
        //!    drawer. "There is never a disc in the 3DO when emulator 1st
        //!    starts."
        //! 2. POWER brings it out, drawer first. Nothing has booted yet:
        //!    "we dont do that automatically."
        //! 3. The shelf of titles is the library: up whenever the machine is
        //!    not booting a disc.
        //! 4. "if user closes tray with no disc bios boots."
        //! 5. The console holds the view while the ACCESS lamp hunts for a
        //!    disc, and gives way only once a picture exists AND the dwell
        //!    has run out. Reported broken as "currently we just see 3do
        //!    icon".
        //! 6. "if user powers off the 3do it goes back into its box."
        let root = scratch("cold-start");
        let mut app = app_at(&root);

        // 1. Cold: boxed, empty drawer, nothing running, no shelf.
        assert!(app.state.disc.is_none(), "no disc at first start");
        assert!(!app.machine.tray_open, "the drawer starts shut");
        assert!(!app.state.running, "nothing boots on its own");
        assert!(app.machine.intro < 1.0, "the machine starts in its carton");
        // The shelf is the library, not the drawer's servant: it is up
        // whenever no disc is on its way in, drawer or no drawer.
        assert!(
            app.shelf_height(1000.0) > 0.0,
            "the library shelf is offered from the start"
        );

        // 2. POWER, pressed while the machine is still in its carton. That
        // is the path the player actually takes at first start, and it is a
        // different branch of press_power from a machine already standing
        // out on the table: running the opening show first and pressing
        // POWER afterwards leaves the carton branch untested, which is how
        // this test was first written and why a mutation walked straight
        // through it.
        app.press_power();
        assert!(app.machine.tray_open, "POWER runs the drawer out");
        assert!(!app.state.running, "an open drawer has booted nothing");

        // Now let the opening show finish, as the player would watch it.
        for _ in 0..120 {
            app.animate_machine(0.05);
        }
        assert!(app.machine.intro >= 1.0, "the machine is out of its carton");
        assert!(app.machine.tray_open, "with the drawer still standing open");

        // 3. The shelf is offered exactly while the drawer stands open.
        assert!(
            app.shelf_height(1000.0) > 0.0,
            "the titles are offered while the drawer waits"
        );

        // 4. Shut it on nothing: the machine comes up on its own BIOS.
        app.toggle_machine_tray();
        assert!(!app.machine.tray_open, "the drawer is shut");
        assert!(app.state.running, "and that started the machine");
        assert!(app.state.disc.is_none(), "with no disc in it");
        assert!(
            app.state.status.contains("no disc"),
            "it says what it found: {:?}",
            app.state.status
        );

        // 5. The console stays on screen while the lamp hunts.
        assert_eq!(app.state.view, View::Machine, "the console is still shown");
        assert!(
            app.machine.boot_dwell > 0.0,
            "with a dwell to cover the hunt"
        );
        assert!(
            !app.state.textures.picture_live,
            "no picture has been drawn yet"
        );

        // A picture alone does not take the view: the dwell has to run out.
        app.state.textures.picture_live = true;
        app.animate_machine(0.1);
        assert_eq!(
            app.state.view,
            View::Machine,
            "the console holds while the dwell has time left"
        );
        app.animate_machine(BOOT_DWELL);
        assert_eq!(
            app.state.view,
            View::Playing,
            "and gives way once the picture is live and the dwell is spent"
        );

        // 6. POWER again: off, and back into its carton.
        app.press_power();
        assert!(!app.state.running, "the second press switches it off");
        assert_eq!(app.machine.intro_goal, 0.0, "and it heads back in the box");
        assert!(!app.machine.tray_open, "with the drawer shut");
        assert_eq!(app.state.view, View::Machine);
        for _ in 0..200 {
            app.animate_machine(0.05);
        }
        assert!(app.machine.anim.unbox <= 0.001, "the carton closes over it");
    }
}
