// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 034, The renderer / What the launcher does with it.
//! Synthetic picture and observations for visual checks; no emulated machine.

use std::time::{Duration, Instant};

use retro3do_core::enhance::present::PresentedFrame;
use retro3do_front::console::{Button, Renderer, Snapshot};
use sdl3::event::Event;
use sdl3::keyboard::Keycode;
use sdl3::mouse::MouseButton;

fn main() -> Result<(), String> {
    //! Authority: Brief 034, The renderer / What the launcher does with it.
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    let sdl = sdl3::init().map_err(|error| error.to_string())?;
    let video = sdl.video().map_err(|error| error.to_string())?;
    let window = video
        .window(
            "Console preview — P: power · E: tray · R: read · D: disc",
            960,
            720,
        )
        .position_centered()
        .resizable()
        .build()
        .map_err(|error| error.to_string())?;
    let mut renderer = Renderer::new(window)?;
    // Asymmetric RGB bars and a checkerboard reveal orientation and filtering.
    let frame = PresentedFrame {
        width: 320,
        height: 240,
        pixels: (0..240)
            .flat_map(|y| {
                (0..320).map(move |x| {
                    if y < 40 {
                        [240, 240, 240]
                    } else if x < 80 {
                        [220, 30, 30]
                    } else if x < 160 {
                        [30, 220, 30]
                    } else if x < 240 {
                        [30, 30, 220]
                    } else if (x / 8 + y / 8) % 2 == 0 {
                        [240, 200, 30]
                    } else {
                        [10; 3]
                    }
                })
            })
            .collect(),
    };
    renderer.picture(&frame)?;
    assert!(renderer
        .picture(&PresentedFrame {
            width: 1,
            height: 1,
            pixels: vec![]
        })
        .is_err());
    let mut state = Snapshot {
        running: true,
        reading: false,
        disc_revision: 1,
    };
    renderer.console.observe(state);
    let mut events = sdl.event_pump().map_err(|error| error.to_string())?;
    let start = Instant::now();
    let mut last = start;
    loop {
        for event in events.poll_iter() {
            let button = match event {
                Event::Quit { .. } => return Ok(()),
                Event::KeyDown {
                    keycode: Some(Keycode::P),
                    repeat: false,
                    ..
                } => Some(Button::Power),
                Event::KeyDown {
                    keycode: Some(Keycode::E),
                    repeat: false,
                    ..
                } => Some(Button::OpenClose),
                Event::KeyDown {
                    keycode: Some(Keycode::R),
                    repeat: false,
                    ..
                } => {
                    state.reading = !state.reading;
                    None
                }
                Event::KeyDown {
                    keycode: Some(Keycode::D),
                    repeat: false,
                    ..
                } => {
                    state.disc_revision += 1;
                    None
                }
                Event::MouseButtonDown {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } => renderer.pick(x, y),
                Event::MouseButtonUp { .. } | Event::KeyUp { .. } => {
                    renderer.console.release();
                    None
                }
                _ => None,
            };
            if let Some(button) = button {
                renderer.console.press(button);
                if button == Button::Power {
                    state.running = !state.running;
                }
            }
        }
        if smoke {
            state.reading = start.elapsed() < Duration::from_secs(2);
            state.disc_revision = if state.reading { 1 } else { 2 };
            if start.elapsed() > Duration::from_secs(4) {
                println!("console GPU smoke: picture, observations and tray playback rendered");
                return Ok(());
            }
        }
        renderer.console.observe(state);
        let now = Instant::now();
        renderer.draw(now.duration_since(last))?;
        last = now;
        std::thread::sleep(Duration::from_millis(16));
    }
}
