// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
//! Authority: Brief 030, front.speed, The two speeds / What you must write.
//! SDL3 host mechanisms, without hardware interpretation.
//! Authority: Brief 034, What the launcher does with it / The renderer.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use retro3do_core::enhance::present::PresentedFrame;
use retro3do_core::profile::Profile;
use sdl3::event::{Event, WindowEvent};
use sdl3::gamepad::{Button, Gamepad};
use sdl3::keyboard::{Keycode, Scancode};
use sdl3::mouse::MouseButton;

use crate::console::{Button as ConsoleButton, Renderer, Snapshot};

use crate::shell::{pad, Events, Host, Speed};

type Selection = Result<Option<PathBuf>, String>;

// SDL3's asynchronous native picker. No platform subprocess or disc parser.
#[link(name = "SDL3")]
extern "C" {
    fn SDL_ShowOpenFileDialog(
        callback: extern "C" fn(*mut c_void, *const *const c_char, c_int),
        userdata: *mut c_void,
        window: *mut c_void,
        filters: *const c_void,
        nfilters: c_int,
        default_location: *const c_char,
        allow_many: bool,
    );
}

extern "C" fn selected(userdata: *mut c_void, files: *const *const c_char, _filter: c_int) {
    //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
    // SAFETY: picker owns one boxed Sender until this single callback. SDL
    // lends a null-terminated UTF-8 path list for the duration of the callback.
    let sender = unsafe { Box::from_raw(userdata.cast::<Sender<Selection>>()) };
    let selection = if files.is_null() {
        Err(format!("disc picker: {}", sdl3::get_error()))
    } else {
        let first = unsafe { *files };
        if first.is_null() {
            Ok(None)
        } else {
            unsafe { CStr::from_ptr(first) }
                .to_str()
                .map(|path| Some(PathBuf::from(path)))
                .map_err(|error| format!("disc path is not UTF-8: {error}"))
        }
    };
    // Window may have closed while the native picker was running.
    let _ = sender.send(selection);
}

pub(crate) fn playback_stream(sdl: &sdl3::Sdl) -> Result<sdl3::audio::AudioStreamOwner, String> {
    let spec = sdl3::audio::AudioSpec::new(
        Some(retro3do_core::audio::clock::FZ1_PCM_HZ as i32),
        Some(2),
        Some(sdl3::audio::AudioFormat::f32_sys()),
    );
    let stream = sdl
        .audio()
        .map_err(|e| e.to_string())?
        .default_playback_device()
        .open_device_stream(Some(&spec))
        .map_err(|e| e.to_string())?;
    stream.resume().map_err(|e| e.to_string())?;
    Ok(stream)
}

pub(crate) struct SdlHost {
    epoch: Instant,
    renderer: Renderer,
    last_draw: Duration,
    events: sdl3::EventPump,
    gamepad: Option<Gamepad>,
    gamepads: sdl3::GamepadSubsystem,
    selections: Receiver<Selection>,
    sender: Sender<Selection>,
    picking: bool,
    focused: bool,
    playback: Option<sdl3::audio::AudioStreamOwner>,
    pcm: Vec<f32>,
    sdl: sdl3::Sdl,
}

impl SdlHost {
    pub(crate) fn new() -> Result<Self, String> {
        //! Authority: Brief 034, What the launcher does with it / The renderer.
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        //! Authority: Brief 030, front.speed, The two speeds.
        let sdl = sdl3::init().map_err(|error| error.to_string())?;
        let video = sdl.video().map_err(|error| error.to_string())?;
        // Initial host window only; never assume a hardware video mode.
        let window = video
            .window(
                "3DO — O: disc · P: power · E: tray · F1: original · F2: enhanced · F3: regular · F4: faster",
                960,
                720,
            )
            .position_centered()
            .resizable()
            .build()
            .map_err(|error| error.to_string())?;
        let mut renderer = Renderer::new(window)?;
        renderer.draw(Duration::ZERO)?;
        let events = sdl.event_pump().map_err(|error| error.to_string())?;
        let gamepads = sdl.gamepad().map_err(|error| error.to_string())?;
        let (sender, selections) = mpsc::channel();
        Ok(Self {
            epoch: Instant::now(),
            renderer,
            last_draw: Duration::ZERO,
            events,
            gamepad: None,
            gamepads,
            selections,
            sender,
            picking: false,
            focused: true,
            playback: None,
            pcm: Vec::new(),
            sdl,
        })
    }

