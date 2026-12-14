// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// Original host code; no earlier emulator implementation read or adapted.

//! The on-screen 3DO control pad: a d-pad, A/B/C, the two shoulders and the
//! P (play) and X (stop) buttons, drawn over the picture and driven by
//! fingers.
//!
//! It is shown on iOS while no game controller is connected, and on any host
//! when `RETRO3DO_TOUCH_PAD` is set (the mouse then stands in for one finger,
//! which is how the layout is exercised on a desktop). The layout and the
//! hit-testing are pure functions of a rectangle and a set of touch points, so
//! they are tested without a window.

use std::collections::HashMap;

use eframe::egui::{self, Align2, Color32, Event, FontId, Pos2, Rect, Stroke, TouchPhase, Vec2};

use super::PadButton;

/// How a control reads a finger.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// The d-pad: a finger anywhere within `radius` of `center` presses the
    /// directions it leans toward, so diagonals work.
    Dpad { center: Pos2, radius: f32 },
    /// A round button.
    Round {
        center: Pos2,
        radius: f32,
        button: PadButton,
    },
    /// A rectangular button.
    Block { rect: Rect, button: PadButton },
}

/// How wide the bottom row is, in units: the d-pad's reach from the left edge
/// and the A/B/C arc's from the right, with room for a finger on each.
const BOTTOM_ROW_UNITS: f32 = 12.0;

/// Where the controls sit inside `area` (the safe content rectangle).
fn layout(area: Rect) -> Vec<Shape> {
    // One unit scales every control with the height of the screen, with the
    // width so the d-pad and the A/B/C arc never share a finger on a narrow
    // window, and with a ceiling so an iPad is not buried under thumb-sized
    // dinner plates.
    let u = (area.height() * 0.085)
        .min(area.width() / BOTTOM_ROW_UNITS)
        .clamp(16.0, 52.0);
    let (l, r, t, b) = (area.left(), area.right(), area.top(), area.bottom());
    let mut shapes = vec![Shape::Dpad {
        center: Pos2::new(l + 2.7 * u, b - 2.9 * u),
        radius: 2.3 * u,
    }];
    for (button, back) in [
        (PadButton::A, 5.0),
        (PadButton::B, 3.2),
        (PadButton::C, 1.4),
    ] {
        shapes.push(Shape::Round {
            center: Pos2::new(r - back * u - 0.3 * u, b - 1.9 * u),
            radius: 0.85 * u,
            button,
        });
    }
    let shoulder = Vec2::new(2.6 * u, 1.0 * u);
    let shoulder_top = t + 46.0 + 0.4 * u;
    shapes.push(Shape::Block {
        rect: Rect::from_min_size(Pos2::new(l + 0.4 * u, shoulder_top), shoulder),
        button: PadButton::LeftShift,
    });
    shapes.push(Shape::Block {
        rect: Rect::from_min_size(Pos2::new(r - 0.4 * u - shoulder.x, shoulder_top), shoulder),
        button: PadButton::RightShift,
    });
    // P and X sit above the arc rather than between the thumbs: on a narrow
    // window the bottom row is the d-pad's and the arc's alone.
    let pill = Vec2::new(1.9 * u, 0.9 * u);
    let pill_top = b - 4.4 * u;
    shapes.push(Shape::Block {
        rect: Rect::from_min_size(
            Pos2::new(r - 0.4 * u - 0.6 * u - 2.0 * pill.x, pill_top),
            pill,
        ),
        button: PadButton::Play,
    });
    shapes.push(Shape::Block {
        rect: Rect::from_min_size(Pos2::new(r - 0.4 * u - pill.x, pill_top), pill),
        button: PadButton::Stop,
    });
    shapes
}

/// The buttons held by `touches` over a pad laid out in `area`, as the same
/// `1 << PadButton` mask the keyboard and gamepads produce.
pub fn mask_for(area: Rect, touches: impl IntoIterator<Item = Pos2>) -> u32 {
    let shapes = layout(area);
    let mut mask = 0;
    for point in touches {
        // One finger presses one control. The buttons are asked first: the
        // d-pad's ring reaches past its drawn circle, and on a narrow window it
        // would otherwise swallow the A/B/C discs beside it and steer while
        // the player meant to press a button.
        let mut pressed = 0;
        for shape in &shapes {
            pressed |= match *shape {
                Shape::Dpad { .. } => 0,
                Shape::Round {
                    center,
                    radius,
                    button,
                } => {
                    // A finger is wider than the drawn disc.
                    if point.distance(center) <= radius * 1.25 {
                        button.mask()
                    } else {
                        0
                    }
                }
                Shape::Block { rect, button } => {
                    if rect.expand(rect.height() * 0.25).contains(point) {
                        button.mask()
                    } else {
                        0
                    }
                }
            };
        }
        if pressed == 0 {
            for shape in &shapes {
                if let Shape::Dpad { center, radius } = *shape {
                    pressed = dpad_mask(center, radius, point);
                }
            }
        }
        mask |= pressed;
    }
    mask
}

