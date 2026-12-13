// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: SCOPE.md, milestone C7 ("The library"); CLEAN-ROOM.md, section 6
//! ("Two profiles, one codebase"); docs/compatibility.md.
//!
//! Measure one title of the library in one profile, and write down what was
//! measured. The compatibility table is a list of measurements, never a list
//! of expectations, so the measurement has to exist as an artefact: this
//! program runs the title under a profile, captures the picture the machine
//! drew, counts what the machine took from the disc, and writes a record.
//!
//! Nothing here interprets a title, a BIOS or a disc. The ROM bytes and the
//! disc bytes are opaque inputs; the machine is the machine.
//!
//! ```sh
//! cargo run -p retro3do-front --bin compat-report -- \
//!     --rom ~/3do-library/bios/panafz1.bin \
//!     --disc "$HOME/3do-library/games/Doom (USA).chd" \
//!     --title "Doom" --slug doom --out assets/compat --frames 600
//! ```

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use retro3do_core::clio::Revision;
use retro3do_core::enhance::present::{self, DisplayCorrection};
use retro3do_core::machine::{Machine as CoreMachine, Stop};
use retro3do_core::memory::MemoryMap;
use retro3do_core::profile::Profile;

use retro3do_front::image::Image;

/// Cycles per host quantum, as the existing launcher uses. A quantum is a
/// host scheduling choice; it changes no machine clock.
const QUANTUM_CYCLES: u64 = 125_000;
/// Bus accesses recorded in the second, traced pass. Enough to see what the
/// machine was doing when it stopped, small enough to keep in a record.
const TRACED_CYCLES: u64 = 2_000_000;
/// Command bytes kept from the traced pass. The drive command packet is
/// seven bytes; the cap keeps a record readable.
const MAX_COMMAND_BYTES: usize = 64;

const USAGE: &str = "Usage: compat-report --rom PATH --disc PATH --title NAME --slug NAME [OPTIONS]

  --rom PATH            BIOS image to run (opaque bytes)
  --disc PATH           Disc image to mount (opaque bytes)
  --title NAME          Title name for the record
  --slug NAME           Short name used for the record and frame files
  --out DIRECTORY       Where the record and frames are written
                        (default: assets/compat)
  --frames COUNT        Frames to run in each profile (default: 600)
  --scale COUNT         Presentation scale for the enhanced profile
                        (default: 2; positive)
  --bios NAME           BIOS name recorded with the measurement
  --help                Show this help
";

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("compat-report: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

struct Arguments {
    rom: PathBuf,
    disc: PathBuf,
    title: String,
    slug: String,
    out: PathBuf,
    frames: u64,
    scale: usize,
    bios: String,
}

impl Arguments {
    fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Option<Self>, String> {
        let mut rom = None;
        let mut disc = None;
        let mut title = None;
        let mut slug = None;
        let mut out = None;
        let mut frames = None;
        let mut scale = None;
        let mut bios = None;
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let mut value = |name: &str| {
                arguments
                    .next()
                    .ok_or_else(|| format!("{name} requires a value"))
            };
            match argument.as_str() {
                "--help" => return Ok(None),
                "--rom" => set(&mut rom, PathBuf::from(value("--rom")?), "--rom")?,
                "--disc" => set(&mut disc, PathBuf::from(value("--disc")?), "--disc")?,
                "--title" => set(&mut title, value("--title")?, "--title")?,
                "--slug" => set(&mut slug, value("--slug")?, "--slug")?,
                "--out" => set(&mut out, PathBuf::from(value("--out")?), "--out")?,
                "--bios" => set(&mut bios, value("--bios")?, "--bios")?,
                "--frames" => {
                    let selected = value("--frames")?
                        .parse::<u64>()
                        .map_err(|_| "--frames must be a number".to_string())?;
                    set(&mut frames, selected, "--frames")?;
                }
                "--scale" => {
                    let selected = value("--scale")?
                        .parse::<usize>()
                        .map_err(|_| "--scale must be a positive integer".to_string())?;
                    if selected == 0 {
                        return Err("--scale must be a positive integer".into());
                    }
                    set(&mut scale, selected, "--scale")?;
                }
                unknown => return Err(format!("unknown option: {unknown}")),
            }
        }
        Ok(Some(Self {
            rom: rom.ok_or("--rom PATH is required")?,
            disc: disc.ok_or("--disc PATH is required")?,
            title: title.ok_or("--title NAME is required")?,
            slug: slug.ok_or("--slug NAME is required")?,
            out: out.unwrap_or_else(|| PathBuf::from("assets/compat")),
            frames: frames.unwrap_or(600),
            scale: scale.unwrap_or(2),
            bios: bios.unwrap_or_default(),
        }))
    }
}

