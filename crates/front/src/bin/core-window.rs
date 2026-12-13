// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Direct-core display probe. This deliberately bypasses front.shell, its
//! worker, controls, picker, profiles and presentation policy.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use retro3do_core::clio::Revision;
use retro3do_core::enhance::present::Frame;
use retro3do_core::machine::{Machine, Timing};
use retro3do_core::memory::MemoryMap;
use retro3do_core::profile::Profile;
use retro3do_front::image::Image;
use sdl3::event::{Event, WindowEvent};
use sdl3::pixels::{Color, PixelFormat};
use sdl3::render::Canvas;
use sdl3::video::Window;

const USAGE: &str =
    "Usage: retro3do-core-window --rom PATH --disc PATH [--out DIRECTORY --cycles COUNT]\n\
\n\
Runs the core directly. Without --out, presents raw RGB frames in a plain SDL window.\n\
--out suppresses SDL and writes latest.ppm plus report.txt after the bounded run.";
const QUANTUM_CYCLES: u64 = 125_000;

struct Arguments {
    rom: PathBuf,
    disc: PathBuf,
    out: Option<PathBuf>,
    cycles: Option<u64>,
}

impl Arguments {
    fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Option<Self>, String> {
        let mut arguments = arguments.into_iter();
        let (mut rom, mut disc, mut out, mut cycles) = (None, None, None, None);
        while let Some(argument) = arguments.next() {
            match argument.to_str().ok_or("option names must be UTF-8")? {
                "--help" => return Ok(None),
                "--rom" => set(
                    &mut rom,
                    PathBuf::from(value(&mut arguments, "--rom")?),
                    "--rom",
                )?,
                "--disc" => set(
                    &mut disc,
                    PathBuf::from(value(&mut arguments, "--disc")?),
                    "--disc",
                )?,
                "--out" => set(
                    &mut out,
                    PathBuf::from(value(&mut arguments, "--out")?),
                    "--out",
                )?,
                "--cycles" => set(
                    &mut cycles,
                    value(&mut arguments, "--cycles")?
                        .to_str()
                        .and_then(|value| value.parse().ok())
                        .filter(|value: &u64| *value > 0)
                        .ok_or("--cycles must be a positive integer")?,
                    "--cycles",
                )?,
                unknown => return Err(format!("unknown option: {unknown}")),
            }
        }
        if out.is_some() != cycles.is_some() {
            return Err("--out and --cycles must be supplied together".into());
        }
        Ok(Some(Self {
            rom: rom.ok_or("--rom PATH is required")?,
            disc: disc.ok_or("--disc PATH is required")?,
            out,
            cycles,
        }))
    }
}

fn value(arguments: &mut impl Iterator<Item = OsString>, option: &str) -> Result<OsString, String> {
    arguments
        .next()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn set<T>(slot: &mut Option<T>, value: T, option: &str) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("{option} may only be supplied once"));
    }
    *slot = Some(value);
    Ok(())
}

struct Presenter {
    _sdl: sdl3::Sdl,
    canvas: Canvas<Window>,
    events: sdl3::EventPump,
}

impl Presenter {
    fn new() -> Result<Self, String> {
        let sdl = sdl3::init().map_err(|error| error.to_string())?;
        let video = sdl.video().map_err(|error| error.to_string())?;
        let window = video
            .window("retro3do-core direct", 960, 720)
            .position_centered()
            .resizable()
            .build()
            .map_err(|error| error.to_string())?;
        let mut canvas = window.into_canvas();
        canvas.set_draw_color(Color::RGB(0, 0, 0));
        canvas.clear();
        canvas.present();
        let events = sdl.event_pump().map_err(|error| error.to_string())?;
        Ok(Self {
            _sdl: sdl,
            canvas,
            events,
        })
    }

    fn quit_requested(&mut self) -> bool {
        self.events.poll_iter().any(|event| {
            matches!(
                event,
                Event::Quit { .. }
                    | Event::Window {
                        win_event: WindowEvent::CloseRequested,
                        ..
                    }
            )
        })
    }

    fn present(&mut self, frame: Frame<'_>) -> Result<(), String> {
        let width = u32::from(frame.mode.width);
        let height = u32::try_from(frame.height).map_err(|_| "frame height exceeds SDL range")?;
        let textures = self.canvas.texture_creator();
        let mut texture = textures
            .create_texture_streaming(PixelFormat::RGB24, width, height)
            .map_err(|error| error.to_string())?;
        texture
            .update(None, frame.pixels.as_flattened(), width as usize * 3)
            .map_err(|error| error.to_string())?;
        self.canvas.clear();
        self.canvas
            .copy(&texture, None, None)
            .map_err(|error| error.to_string())?;
        self.canvas.present();
        Ok(())
    }
}