fn dpad_mask(center: Pos2, radius: f32, point: Pos2) -> u32 {
    let offset = point - center;
    if offset.length() > radius * 1.3 {
        return 0;
    }
    // The dead centre is no direction at all.
    let dead = radius * 0.28;
    let mut mask = 0;
    if offset.x < -dead {
        mask |= PadButton::Left.mask();
    }
    if offset.x > dead {
        mask |= PadButton::Right.mask();
    }
    if offset.y < -dead {
        mask |= PadButton::Up.mask();
    }
    if offset.y > dead {
        mask |= PadButton::Down.mask();
    }
    mask
}

/// Live finger positions, and the drawing of the pad.
#[derive(Default)]
pub struct TouchPad {
    fingers: HashMap<u64, Pos2>,
}

/// Whether the pad should be offered on this host.
pub fn enabled_by_host() -> bool {
    cfg!(target_os = "ios") || std::env::var_os("RETRO3DO_TOUCH_PAD").is_some()
}

impl TouchPad {
    /// Fold this frame's touch events in and return the held-button mask. The
    /// mouse button counts as one finger so the pad can be tried on a desktop.
    pub fn read(&mut self, ctx: &egui::Context, area: Rect) -> u32 {
        ctx.input(|input| {
            for event in &input.events {
                if let Event::Touch { id, phase, pos, .. } = event {
                    match phase {
                        TouchPhase::Start | TouchPhase::Move => {
                            self.fingers.insert(id.0, *pos);
                        }
                        TouchPhase::End | TouchPhase::Cancel => {
                            self.fingers.remove(&id.0);
                        }
                    }
                }
            }
            if !cfg!(target_os = "ios") {
                match input.pointer.interact_pos() {
                    Some(pos) if input.pointer.primary_down() => {
                        self.fingers.insert(u64::MAX, pos);
                    }
                    _ => {
                        self.fingers.remove(&u64::MAX);
                    }
                }
            }
        });
        mask_for(area, self.fingers.values().copied())
    }

    /// Forget every finger, for when the pad is hidden mid-press.
    pub fn release_all(&mut self) {
        self.fingers.clear();
    }

    /// Paint the controls, lit where `held` says they are down.
    pub fn paint(&self, ctx: &egui::Context, area: Rect, held: u32) {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("retro3do-touch-pad"),
        ));
        let idle = Color32::from_white_alpha(46);
        let lit = Color32::from_white_alpha(120);
        let edge = Stroke::new(1.5, Color32::from_white_alpha(110));
        let font = |size: f32| FontId::proportional(size);
        for shape in layout(area) {
            match shape {
                Shape::Dpad { center, radius } => {
                    painter.circle(center, radius, Color32::from_white_alpha(24), edge);
                    for (button, dir) in [
                        (PadButton::Up, Vec2::new(0.0, -1.0)),
                        (PadButton::Down, Vec2::new(0.0, 1.0)),
                        (PadButton::Left, Vec2::new(-1.0, 0.0)),
                        (PadButton::Right, Vec2::new(1.0, 0.0)),
                    ] {
                        let fill = if held & button.mask() != 0 { lit } else { idle };
                        painter.circle(center + dir * radius * 0.62, radius * 0.27, fill, edge);
                    }
                }
                Shape::Round {
                    center,
                    radius,
                    button,
                } => {
                    let fill = if held & button.mask() != 0 { lit } else { idle };
                    painter.circle(center, radius, fill, edge);
                    painter.text(
                        center,
                        Align2::CENTER_CENTER,
                        label(button),
                        font(radius * 1.0),
                        Color32::from_white_alpha(200),
                    );
                }
                Shape::Block { rect, button } => {
                    let fill = if held & button.mask() != 0 { lit } else { idle };
                    painter.rect(
                        rect,
                        rect.height() * 0.5,
                        fill,
                        edge,
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label(button),
                        font(rect.height() * 0.6),
                        Color32::from_white_alpha(200),
                    );
                }
            }
        }
    }
}

