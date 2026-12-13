// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! C5 evidence: boot a disc's own title code and keep the frames it draws.
//!
//! Authority: SCOPE.md, milestone C5 (First title boots) and its gate; Brief
//! 044, machine.boot_title, Constraints and deliverables; Brief 037,
//! picture-out; disc.rs, ISO/IEC 9660:1988; Brief 029, front.image.
//!
//!   cargo run -p retro3do-front --example c5-title-capture -- \
//!     --disc TITLE.chd --out DIR [--frames COUNT] [--cycles COUNT]
//!
//! The disc is a read-only input: its container is decoded by the existing
//! image reader, its root-level "LaunchMe" entry is resolved by the existing
//! filesystem, and those bytes are handed to the machine's own boot path -
//! the same path the retail ROM takes. The frames the machine publishes are
//! written as P6 PPMs for the capture analysis. Nothing here names a title
//! or claims what a picture shows.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use retro3do_core::clio::Revision;
use retro3do_core::disc::Disc;
use retro3do_core::machine::{Machine, Timing};
use retro3do_core::memory::MemoryMap;
use retro3do_core::profile::Profile;
use retro3do_front::image::Image;

fn main() -> ExitCode {
    match capture() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("c5-title-capture: {error}");
            ExitCode::FAILURE
        }
    }
}

fn capture() -> Result<(), Box<dyn std::error::Error>> {
    //! Authority: Brief 052, measured title-frame evidence; Opera Hardware
    //! Specification (1993-08-18), sections 2.3.0.0 and 6.1.2.
    let mut disc_path: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut frames: u64 = 600;
    let mut cycles: u64 = 200_000_000;
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--disc" => disc_path = Some(PathBuf::from(args.next().ok_or("--disc needs a path")?)),
            "--out" => out = Some(PathBuf::from(args.next().ok_or("--out needs a path")?)),
            "--frames" => frames = args.next().ok_or("--frames needs a count")?.parse()?,
            "--cycles" => cycles = args.next().ok_or("--cycles needs a count")?.parse()?,
            "--help" => {
                println!("Usage: c5-title-capture --disc PATH --out DIR [--frames N] [--cycles N]");
                return Ok(());
            }
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let disc_path = disc_path.ok_or("usage: c5-title-capture --disc PATH --out DIR")?;
    let out = out.ok_or("usage: c5-title-capture --disc PATH --out DIR")?;
    std::fs::create_dir_all(&out)?;

    // The decoded image is the disc's own byte stream; the filesystem
    // resolves the root-level "LaunchMe" entry from it.
    // Only the resolved entry is needed; use the existing file-backed
    // decoder instead of eagerly decoding the entire disc into host RAM.
    let image = Image::with_memory_limit(&disc_path, 0)?;
    let mut disc = Disc::load(image)?;
    let mut title = Vec::new();
    if disc.copy_file(&[b"LaunchMe"], &mut title).is_err() {
        // Some retail discs (PGA Tour 96) spell the root entry lowercase.
        // Resolve the same file case-insensitively instead of assuming the
        // publisher's naming convention.
        title.clear();
        let name = disc
            .root()
            .children
            .as_ref()
            .and_then(|entries| {
                entries.iter().find(|entry| {
                    entry.children.is_none() && entry.name.eq_ignore_ascii_case(b"launchme")
                })
            })
            .map(|entry| entry.name.clone())
            .ok_or("no LaunchMe entry on the disc")?;
        disc.copy_file(&[name.as_slice()], &mut title)?;
    }
    println!(
        "LaunchMe: {} bytes; disc {:?}",
        title.len(),
        disc_path.display()
    );

    // Production FZ-1 uses GREEN MADAM (0x0102_0000) and GREEN CLIO
    // (0x0202_0000) (Opera Hardware Addresses, sections 2.1 pp.8-10 and 2.4
    // p.22), strapped big-endian (Opera Hardware Specification, section
    // 2.3.0.0). The nominal 16 us CLIO timer clock is Brief 041's.
    let mut machine = Machine::new(
        Profile::Original,
        Revision::Green,
        0x0102_0000,
        MemoryMap::default(),
    );
    machine.cpu.configuration.big_endian = true;
    machine.set_timing(Timing {
        timer_period: std::num::NonZeroU32::new(200),
        video: None,
    });
    machine.enable_picture();
    let boot = machine.boot(&title)?;
    println!(
        "boot: instructions={}, cycles={}",
        boot.instructions, boot.cycles
    );

    let mut spent = boot.cycles;
    let mut instructions = boot.instructions;
    let mut published = boot.frames;
    let mut written = 0u64;
    loop {
        // One instruction per observation keeps every published frame and
        // gives its cumulative instruction count, including boot and stop.
        let run = machine.run(1);
        spent += run.cycles;
        instructions += run.instructions;
        published += run.frames;
        if run.frames > 0 {
            if let Some(frame) = machine.picture() {
                written += 1;
                let path = out.join(format!("frame-{written:06}.ppm"));
                write_ppm(&path, frame.mode.width.into(), frame.height, frame.pixels)?;
                println!(
                    "frame {written}: {} ({}x{}), instructions={}, cycles={}",
                    path.display(),
                    frame.mode.width,
                    frame.height,
                    instructions,
                    spent
                );
            }
        }
        if let Some(reason) = run.stopped {
            println!("stopped: {reason:?}");
            break;
        }
        if written >= frames {
            println!("reached the caller's frame limit");
            break;
        }
        if spent >= cycles {
            println!("reached the caller's cycle bound");
            break;
        }
    }
    println!(
        "captured {written} frames; published {published}; instructions {instructions}; cycles {spent}; stopped {:?}",
        machine.stopped()
    );
    Ok(())
}

fn write_ppm(
    path: &Path,
    width: usize,
    height: usize,
    pixels: &[[u8; 3]],
) -> Result<(), Box<dyn std::error::Error>> {
    //! Authority: Brief 037, picture-out; host file policy, not hardware.
    // P6 RGB8, the format the headless launcher writes, so one analysis
    // reads both captures.
    let mut file = BufWriter::new(File::create(path)?);
    write!(file, "P6\n{width} {height}\n255\n")?;
    for pixel in pixels {
        file.write_all(pixel)?;
    }
    file.flush()?;
    Ok(())
}