fn set<T>(slot: &mut Option<T>, selected: T, name: &str) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("{name} may only be supplied once"));
    }
    *slot = Some(selected);
    Ok(())
}

/// The disc as the machine sees it, counting what it takes from it.
///
/// The counters are shared with the caller, because the drive takes ownership
/// of the medium and gives it back only when the drive is dropped.
struct Counted {
    image: Image,
    reads: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
}

impl Counted {
    fn open(path: &Path, reads: Arc<AtomicU64>, bytes: Arc<AtomicU64>) -> Result<Self, String> {
        let image = Image::open(path).map_err(|error| format!("open disc: {error}"))?;
        Ok(Self {
            image,
            reads,
            bytes,
        })
    }
}

impl Read for Counted {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        let count = self.image.read(output)?;
        if count != 0 {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.bytes.fetch_add(count as u64, Ordering::Relaxed);
        }
        Ok(count)
    }
}

impl Seek for Counted {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        self.image.seek(from)
    }
}

/// One frame, as it came out of the machine and as it was presented.
struct Captured {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
}

/// One profile's measurement of one title.
struct Measured {
    profile: Profile,
    frames_presented: u64,
    instructions: u64,
    cycles: u64,
    stopped: Option<String>,
    disc_reads: u64,
    disc_bytes: u64,
    native: Option<Captured>,
    presented: Option<Captured>,
    drive_commands: Vec<u8>,
    last_accesses: Vec<String>,
}

/// Measure one title in one profile.
fn measure(
    rom: &[u8],
    disc: &Path,
    profile: Profile,
    frames: u64,
    scale: usize,
) -> Result<Measured, String> {
    let reads = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let counted = Counted::open(disc, Arc::clone(&reads), Arc::clone(&bytes))?;
    let mut machine = CoreMachine::new(profile, Revision::Red, 0x0102_0000, MemoryMap::default());
    // Authority: Opera Hardware Specification, §2.3.0.0 - the ARM straps
    // big-endian. This is the machine's own configuration, not a title's.
    machine.cpu.configuration.big_endian = true;
    machine.enable_picture();
    machine
        .drive()
        .mount(counted)
        .map_err(|error| format!("mount disc: {error}"))?;
    machine
        .boot(rom)
        .map_err(|error| format!("boot ROM: {error}"))?;

    let mut presented_frames = 0u64;
    let mut instructions = 0u64;
    let mut cycles = 0u64;
    let mut stopped = None;
    let mut native = None;
    while presented_frames < frames {
        let result = machine.run(QUANTUM_CYCLES);
        instructions += result.instructions;
        cycles += result.cycles;
        if result.frames != 0 {
            presented_frames += result.frames;
            native = machine.picture().map(|frame| Captured {
                width: usize::from(frame.mode.width),
                height: frame.height,
                pixels: frame.pixels.to_vec(),
            });
        }
        if let Some(reason) = result.stopped {
            stopped = Some(describe_stop(reason));
            break;
        }
    }
    let (disc_reads, disc_bytes) = (reads.load(Ordering::Relaxed), bytes.load(Ordering::Relaxed));

    // A second, traced pass over the same deterministic start, so the record
    // can say what the machine was actually doing.
    let mut traced = CoreMachine::new(profile, Revision::Red, 0x0102_0000, MemoryMap::default());
    traced.cpu.configuration.big_endian = true;
    traced.enable_picture();
    traced
        .drive()
        .mount(Counted::open(
            disc,
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
        )?)
        .map_err(|error| format!("mount disc: {error}"))?;
    traced
        .boot(rom)
        .map_err(|error| format!("boot ROM: {error}"))?;
    traced.set_access_trace(true);
    traced.run(TRACED_CYCLES);
    let drive_commands = command_bytes(&traced);
    let last_accesses = last_accesses(&traced);

    let presented = match &native {
        Some(frame) => {
            let presented = present::present(
                profile,
                present::Frame {
                    mode: retro3do_core::enhance::resolution::OutputMode {
                        width: frame.width as u16,
                        vdl_480res: false,
                        vdl_640sc: false,
                    },
                    height: frame.height,
                    pixels: &frame.pixels,
                },
                scale,
                &DisplayCorrection::default(),
            )
            .map_err(|error| format!("present the frame: {error:?}"))?;
            Some(Captured {
                width: presented.width,
                height: presented.height,
                pixels: presented.pixels,
            })
        }
        None => None,
    };

    Ok(Measured {
        profile,
        frames_presented: presented_frames,
        instructions,
        cycles,
        stopped,
        disc_reads,
        disc_bytes,
        native,
        presented,
        drive_commands,
        last_accesses,
    })
}