fn label(button: PadButton) -> &'static str {
    match button {
        PadButton::A => "A",
        PadButton::B => "B",
        PadButton::C => "C",
        PadButton::Play => "P",
        PadButton::Stop => "X",
        PadButton::LeftShift => "L",
        PadButton::RightShift => "R",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(852.0, 393.0))
    }

    /// Every window shape the pad has to work in: a phone held sideways and
    /// upright, the narrow window a windowed iPad app can be dragged down to,
    /// and an iPad in both orientations.
    fn windows() -> [Vec2; 6] {
        [
            Vec2::new(852.0, 393.0),
            Vec2::new(393.0, 852.0),
            Vec2::new(370.0, 1027.0),
            Vec2::new(834.0, 1194.0),
            Vec2::new(1194.0, 834.0),
            Vec2::new(1366.0, 1024.0),
        ]
    }

    fn centre_in(area: Rect, button: PadButton) -> Pos2 {
        layout(area)
            .into_iter()
            .find_map(|shape| match shape {
                Shape::Round {
                    center, button: b, ..
                } if b == button => Some(center),
                Shape::Block { rect, button: b } if b == button => Some(rect.center()),
                _ => None,
            })
            .expect("button is on the pad")
    }

    #[test]
    fn every_button_but_the_dpad_answers_its_own_centre() {
        for size in windows() {
            let area = Rect::from_min_size(Pos2::ZERO, size);
            for button in [
                PadButton::A,
                PadButton::B,
                PadButton::C,
                PadButton::Play,
                PadButton::Stop,
                PadButton::LeftShift,
                PadButton::RightShift,
            ] {
                assert_eq!(
                    mask_for(area, [centre_in(area, button)]),
                    button.mask(),
                    "{button:?} in {size:?}"
                );
            }
        }
    }

    #[test]
    fn no_two_controls_are_drawn_on_top_of_each_other() {
        for size in windows() {
            let area = Rect::from_min_size(Pos2::ZERO, size);
            let drawn: Vec<Rect> = layout(area)
                .iter()
                .map(|shape| match *shape {
                    Shape::Dpad { center, radius } | Shape::Round { center, radius, .. } => {
                        Rect::from_center_size(center, Vec2::splat(radius * 2.0))
                    }
                    Shape::Block { rect, .. } => rect,
                })
                .collect();
            for (first, a) in drawn.iter().enumerate() {
                for (second, b) in drawn.iter().enumerate().skip(first + 1) {
                    assert!(!a.intersects(*b), "{first} and {second} overlap in {size:?}");
                }
            }
        }
    }

    #[test]
    fn the_dpad_still_leans_in_a_narrow_window() {
        for size in [Vec2::new(370.0, 1027.0), Vec2::new(393.0, 852.0)] {
            let area = Rect::from_min_size(Pos2::ZERO, size);
            let Shape::Dpad { center, radius } = layout(area)[0] else {
                panic!("the d-pad comes first");
            };
            let at = |dx: f32, dy: f32| mask_for(area, [center + Vec2::new(dx, dy) * radius]);
            assert_eq!(at(0.0, 0.0), 0, "{size:?}");
            assert_eq!(at(0.8, 0.0), PadButton::Right.mask(), "{size:?}");
            assert_eq!(at(0.0, -0.8), PadButton::Up.mask(), "{size:?}");
        }
    }

    #[test]
    fn the_dpad_leans_into_directions_and_diagonals() {
        let Shape::Dpad { center, radius } = layout(screen())[0] else {
            panic!("the d-pad comes first");
        };
        let at = |dx: f32, dy: f32| mask_for(screen(), [center + Vec2::new(dx, dy) * radius]);
        assert_eq!(at(0.0, 0.0), 0);
        assert_eq!(at(0.8, 0.0), PadButton::Right.mask());
        assert_eq!(at(-0.8, 0.0), PadButton::Left.mask());
        assert_eq!(at(0.0, -0.8), PadButton::Up.mask());
        assert_eq!(at(0.0, 0.8), PadButton::Down.mask());
        assert_eq!(
            at(0.6, 0.6),
            PadButton::Right.mask() | PadButton::Down.mask()
        );
        assert_eq!(at(3.0, 0.0), 0, "far outside is no press");
    }

    #[test]
    fn two_fingers_press_two_controls_and_none_means_none() {
        assert_eq!(mask_for(screen(), []), 0);
        let both = mask_for(
            screen(),
            [
                centre_in(screen(), PadButton::A),
                centre_in(screen(), PadButton::LeftShift),
            ],
        );
        assert_eq!(both, PadButton::A.mask() | PadButton::LeftShift.mask());
    }

    #[test]
    fn the_right_shoulder_hit_area_stays_below_the_chrome_icons() {
        for size in windows() {
            let area = Rect::from_min_size(Pos2::ZERO, size);
            let rect = layout(area)
                .into_iter()
                .find_map(|shape| match shape {
                    Shape::Block { rect, button } if button == PadButton::RightShift => Some(rect),
                    _ => None,
                })
                .expect("right shoulder is on the pad");
            let hit = rect.expand(rect.height() * 0.25);
            let chrome =
                Rect::from_min_size(Pos2::new(size.x - 300.0, 0.0), Vec2::new(300.0, 46.0));
            assert!(
                !hit.intersects(chrome),
                "{size:?}: {hit:?} meets {chrome:?}"
            );
        }
    }

    #[test]
    fn the_controls_stay_inside_the_screen_on_a_small_and_a_large_one() {
        for size in [Vec2::new(667.0, 375.0), Vec2::new(1366.0, 1024.0)] {
            let area = Rect::from_min_size(Pos2::ZERO, size);
            for shape in layout(area) {
                let bounds = match shape {
                    Shape::Dpad { center, radius } | Shape::Round { center, radius, .. } => {
                        Rect::from_center_size(center, Vec2::splat(radius * 2.0))
                    }
                    Shape::Block { rect, .. } => rect,
                };
                assert!(area.contains_rect(bounds), "{shape:?} in {size:?}");
            }
        }
    }
}