    fn choose_disc(&mut self) {
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        if self.picking {
            return;
        }
        self.picking = true;
        let sender = Box::into_raw(Box::new(self.sender.clone())).cast();
        // SAFETY: SDL receives a live parent and takes the callback's userdata;
        // no borrowed filters or default path outlive this call.
        unsafe {
            SDL_ShowOpenFileDialog(
                selected,
                sender,
                self.renderer.window().raw().cast(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                false,
            );
        }
    }
}

impl Host for SdlHost {
    fn poll(&mut self) -> Result<Events, String> {
        //! Authority: Brief 034, What the launcher does with it / The renderer.
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        //! Authority: Brief 030, front.speed, What you must write.
        let mut output = Events::default();
        let mut choose = false;
        let mut presses = Vec::new();
        for event in self.events.poll_iter() {
            match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::CloseRequested,
                    ..
                } => output.quit = true,
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } => {
                    self.focused = false;
                    presses.push(None);
                }
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    ..
                } => self.focused = true,
                Event::KeyDown {
                    keycode: Some(key),
                    repeat: false,
                    ..
                } => match key {
                    Keycode::O => choose = true,
                    Keycode::P => presses.push(Some(ConsoleButton::Power)),
                    Keycode::E => presses.push(Some(ConsoleButton::OpenClose)),
                    Keycode::F1 => output.profile = Some(Profile::Original),
                    Keycode::F2 => output.profile = Some(Profile::Optimised),
                    Keycode::F3 => output.speed = Some(Speed::Regular),
                    Keycode::F4 => output.speed = Some(Speed::Faster),
                    _ => {}
                },
                Event::MouseButtonDown {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } => {
                    if let Some(button) = self.renderer.pick(x, y) {
                        presses.push(Some(button));
                    }
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    ..
                }
                | Event::KeyUp {
                    keycode: Some(Keycode::P | Keycode::E),
                    ..
                } => presses.push(None),
                Event::GamepadRemoved { .. } => self.gamepad = None,
                _ => {}
            }
        }
        for pressed in presses {
            let Some(button) = pressed else {
                self.renderer.console.release();
                continue;
            };
            self.renderer.console.press(button);
            if button == ConsoleButton::Power {
                output.power_toggle = !output.power_toggle;
            }
            if button == ConsoleButton::OpenClose && self.renderer.console.tray_open {
                choose = true;
            }
        }
        if choose && !output.quit {
            self.choose_disc();
        }
        if let Ok(selection) = self.selections.try_recv() {
            self.picking = false;
            output.disc = selection?;
        }
        if self.gamepad.is_none() {
            self.gamepad = self
                .gamepads
                .gamepads()
                .map_err(|error| error.to_string())?
                .into_iter()
                .find_map(|id| self.gamepads.open(id).ok());
        }
        if self.focused && !self.picking {
            let keyboard = self.events.keyboard_state();
            let pressed = |key, button| {
                keyboard.is_scancode_pressed(key)
                    || self.gamepad.as_ref().is_some_and(|pad| pad.button(button))
            };
            output.pad = pad(
                [
                    pressed(Scancode::Up, Button::DPadUp),
                    pressed(Scancode::Down, Button::DPadDown),
                    pressed(Scancode::Left, Button::DPadLeft),
                    pressed(Scancode::Right, Button::DPadRight),
                ],
                [
                    pressed(Scancode::Z, Button::South),
                    pressed(Scancode::X, Button::East),
                    pressed(Scancode::A, Button::West),
                    pressed(Scancode::S, Button::North),
                ],
            );
        }
        Ok(output)
    }

    fn present(&mut self, frame: &PresentedFrame) -> Result<(), String> {
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        self.renderer.picture(frame)
    }

    fn console(&mut self, snapshot: Snapshot) -> Result<(), String> {
        //! Authority: Brief 034, What the launcher does with it / The renderer.
        self.renderer.console.observe(snapshot);
        let now = self.epoch.elapsed();
        let elapsed = now.saturating_sub(self.last_draw);
        self.last_draw = now;
        self.renderer.draw(elapsed)
    }

    fn audio(&mut self, samples: &mut crate::host::AudioReader) -> Result<(), String> {
        self.pcm.clear();
        while let Some(pair) = samples.pop() {
            self.pcm.extend(pair.map(|v| v.clamp(-1.0, 1.0) as f32));
        }
        if self.pcm.is_empty() {
            return Ok(());
        }
        let stream = match &self.playback {
            Some(stream) => stream,
            None => self.playback.insert(playback_stream(&self.sdl)?),
        };
        stream
            .put_data_f32(&self.pcm)
            .map_err(|e| format!("SDL3 audio playback: {e}"))
    }

    fn wait(&mut self, duration: Duration) {
        //! Authority: Brief 030, front.speed, The two speeds.
        // Host timer precision is not specified by the corpus. Sleep without
        // spinning; the loop rechecks early wakes and includes oversleep.
        std::thread::sleep(duration);
    }
}