/// The bytes the machine wrote to the CLIO's drive command register.
fn command_bytes(machine: &CoreMachine) -> Vec<u8> {
    const CMDSTAT: u32 = 0x0340_0580;
    machine
        .access_trace()
        .iter()
        .filter(|access| access.write && access.address == CMDSTAT)
        .take(MAX_COMMAND_BYTES)
        .map(|access| access.value as u8)
        .collect()
}

/// The last bus accesses of the traced pass, as the machine saw them.
fn last_accesses(machine: &CoreMachine) -> Vec<String> {
    const SHOWN: usize = 8;
    machine
        .access_trace()
        .iter()
        .rev()
        .take(SHOWN)
        .rev()
        .map(|access| {
            format!(
                "{} 0x{:08x} {} {}",
                if access.write { "w" } else { "r" },
                access.address,
                access.device,
                access.offset
            )
        })
        .collect()
}

fn describe_stop(stop: Stop) -> String {
    match stop {
        Stop::ResetHeld => "ResetHeld".to_string(),
        Stop::Cpu(reason) => format!("Cpu({reason})"),
        Stop::Dsp(reason) => format!("Dsp({reason})"),
        Stop::CdRom { offset, reason } => {
            format!("CdRom {{ offset: {offset}, reason: {reason} }}")
        }
        Stop::UnsupportedAccess { device, offset } => {
            format!("UnsupportedAccess {{ device: {device:?}, offset: {offset} }}")
        }
        Stop::Cel(reason) => format!("Cel({reason})"),
        Stop::Picture(reason) => format!("Picture({reason:?})"),
    }
}

/// Store a frame, reusing an identical frame already in the directory.
///
/// The frames of every title in the library are stored once, not once per
/// title: the same picture is the same evidence. The comparison is by bytes,
/// so the reuse cannot mistake one picture for another.
fn store_frame(directory: &Path, name: &str, frame: &Captured) -> Result<String, String> {
    let bytes = ppm(frame)?;
    for existing in
        fs::read_dir(directory).map_err(|error| format!("read {directory:?}: {error}"))?
    {
        let existing = existing.map_err(|error| format!("read {directory:?}: {error}"))?;
        let path = existing.path();
        if path.extension().is_some_and(|extension| extension == "ppm")
            && fs::read(&path).is_ok_and(|content| content == bytes)
        {
            return Ok(path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default());
        }
    }
    let path = directory.join(format!("{name}.ppm"));
    fs::write(&path, &bytes).map_err(|error| format!("write {path:?}: {error}"))?;
    Ok(path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default())
}

/// A binary P6 image, as the existing headless capture writes.
fn ppm(frame: &Captured) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(frame.width * frame.height * 3 + 32);
    bytes.extend_from_slice(format!("P6\n{} {}\n255\n", frame.width, frame.height).as_bytes());
    for pixel in &frame.pixels {
        bytes.extend_from_slice(pixel);
    }
    Ok(bytes)
}