fn write_ppm(path: &Path, frame: Frame<'_>) -> Result<(), String> {
    let mut output = BufWriter::new(File::create(path).map_err(|error| error.to_string())?);
    write!(output, "P6\n{} {}\n255\n", frame.mode.width, frame.height)
        .map_err(|error| error.to_string())?;
    output
        .write_all(frame.pixels.as_flattened())
        .map_err(|error| error.to_string())?;
    output.flush().map_err(|error| error.to_string())
}

fn run(arguments: Arguments) -> Result<(), String> {
    let rom = std::fs::read(&arguments.rom).map_err(|error| format!("read ROM: {error}"))?;
    let disc = Image::open(&arguments.disc).map_err(|error| format!("open disc: {error}"))?;
    let mut machine = Machine::new(
        Profile::Original,
        Revision::Red,
        0x0102_0000,
        MemoryMap::default(),
    );
    machine.cpu.configuration.big_endian = true;
    machine.set_timing(Timing {
        timer_period: NonZeroU32::new(200),
        video: None,
    });
    machine.enable_picture();
    machine
        .drive()
        .mount(disc)
        .map_err(|error| format!("mount disc: {error}"))?;
    let boot = machine
        .boot(&rom)
        .map_err(|error| format!("boot: {error}"))?;
    let origin = machine.cycles();
    let started = Instant::now();
    let mut frames = boot.frames;
    let mut instructions = boot.instructions;
    let mut presenter = arguments.out.is_none().then(Presenter::new).transpose()?;
    if let Some(out) = &arguments.out {
        std::fs::create_dir_all(out).map_err(|error| format!("create output: {error}"))?;
    }
    let mut stopped = boot.stopped;
    while stopped.is_none()
        && arguments
            .cycles
            .is_none_or(|limit| machine.cycles().wrapping_sub(origin) < limit)
    {
        if presenter.as_mut().is_some_and(Presenter::quit_requested) {
            break;
        }
        let run = machine.run(QUANTUM_CYCLES);
        frames = frames.saturating_add(run.frames);
        instructions = instructions.saturating_add(run.instructions);
        stopped = run.stopped;
        if run.frames != 0 {
            if let Some(frame) = machine.picture() {
                if let Some(out) = &arguments.out {
                    write_ppm(&out.join("latest.ppm"), frame)?;
                }
                if let Some(presenter) = &mut presenter {
                    presenter.present(frame)?;
                }
            }
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let fps = if elapsed == 0.0 {
        0.0
    } else {
        frames as f64 / elapsed
    };
    let report = format!(
        "cycles={} instructions={} pc={:08x} frames={} elapsed_seconds={elapsed:.3} fps={fps:.3} stopped={stopped:?}\n",
        machine.cycles(),
        instructions,
        machine.cpu.instruction_address(),
        frames,
    );
    print!("{report}");
    if let Some(out) = &arguments.out {
        std::fs::write(out.join("report.txt"), report)
            .map_err(|error| format!("write report: {error}"))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match Arguments::parse(std::env::args_os().skip(1)) {
        Ok(None) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Some(arguments)) => match run(arguments) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("retro3do-core-window: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("retro3do-core-window: {error}\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_capture_requires_both_output_and_cycle_limit() {
        let valid = Arguments::parse([
            "--rom".into(),
            "rom.bin".into(),
            "--disc".into(),
            "game.chd".into(),
            "--out".into(),
            "capture".into(),
            "--cycles".into(),
            "1".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(valid.out, Some(PathBuf::from("capture")));
        assert_eq!(valid.cycles, Some(1));
        assert!(Arguments::parse([
            "--rom".into(),
            "rom.bin".into(),
            "--disc".into(),
            "game.chd".into(),
            "--out".into(),
            "capture".into(),
        ])
        .is_err());
    }

    #[test]
    fn ppm_serializes_rgb_in_frame_order() {
        let path =
            std::env::temp_dir().join(format!("retro3do-core-window-{}.ppm", std::process::id()));
        let pixels = [[1, 2, 3], [4, 5, 6]];
        write_ppm(
            &path,
            Frame {
                mode: retro3do_core::enhance::resolution::OutputMode {
                    width: 2,
                    vdl_480res: false,
                    vdl_640sc: false,
                },
                height: 1,
                pixels: &pixels,
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06"
        );
        std::fs::remove_file(path).unwrap();
    }
}
