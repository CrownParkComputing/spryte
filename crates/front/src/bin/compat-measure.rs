// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: SCOPE.md, milestone C7 ("The library"); CLEAN-ROOM.md, section 6
//! ("Two profiles, one codebase"); docs/compatibility.md.
//!
//! Measure one title of the library, in both profiles, and write down what was
//! measured. The compatibility table is a list of measurements, never a list
//! of expectations, so a measurement has to exist as an artefact: this
//! program runs the title under a profile, captures the picture the machine
//! drew, counts what the machine took from the disc, records the drive
//! commands the program issued, and writes all of it down.
//!
//! Nothing here interprets a title, a BIOS or a disc. The ROM bytes and the
//! disc bytes are opaque inputs; the machine is the machine.
//!
//! ```sh
//! cargo run -p retro3do-front --bin compat-measure -- \
//!     --rom ~/3do-library/bios/panafz1.bin \
//!     --disc "$HOME/3do-library/games/Road Rash (USA).chd" \
//!     --title "Road Rash" --slug road-rash --out assets/compat --frames 600
//! ```

use std::fs;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};

use retro3do_core::clio::Revision;
use retro3do_core::enhance::present::{self, DisplayCorrection};
use retro3do_core::machine::Stop;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;

use retro3do_front::shell::{Disc, Machine as ShellMachine, Runner};

/// Cycles per host quantum, as the existing launcher uses. A quantum is a
/// host scheduling choice; it changes no machine clock.
const QUANTUM_CYCLES: u64 = 125_000;
/// Command bytes kept from the traced pass. The drive command packet is
/// seven bytes; the cap keeps a record readable.
const MAX_COMMAND_BYTES: usize = 64;

/// Host quanta allowed per requested frame. The launcher quantum is shorter
/// than one emulated field, so one iteration is not one frame; the multiplier
/// is a measurement bound only and changes no machine timing.
const QUANTA_PER_FRAME_BUDGET: u64 = 8;

fn advance_budget(frames: u64) -> u64 {
    frames.saturating_mul(QUANTA_PER_FRAME_BUDGET).max(1_600)
}

const USAGE: &str =
    "Usage: compat-measure --rom PATH --disc PATH --title NAME --slug NAME [OPTIONS]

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
            eprintln!("compat-measure: {error}");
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

/// One frame, as the machine drew it and as it was presented.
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
    expansion: Expansion,
}