/// Quote a string for the record.
fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn run() -> Result<(), String> {
    let Some(arguments) = Arguments::parse(std::env::args().skip(1))? else {
        println!("{USAGE}");
        return Ok(());
    };
    let rom = fs::read(&arguments.rom)
        .map_err(|error| format!("read ROM {}: {error}", arguments.rom.display()))?;
    let records = arguments.out.join("records");
    let frames = arguments.out.join("frames");
    fs::create_dir_all(&records).map_err(|error| format!("create {records:?}: {error}"))?;
    fs::create_dir_all(&frames).map_err(|error| format!("create {frames:?}: {error}"))?;

    let mut runs = Vec::new();
    for profile in [Profile::Original, Profile::Optimised] {
        let measured = measure(
            &rom,
            &arguments.disc,
            profile,
            arguments.frames,
            arguments.scale,
        )?;
        let native = match &measured.native {
            Some(frame) => Some(store_frame(
                &frames,
                &format!("{}-{}-native", arguments.slug, profile),
                frame,
            )?),
            None => None,
        };
        let presented = match &measured.presented {
            Some(frame) => Some(store_frame(
                &frames,
                &format!("{}-{}-presented", arguments.slug, profile),
                frame,
            )?),
            None => None,
        };
        runs.push((measured, native, presented));
    }

    let mut record = String::new();
    record.push_str("# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0\n");
    record.push_str("#\n");
    record.push_str("# A measurement of one title of the library, in both profiles.\n");
    record.push_str("# Written by `cargo run -p retro3do-front --bin compat-report`.\n");
    record.push_str("# The values are what the machine did, not what it was expected to do.\n\n");
    record.push_str(&format!("title = {}\n", quoted(&arguments.title)));
    record.push_str(&format!("slug = {}\n", quoted(&arguments.slug)));
    record.push_str(&format!(
        "dump = {}\n",
        quoted(
            arguments
                .disc
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
                .as_str()
        )
    ));
    record.push_str(&format!("bios = {}\n", quoted(&arguments.bios)));
    record.push_str(&format!("scale = {}\n", arguments.scale));
    record.push_str(&format!("frames_requested = {}\n", arguments.frames));
    for (measured, native, presented) in &runs {
        record.push_str("\n[[run]]\n");
        record.push_str(&format!(
            "profile = {}\n",
            quoted(&measured.profile.to_string())
        ));
        record.push_str(&format!(
            "frames_presented = {}\n",
            measured.frames_presented
        ));
        record.push_str(&format!("instructions = {}\n", measured.instructions));
        record.push_str(&format!("cycles = {}\n", measured.cycles));
        record.push_str(&format!(
            "stopped = {}\n",
            quoted(measured.stopped.as_deref().unwrap_or("none"))
        ));
        record.push_str(&format!("disc_reads = {}\n", measured.disc_reads));
        record.push_str(&format!("disc_bytes = {}\n", measured.disc_bytes));
        record.push_str(&format!(
            "drive_commands = {}\n",
            quoted(
                &measured
                    .drive_commands
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        ));
        match native {
            Some(name) => record.push_str(&format!("native_frame = {}\n", quoted(name))),
            None => record.push_str("native_frame = \"\"\n"),
        }
        match presented {
            Some(name) => record.push_str(&format!("presented_frame = {}\n", quoted(name))),
            None => record.push_str("presented_frame = \"\"\n"),
        }
        record.push_str("last_accesses = [\n");
        for access in &measured.last_accesses {
            record.push_str(&format!("  {},\n", quoted(access)));
        }
        record.push_str("]\n");
    }
    let path = records.join(format!("{}.toml", arguments.slug));
    fs::write(&path, record).map_err(|error| format!("write {path:?}: {error}"))?;
    println!("compat-report: wrote {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_parsed_once_each() {
        //! Authority: docs/compatibility.md, the measurement's inputs.
        let arguments = Arguments::parse(
            [
                "--rom", "rom.bin", "--disc", "disc.chd", "--title", "A Title", "--slug", "a-title",
            ]
            .into_iter()
            .map(String::from),
        )
        .unwrap()
        .unwrap();
        assert_eq!(arguments.rom, PathBuf::from("rom.bin"));
        assert_eq!(arguments.disc, PathBuf::from("disc.chd"));
        assert_eq!(arguments.title, "A Title");
        assert_eq!(arguments.slug, "a-title");
        assert_eq!(arguments.out, PathBuf::from("assets/compat"));
        assert_eq!(arguments.frames, 600);
        assert_eq!(arguments.scale, 2);
        for invalid in [
            vec!["--rom", "r", "--rom", "r2"],
            vec!["--scale", "0"],
            vec!["--scale", "x"],
            vec!["--frames", "x"],
            vec!["--unknown"],
            vec!["--rom"],
        ] {
            assert!(Arguments::parse(invalid.into_iter().map(String::from)).is_err());
        }
        assert!(Arguments::parse(["--help".to_string()]).unwrap().is_none());
    }

    #[test]
    fn a_frame_is_written_as_a_binary_ppm() {
        //! Authority: Brief 033, front.main, headless capture (P6 RGB8).
        let frame = Captured {
            width: 2,
            height: 2,
            pixels: vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]],
        };
        let bytes = ppm(&frame).unwrap();
        assert_eq!(&bytes[..11], b"P6\n2 2\n255\n");
        assert_eq!(bytes.len(), 11 + 12);
        assert_eq!(&bytes[11..], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn strings_are_quoted_for_the_record() {
        //! Authority: docs/compatibility.md, the record's format.
        assert_eq!(quoted("plain"), "\"plain\"");
        assert_eq!(quoted("with \"quotes\""), "\"with \\\"quotes\\\"\"");
        assert_eq!(quoted("back\\slash"), "\"back\\\\slash\"");
        assert_eq!(quoted("line\nbreak"), "\"line\\nbreak\"");
    }
}