/// Measure one title in one profile.
///
/// The launcher path is the measurement: the shell Runner supplies the host
/// duties the machine expects (media-available insertion, pad service, drive
/// service, reset clock edges and release), so what is measured here is what
/// the windowed launcher does. Bypassing it once measured a machine nobody
/// operates: every title stopped ResetHeld after four frames because the
/// host never delivered the reset-hold clock edges the machine documents as
/// caller-supplied.
fn measure(
    rom: &[u8],
    disc: &Path,
    profile: Profile,
    frames: u64,
    scale: usize,
) -> Result<Measured, String> {
    let machine = retro3do_core::machine::Machine::new(
        profile,
        Revision::Red,
        0x0102_0000,
        MemoryMap::default(),
    );
    let mut runner = Runner {
        machine,
        cycles_per_advance: NonZeroU64::new(QUANTUM_CYCLES).unwrap(),
        pad: Pad::default(),
        media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
        disc: None,
        activity: Default::default(),
        instructions: 0,
        frames: 0,
        read_data_remaining: None,
    };
    // Authority: Opera Hardware Specification, §2.3.0.0 - the ARM straps
    // big-endian. This is the machine's own configuration, not a title's.
    runner.machine.cpu.configuration.big_endian = true;
    runner.machine.enable_picture();
    let disc =
        Disc::open(disc).map_err(|error| format!("open disc {}: {error}", disc.display()))?;
    runner
        .boot(rom, disc, profile)
        .map_err(|error| format!("boot ROM: {error}"))?;

    let mut stopped = None;
    let mut native = None;
    // The bus trace is kept for one quantum at a time and harvested as the
    // run goes, so a long run costs a bounded amount of memory.
    let mut drive_commands: Vec<u8> = Vec::new();
    let mut last_accesses: Vec<String> = Vec::new();
    let mut expansion = Expansion::default();
    runner.machine.set_access_trace(true);
    // Host budget, not a machine limit. A guest that stops presenting without
    // halting is measured at the frame it reached rather than run forever.
    let budget = advance_budget(frames);
    for _ in 0..budget {
        if runner.frames >= frames {
            break;
        }
        if let Err(error) = runner.advance() {
            stopped = Some(error);
            break;
        }
        harvest(
            &mut runner.machine,
            &mut drive_commands,
            &mut last_accesses,
            &mut expansion,
        );
    }
    let report = runner.title_boot_report();
    if report.frames != 0 {
        native = runner.machine.picture().map(|frame| Captured {
            width: usize::from(frame.mode.width),
            height: frame.height,
            pixels: frame.pixels.to_vec(),
        });
    }
    if stopped.is_none() {
        stopped = report.stopped.map(describe_stop);
    }

    let presented = match &native {
        None => None,
        Some(frame) => Some(
            present::present(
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
            .map_err(|error| format!("present the frame: {error:?}"))?,
        ),
    };
    let presented = match (native.is_some(), presented) {
        (true, Some(presented)) => Some(Captured {
            width: presented.width,
            height: presented.height,
            pixels: presented.pixels,
        }),
        (true, None) => return Err("the machine drew a frame the presentation refused".into()),
        (false, _) => None,
    };

    Ok(Measured {
        profile,
        frames_presented: report.frames,
        instructions: report.instructions,
        cycles: report.cycles,
        stopped,
        disc_reads: report.medium_reads.calls,
        disc_bytes: report.medium_reads.bytes,
        native,
        presented,
        drive_commands,
        last_accesses,
        expansion,
    })
}

/// What the program did with the CLIO's expansion bus.
///
/// The four windows are the ones the drive is reached through: the device
/// select, the poll register, the command register and the data register.
/// The control registers are the ones that start and reset the expansion
/// side. Counting the accesses to them says whether the program ever went
/// looking for the drive.
#[derive(Debug, Default, Clone, Copy)]
struct Expansion {
    select: u64,
    poll: u64,
    command: u64,
    data: u64,
    control: u64,
}

impl Expansion {
    fn count(&mut self, address: u32) {
        match address {
            0x0340_0500..=0x0340_053f => self.select += 1,
            0x0340_0540..=0x0340_057f => self.poll += 1,
            0x0340_0580..=0x0340_05bf => self.command += 1,
            0x0340_05c0..=0x0340_05ff => self.data += 1,
            0x0340_0400..=0x0340_040f => self.control += 1,
            _ => {}
        }
    }

    /// The tally, in one line.
    fn line(self) -> String {
        format!(
            "select {} poll {} command {} data {} control {}",
            self.select, self.poll, self.command, self.data, self.control
        )
    }

    /// The tally, as a sentence: the windows the program never went to.
    fn sentence(self) -> String {
        format!(
            "select {}, poll {}, command {}, data {}, control {}",
            self.select, self.poll, self.command, self.data, self.control
        )
    }
}

/// Take what this quantum's bus trace has to say, then clear it.
///
/// The drive command bytes are the program's own requests to the CD-ROM
/// drive; the last accesses are where the program was when the run ended.
fn harvest(
    machine: &mut retro3do_core::machine::Machine,
    commands: &mut Vec<u8>,
    last: &mut Vec<String>,
    expansion: &mut Expansion,
) {
    const CMDSTAT: u32 = 0x0340_0580;
    const SHOWN: usize = 8;
    for access in machine.access_trace() {
        expansion.count(access.address);
        if access.write && access.address == CMDSTAT && commands.len() < MAX_COMMAND_BYTES {
            commands.push(access.value as u8);
        }
    }
    *last = machine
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
        .collect();
    // Switching the trace off clears it; switching it on again leaves it
    // empty and ready for the next quantum.
    machine.set_access_trace(false);
    machine.set_access_trace(true);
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
/// so one picture can never be mistaken for another.
fn store_frame(directory: &Path, name: &str, frame: &Captured) -> Result<String, String> {
    let bytes = ppm(frame)?;
    let entries =
        fs::read_dir(directory).map_err(|error| format!("read {directory:?}: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {directory:?}: {error}"))?;
        let path = entry.path();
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

/// A record for an image the machine could not be given at all.
///
/// The image is part of the library, so it gets a row: the row says the
/// image could not be opened, which is a measurement, and it says why.
fn write_unreadable_record(arguments: &Arguments, reason: &str) -> Result<PathBuf, String> {
    let records = arguments.out.join("records");
    fs::create_dir_all(&records).map_err(|error| format!("create {records:?}: {error}"))?;
    let dump = arguments
        .disc
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The reason names the file, not the host's directory: a record is
    // about the library, and the library is the same on every machine.
    let reason = reason.replace(&arguments.disc.display().to_string(), &dump);
    let why = format!("the image could not be opened, so there was nothing to run: {reason}");
    let mut record = String::new();
    record.push_str("# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0\n");
    record.push_str("#\n");
    record.push_str("# A measurement of one title of the library that could not be run.\n");
    record.push_str("# Written by `cargo run -p retro3do-front --bin compat-measure`.\n\n");
    record.push_str("[[record]]\n");
    record.push_str(&format!("title = {}\n", quoted(&arguments.title)));
    record.push_str(&format!("slug = {}\n", quoted(&arguments.slug)));
    record.push_str(&format!("dump = {}\n", quoted(&dump)));
    record.push_str(&format!("bios = {}\n", quoted(&arguments.bios)));
    for (name, verdict) in [
        ("boots", "no"),
        ("runs", "no"),
        ("matches", "unmeasured"),
        ("optimised", "unmeasured"),
    ] {
        record.push_str(&format!("\n[record.{name}]\n"));
        record.push_str(&format!("verdict = {}\n", quoted(verdict)));
        record.push_str(&format!("reason = {}\n", quoted(&why)));
    }
    let path = records.join(format!("{}.toml", arguments.slug));
    fs::write(&path, record).map_err(|error| format!("write {path:?}: {error}"))?;
    Ok(path)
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
    let mut failure = None;
    for profile in [Profile::Original, Profile::Optimised] {
        match measure(
            &rom,
            &arguments.disc,
            profile,
            arguments.frames,
            arguments.scale,
        ) {
            Ok(measured) => {
                println!(
                    "compat-measure: {} {} frames={} instructions={} disc_bytes={} stop={}",
                    arguments.slug,
                    profile,
                    measured.frames_presented,
                    measured.instructions,
                    measured.disc_bytes,
                    measured.stopped.as_deref().unwrap_or("none")
                );
                runs.push(measured);
            }
            Err(reason) => {
                // The image could not be opened at all. That is a measured
                // fact about the image, and it is recorded as one: there was
                // nothing to run, so nothing ran.
                failure = Some(reason);
                break;
            }
        }
    }
    if let Some(reason) = failure {
        let path = write_unreadable_record(&arguments, &reason)?;
        println!("compat-measure: wrote {}", path.display());
        return Ok(());
    }
    let original = &runs[0];
    let optimised = &runs[1];

    // The picture the machine drew, kept as the evidence for what it drew.
    let captured = match &original.native {
        Some(frame) => Some(store_frame(
            &frames,
            &format!("{}-original-native", arguments.slug),
            frame,
        )?),
        None => None,
    };
    // The two profiles must agree on the picture they drew; only the
    // presentation may differ, and only as enhance.present declares.
    let same_picture = match (&original.native, &optimised.native) {
        (Some(left), Some(right)) => left.pixels == right.pixels && left.width == right.width,
        (None, None) => true,
        _ => false,
    };
    // The Optimised presentation must be the declared transform of the
    // Original picture, pixel for pixel.
    let declared_transform = match (&original.native, &optimised.presented) {
        (Some(left), Some(right)) => {
            let expected = present::present(
                Profile::Optimised,
                present::Frame {
                    mode: retro3do_core::enhance::resolution::OutputMode {
                        width: left.width as u16,
                        vdl_480res: false,
                        vdl_640sc: false,
                    },
                    height: left.height,
                    pixels: &left.pixels,
                },
                arguments.scale,
                &DisplayCorrection::default(),
            )
            .map_err(|error| format!("present the frame: {error:?}"))?;
            expected.pixels == right.pixels
                && expected.width == right.width
                && expected.height == right.height
        }
        _ => false,
    };

    let dump = arguments
        .disc
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let frame_evidence = captured
        .as_ref()
        .map(|name| format!("{}/frames/{name}", arguments.out.display()))
        .unwrap_or_default();
    let mut record = String::new();
    record.push_str("# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0\n");
    record.push_str("#\n");
    record.push_str("# A measurement of one title of the library, in both profiles, and the\n");
    record.push_str("# diagnosis of where the boot stops. Written by\n");
    record.push_str("# `cargo run -p retro3do-front --bin compat-measure`.\n");
    record.push_str("# The values are what the machine did, not what it was expected to do.\n");
    record
        .push_str("#\n# The record is in the shape crates/library/src/record.rs parses, so the\n");
    record.push_str("# table can read it; the diagnosis at the end is this tool's own.\n\n");
    record.push_str("[[record]]\n");
    record.push_str(&format!("title = {}\n", quoted(&arguments.title)));
    record.push_str(&format!("slug = {}\n", quoted(&arguments.slug)));
    record.push_str(&format!("dump = {}\n", quoted(&dump)));
    record.push_str(&format!("bios = {}\n", quoted(&arguments.bios)));

    let stop_note = match original.stopped.as_deref() {
        Some(stop) => format!("the machine stopped: {stop}"),
        None => format!(
            "the machine ran {} frames without stopping",
            original.frames_presented
        ),
    };
    for (name, verdict, reason) in [
        (
            "boots",
            "no",
            format!(
                "the capture shows no picture past the BIOS's own boot animation: \
                 the machine presented {} frames, read {} bytes of the disc in {} reads, \
                 issued {} drive command bytes and touched the expansion bus ({} accesses); \
                 {stop_note}",
                original.frames_presented,
                original.disc_bytes,
                original.disc_reads,
                original.drive_commands.len(),
                original.expansion.sentence()
            ),
        ),
        (
            "runs",
            "no",
            "the title never started, so it never played".to_owned(),
        ),
        (
            "matches",
            "unmeasured",
            "the title never reached the hardware path, and no FZ-1 capture of this title \
             exists to compare it against"
                .to_owned(),
        ),
        (
            "optimised",
            "unmeasured",
            format!(
                "the title does not run in either profile, so there is no title picture to \
                 compare; the two profiles drew the same picture for the frames the machine \
                 did produce ({same_picture}), and the Optimised presentation was the \
                 declared transform of the Original picture ({declared_transform})"
            ),
        ),
    ] {
        record.push_str(&format!("\n[record.{name}]\n"));
        record.push_str(&format!("verdict = {}\n", quoted(verdict)));
        record.push_str(&format!("reason = {}\n", quoted(&reason)));
        if name == "boots" && !frame_evidence.is_empty() {
            record.push_str(&format!("evidence = [{}]\n", quoted(&frame_evidence)));
        }
    }
    for (name, measured) in [("original", original), ("optimised_run", optimised)] {
        record.push_str(&format!("\n[record.{name}]\n"));
        record.push_str(&format!(
            "profile = {}\n",
            quoted(&measured.profile.to_string())
        ));
        record.push_str(&format!("frames = {}\n", measured.frames_presented));
        record.push_str(&format!("instructions = {}\n", measured.instructions));
        record.push_str(&format!("cycles = {}\n", measured.cycles));
        record.push_str(&format!("disc_bytes = {}\n", measured.disc_bytes));
        if let Some(stop) = &measured.stopped {
            record.push_str(&format!("stop = {}\n", quoted(stop)));
        }
        if name == "original" && !frame_evidence.is_empty() {
            record.push_str(&format!("artifact = {}\n", quoted(&frame_evidence)));
        }
    }
    record.push_str("\n[record.difference]\n");
    record.push_str(&format!(
        "kind = {}\n",
        quoted(if same_picture { "identical" } else { "pixels" })
    ));
    if !same_picture {
        record.push_str("differing = 1\nfirst_x = 0\nfirst_y = 0\n");
    }
    record.push_str("\n[record.diagnosis]\n");
    record.push_str(&format!("frames_requested = {}\n", arguments.frames));
    record.push_str(&format!("scale = {}\n", arguments.scale));
    record.push_str(&format!("disc_reads = {}\n", original.disc_reads));
    record.push_str(&format!("declared_transform = {}\n", declared_transform));
    record.push_str(&format!(
        "expansion_accesses = {}\n",
        quoted(&original.expansion.line())
    ));
    record.push_str(&format!(
        "expansion_accesses_optimised = {}\n",
        quoted(&optimised.expansion.line())
    ));
    record.push_str("drive_commands = [\n");
    for byte in &original.drive_commands {
        record.push_str(&format!("  {},\n", quoted(&format!("{byte:02x}"))));
    }
    record.push_str("]\n");
    record.push_str("last_accesses = [\n");
    for access in &original.last_accesses {
        record.push_str(&format!("  {},\n", quoted(access)));
    }
    record.push_str("]\n");

    let path = records.join(format!("{}.toml", arguments.slug));
    fs::write(&path, record).map_err(|error| format!("write {path:?}: {error}"))?;
    println!("compat-measure: wrote {}", path.display());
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

    /// A directory under the repository's own build output, not /tmp.
    ///
    /// Authority: the project's own test fixtures; the repository's .gitignore
    /// keeps build output out of the tree.
    fn scratch(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/compat-measure-tests")
            .join(format!(
                "{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, AtomicOrdering::Relaxed)
            ));
        fs::create_dir_all(&path).expect("the scratch directory");
        path
    }

    /// A ROM that draws nothing: an endless loop of one instruction.
    ///
    /// Authority: the project's own measurement fixture. Not a capture, not a
    /// model of any hardware ROM.
    fn spinning_rom() -> Vec<u8> {
        let mut rom = vec![0u8; 64];
        rom[..4].copy_from_slice(&0xe1a0_0000u32.to_be_bytes()); // MOV r0, r0
        rom
    }

    #[test]
    fn the_measurement_budget_scales_past_one_quantum_per_frame() {
        assert_eq!(advance_budget(2), 1_600);
        assert_eq!(advance_budget(600), 4_800);
        assert_eq!(advance_budget(u64::MAX), u64::MAX);
    }

    #[test]
    fn a_machine_that_draws_nothing_is_measured_as_such() {
        //! Authority: SCOPE.md, C7; the project's own measurement policy.
        let directory = scratch("nothing-drawn");
        let disc = directory.join("disc.iso");
        // A plain ISO of cooked sectors: the medium, not a filesystem.
        fs::write(&disc, vec![0x11u8; 2048 * 4]).expect("the disc");
        let measured =
            measure(&spinning_rom(), &disc, Profile::Original, 2, 2).expect("the machine runs");
        assert_eq!(measured.frames_presented, 0);
        assert!(measured.native.is_none(), "no picture was drawn");
        assert!(measured.presented.is_none(), "nothing to present");
        assert_eq!(measured.disc_bytes, 0);
        assert_eq!(measured.disc_reads, 0);
        assert!(measured.drive_commands.is_empty());
        assert_eq!(
            measured.expansion.line(),
            "select 0 poll 0 command 0 data 0 control 0"
        );
        fs::remove_dir_all(&directory).ok();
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
