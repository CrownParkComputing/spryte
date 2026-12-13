// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 033, front.main, What it does / The two profiles, and the two speeds.
//! Host command-line policy is unspecified by the corpus; choices are recorded
//! in spec/ledger.toml, front.main. ROM and disc contents are never authority.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;
use std::process::ExitCode;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::battery;
use retro3do_front::shell::{self, Machine, Options, Runner, Speed};

const USAGE: &str = "Usage: retro3do-front --rom PATH --disc PATH [OPTIONS]

  --profile original|optimised  Machine/presentation profile (default: original)
  --speed regular|faster        Independent host pace (default: regular)
  --scale COUNT                 Presentation scale for the enhanced profile
                               (default: 2; positive)
  --nvram PATH                 Host file that stands in for the battery:
                               load it into the non-volatile store before the
                               first instruction, write it back when the run
                               ends. A missing file is a store never written.
  --headless DIRECTORY         No window; write frame-000001.ppm, etc.
  --frames COUNT               Stop after COUNT presented frames (positive)
                               Requires --headless; otherwise run until stop
  --help                       Show this help

ROM bytes remain opaque. Disc accepts the existing image/playlist formats.
Optimised reconstructs the picture at the chosen scale with the shell's
smooth (non-blocky) resampling and identity correction; Original presents
the native picture unchanged.
Video uses an approximate nominal NTSC clock; unsupported machine routines
stop execution and are reported without manufacturing a frame.
RETRO3DO_BUS_TRACE=PATH records CPU register accesses (including aborts)
to a new file, including cycle, completed frames, address, width and value.
The non-volatile store starts blank and nothing in a disc boot formats it;
the console's own startup software writes its filesystem when it runs with
an empty drawer, so --nvram is what carries that across runs.";

struct Arguments {
    rom: PathBuf,
    disc: PathBuf,
    nvram: Option<PathBuf>,
    profile: Profile,
    speed: Speed,
    scale: usize,
    headless: Option<PathBuf>,
    frames: Option<NonZeroU64>,
    presses: Vec<(u64, retro3do_core::pbus::Pad)>,
    hold: u64,
}

impl Arguments {
    fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Option<Self>, String> {
        //! Authority: Brief 033, front.main, What it does / The two profiles, and the two speeds.
        // Corpus supplies no CLI grammar/defaults. Require named media paths,
        // default independently to Original/Regular, reject ambiguous repeats.
        let mut arguments = arguments.into_iter();
        let (mut rom, mut disc, mut profile, mut speed, mut scale, mut headless, mut frames) =
            (None, None, None, None, None, None, None);
        let (mut presses, mut hold) = (None, None);
        let mut nvram = None;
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
                "--profile" => {
                    let selected = match value(&mut arguments, "--profile")?.to_str() {
                        Some("original") => Profile::Original,
                        Some("optimised") => Profile::Optimised,
                        _ => return Err("--profile must be original or optimised".into()),
                    };
                    set(&mut profile, selected, "--profile")?;
                }
                "--speed" => {
                    let selected = match value(&mut arguments, "--speed")?.to_str() {
                        Some("regular") => Speed::Regular,
                        Some("faster") => Speed::Faster,
                        _ => return Err("--speed must be regular or faster".into()),
                    };
                    set(&mut speed, selected, "--speed")?;
                }
                "--scale" => {
                    let selected = value(&mut arguments, "--scale")?
                        .to_str()
                        .ok_or("--scale must be a positive integer")?
                        .parse::<usize>()
                        .map_err(|_| "--scale must be a positive integer".to_string())?;
                    if selected == 0 {
                        return Err("--scale must be a positive integer".into());
                    }
                    set(&mut scale, selected, "--scale")?;
                }
                "--nvram" => set(
                    &mut nvram,
                    PathBuf::from(value(&mut arguments, "--nvram")?),
                    "--nvram",
                )?,
                "--headless" => set(
                    &mut headless,
                    PathBuf::from(value(&mut arguments, "--headless")?),
                    "--headless",
                )?,
                "--frames" => {
                    let selected = value(&mut arguments, "--frames")?
                        .to_str()
                        .and_then(|value| value.parse::<NonZeroU64>().ok())
                        .ok_or("--frames must be a positive 64-bit integer")?;
                    set(&mut frames, selected, "--frames")?;
                }
                "--press" => {
                    let text = value(&mut arguments, "--press")?;
                    let text = text.to_str().ok_or("--press must be UTF-8")?;
                    set(&mut presses, shell::parse_presses(text)?, "--press")?;
                }
                "--hold" => {
                    let selected = value(&mut arguments, "--hold")?
                        .to_str()
                        .and_then(|text| text.parse::<u64>().ok())
                        .filter(|held| *held > 0)
                        .ok_or("--hold must be a positive integer")?;
                    set(&mut hold, selected, "--hold")?;
                }
                unknown => return Err(format!("unknown option: {unknown}")),
            }
        }
        if frames.is_some() && headless.is_none() {
            return Err("--frames requires --headless DIRECTORY".into());
        }
        if (presses.is_some() || hold.is_some()) && headless.is_none() {
            return Err("--press and --hold require --headless DIRECTORY".into());
        }
        Ok(Some(Self {
            rom: rom.ok_or("--rom PATH is required")?,
            disc: disc.ok_or("--disc PATH is required")?,
            nvram,
            profile: profile.unwrap_or(Profile::Original),
            speed: speed.unwrap_or(Speed::Regular),
            scale: scale.unwrap_or(2),
            headless,
            frames,
            presses: presses.unwrap_or_default(),
            hold: hold.unwrap_or(6),
        }))
    }

    fn launch(&self, machine: &mut (impl Machine + Send)) -> Result<(), String> {
        //! Authority: Brief 033, front.main, What it does / What it must not do.
        let mut options = Options::new(self.profile);
        options.speed = self.speed;
        options.scale = self.scale;
        options.presses = self.presses.clone();
        options.hold = self.hold;
        match &self.headless {
            Some(output) => {
                shell::launch_headless(machine, &self.rom, &self.disc, options, output, self.frames)
            }
            None => shell::launch(machine, &self.rom, &self.disc, options),
        }
    }
}

fn value(arguments: &mut impl Iterator<Item = OsString>, option: &str) -> Result<OsString, String> {
    //! Authority: Brief 033, front.main, What it does (host CLI choice).
    arguments
        .next()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn set<T>(slot: &mut Option<T>, selected: T, option: &str) -> Result<(), String> {
    //! Authority: Brief 033, front.main, What it does (host CLI choice).
    if slot.is_some() {
        return Err(format!("{option} may only be supplied once"));
    }
    *slot = Some(selected);
    Ok(())
}

/// Host observer; the bus decoder supplies accesses without inspecting programs.
struct BusTrace<'a> {
    runner: &'a mut Runner,
    output: BufWriter<File>,
}

impl BusTrace<'_> {
    fn flush_accesses(&mut self, after_frame: u64) -> Result<(), String> {
        //! Authority: Brief 055, machine bus-decode observation; host file format.
        for access in self.runner.machine.drain_access_trace() {
            use retro3do_core::memory::Device;
            // Observe chip registers, including BLUE's alternate expansion
            // window. Exclude DSP program/data apertures and all input code.
            if !matches!(
                access.device,
                Device::Clio
                    | Device::SlowBus
                    | Device::Nvram
                    | Device::Other1
                    | Device::Other2
                    | Device::Uncle
            ) || (access.device == Device::Clio && access.offset >= 0x1800)
            {
                continue;
            }
            writeln!(
                self.output,
                "{} {} {} 0x{:08x} {:?} 0x{:08x} {:?} 0x{:04x} {:?}",
                access.cycle,
                after_frame,
                if access.write { "W" } else { "R" },
                access.address,
                access.width,
                access.value,
                access.device,
                access.offset,
                access.outcome,
            )
            .map_err(|error| format!("bus trace: {error}"))?;
        }
        self.output
            .flush()
            .map_err(|error| format!("bus trace: {error}"))
    }
}

impl Machine for BusTrace<'_> {
    fn boot(&mut self, rom: &[u8], disc: shell::Disc, profile: Profile) -> Result<(), String> {
        //! Authority: Brief 055, observe the unmodified machine; Brief 028.
        let result = self.runner.boot(rom, disc, profile);
        result.and(self.flush_accesses(0))
    }

    fn set_input(&mut self, input: shell::Input) -> Result<(), String> {
        //! Authority: Brief 055, observe the unmodified machine; Brief 016.
        self.runner.set_input(input)
    }

    fn advance(&mut self) -> Result<shell::Advance, String> {
        //! Authority: Brief 055, machine bus-decode observation; Brief 030.
        let after_frame = self.runner.frames;
        let result = self.runner.advance();
        self.flush_accesses(after_frame)?;
        result
    }

    fn frame(&self) -> Option<retro3do_core::enhance::present::Frame<'_>> {
        //! Authority: Brief 055, observe the unmodified machine; Brief 037.
        self.runner.frame()
    }

    fn console_snapshot(&self) -> retro3do_front::console::Snapshot {
        //! Authority: Brief 055, observe the unmodified machine; Brief 034.
        self.runner.console_snapshot()
    }
}

fn run() -> Result<(), String> {
    //! Authority: Brief 033, front.main, What it does / Constraints;
    //! Opera Hardware Addresses (1993-10-20), sections 2.1 and 2.4, pp.8,22.
    let Some(arguments) = Arguments::parse(std::env::args_os().skip(1))? else {
        println!("{USAGE}");
        return Ok(());
    };
    eprintln!("ROM: {}", arguments.rom.display());
    eprintln!("disc: {}", arguments.disc.display());
    eprintln!(
        "profile: {}; host speed: {:?}",
        arguments.profile, arguments.speed
    );
    if let Some(output) = &arguments.headless {
        eprintln!(
            "headless output: {}; frame limit: {:?}",
            output.display(),
            arguments.frames
        );
    } else {
        eprintln!("opening SDL3 window; F1/F2 profile, F3/F4 speed, O disc, close to quit");
    }
    // Corpus lists revisions/populations, but selects no launcher board.
    // Choose documented RED chips and MemoryMap's explicit 2 MiB/1 MiB default.
    // Budget 125000 cycles bounds host polling work; it is no video period.
    // XBUS capacity/chunk=1 is only an unwired notification endpoint, not a
    // drive-buffer claim. PBUS remains unwired.
    eprintln!(
        "board choice: RED CLIO/MADAM, 2 MiB DRAM, 1 MiB VRAM; nominal NTSC approximation; PBUS pending"
    );
    let mut runner = Runner {
        machine: CoreMachine::new(
            arguments.profile,
            Revision::Red,
            0x0102_0000,
            MemoryMap::default(),
        ),
        cycles_per_advance: NonZeroU64::new(125_000).unwrap(),
        pad: Pad::default(),
        media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
        disc: None,
        activity: retro3do_front::console::Activity::default(),
        instructions: 0,
        frames: 0,
        read_data_remaining: None,
    };
    // Authority: Opera Hardware Specification, sections 2.2, 2.5, 3.2.3–3.2.4.
    // Opt into machine-owned VDL/RGB delivery with its documented clock
    // approximation. Completion requires real fetched rows in both fields.
    // Authority: Opera Hardware Specification, section 2.3.0.0.
    // Opera straps ARM byte order big-endian; this is not inferred from ROM.
    runner.machine.cpu.configuration.big_endian = true;
    runner.machine.enable_picture();
    if let Some(path) = &arguments.nvram {
        match battery::restore(&mut runner.machine, path)? {
            0 => eprintln!(
                "NVRAM: {} is not there yet; the store starts blank and will be written back",
                path.display()
            ),
            bytes => eprintln!("NVRAM: restored {bytes} bytes from {}", path.display()),
        }
    }
    let result = if let Some(path) = std::env::var_os("RETRO3DO_BUS_TRACE") {
        let mut output =
            BufWriter::new(File::create_new(path).map_err(|error| format!("bus trace: {error}"))?);
        writeln!(output, "# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0\n# Emulated CPU bus traffic; not a hardware capture or register authority.\n# CLIO control/expansion, SlowBus/NVRAM, Other1/2 and UNCLE; no program memories.\n# cycle after_frame R/W address width value device offset outcome")
            .map_err(|error| format!("bus trace: {error}"))?;
        runner.machine.set_access_trace(true);
        arguments.launch(&mut BusTrace {
            runner: &mut runner,
            output,
        })
    } else {
        arguments.launch(&mut runner)
    };
    if let Some(path) = &arguments.nvram {
        // The battery does not care whether the run ended well.
        battery::persist(&runner.machine, path)?;
        eprintln!(
            "NVRAM: wrote {} bytes to {}",
            runner.machine.nvram().len(),
            path.display()
        );
    }
    let report = runner.title_boot_report();
    eprintln!(
        "title diagnostic: instructions {}; cycles {}; complete frames {}; drive medium reads: {} calls, {} bytes; mounted disc {:?}; stop {:?}",
        report.instructions,
        report.cycles,
        report.frames,
        report.medium_reads.calls,
        report.medium_reads.bytes,
        report.mounted_disc,
        report.stopped,
    );
    result
}

fn main() -> ExitCode {
    //! Authority: Brief 033, front.main, What it does (host error policy).
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("launcher: {error}\nUse --help for usage.");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retro3do_core::enhance::{present::Frame, resolution::OutputMode};
    use shell::{Advance, Disc, Input};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            //! Authority: Brief 033, front.main, Constraints (synthetic test data).
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "retro3do-launcher-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("rom"), [0xde, 0xad, 0xbe, 0xef]).unwrap();
            std::fs::write(path.join("disc.iso"), [0xa5; 2048]).unwrap();
            Self(path)
        }

        fn arguments(&self, extra: &[&str]) -> Arguments {
            //! Authority: Brief 033, front.main, What it does.
            let mut arguments = vec![
                "--rom".into(),
                self.0.join("rom").into_os_string(),
                "--disc".into(),
                self.0.join("disc.iso").into_os_string(),
            ];
            arguments.extend(extra.iter().map(OsString::from));
            Arguments::parse(arguments).unwrap().unwrap()
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            //! Authority: Brief 033, front.main, Constraints (test isolation).
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    const PIXELS: [[u8; 3]; 6] = [
        [1, 2, 3],
        [20, 30, 40],
        [50, 60, 70],
        [80, 90, 100],
        [110, 120, 130],
        [140, 150, 160],
    ];
    const SECOND_PIXELS: [[u8; 3]; 6] = [
        PIXELS[5], PIXELS[4], PIXELS[3], PIXELS[2], PIXELS[1], PIXELS[0],
    ];

    #[derive(Default)]
    struct RecordingMachine {
        booted: Option<(Vec<u8>, PathBuf, Profile)>,
        inputs: Vec<(Pad, Profile)>,
        advances: usize,
        missing_frame: bool,
    }

    impl Machine for RecordingMachine {
        fn boot(&mut self, rom: &[u8], disc: Disc, profile: Profile) -> Result<(), String> {
            //! Authority: Brief 033, front.main, What it does / What it must not do.
            assert_eq!(self.advances, 0);
            self.booted = Some((rom.to_vec(), disc.discs()[0].clone(), profile));
            Ok(())
        }

        fn set_input(&mut self, input: Input) -> Result<(), String> {
            //! Authority: Brief 033, front.main, What it must not do.
            assert!(input.disc.is_none());
            self.inputs.push((input.pad, input.profile));
            Ok(())
        }

        fn advance(&mut self) -> Result<Advance, String> {
            //! Authority: Brief 033, front.main, What it does.
            assert!(self.booted.is_some());
            self.advances += 1;
            if self.advances > 4 {
                return Err("synthetic program stopped".into());
            }
            Ok(Advance {
                cycles: 1,
                frame_complete: self.advances.is_multiple_of(2),
            })
        }

        fn frame(&self) -> Option<Frame<'_>> {
            //! Authority: Brief 033, front.main, What it does (scanout order).
            // Deliberately tiny synthetic scanout, not a hardware mode assertion.
            (!self.missing_frame).then_some(Frame {
                mode: OutputMode {
                    width: 3,
                    vdl_480res: false,
                    vdl_640sc: false,
                },
                height: 2,
                pixels: if self.advances < 4 {
                    &PIXELS
                } else {
                    &SECOND_PIXELS
                },
            })
        }
    }

    #[test]
    fn the_battery_file_is_named_once_and_is_otherwise_absent() {
        //! Authority: Panasonic FZ-1 Technical Guide (US), section 3-1-4
        //! (printed p.3-4): the SRAM is battery backed, so a run may be
        //! handed what the last one left. Naming it is optional, because a
        //! machine with no battery file is a store never written; naming it
        //! twice is the same ambiguity every other option refuses.
        let directory = Directory::new();
        let arguments = directory.arguments(&[]);
        assert!(
            arguments.nvram.is_none(),
            "no --nvram means no battery file"
        );

        let arguments = directory.arguments(&["--nvram", "/tmp/retro3do-nvram.bin"]);
        assert_eq!(
            arguments.nvram.as_deref(),
            Some(std::path::Path::new("/tmp/retro3do-nvram.bin"))
        );

        let mut repeated = vec![
            OsString::from("--rom"),
            directory.0.join("rom").into_os_string(),
            OsString::from("--disc"),
            directory.0.join("disc.iso").into_os_string(),
            OsString::from("--nvram"),
            OsString::from("a.bin"),
            OsString::from("--nvram"),
            OsString::from("b.bin"),
        ];
        let error = match Arguments::parse(repeated.drain(..)) {
            Err(error) => error,
            Ok(_) => panic!("a repeated --nvram is ambiguous and must be refused"),
        };
        assert!(
            error.contains("--nvram"),
            "the refusal names the option: {error}"
        );

        let missing = vec![
            OsString::from("--rom"),
            directory.0.join("rom").into_os_string(),
            OsString::from("--disc"),
            directory.0.join("disc.iso").into_os_string(),
            OsString::from("--nvram"),
        ];
        assert!(Arguments::parse(missing).is_err(), "--nvram needs its path");
    }

    #[test]
    fn headless_writes_presented_frames_with_independent_profile_and_speed() {
        //! Authority: Brief 033, front.main, What it does / The two profiles, and the two speeds.
        let directory = Directory::new();
        for (profile_name, profile) in [
            ("original", Profile::Original),
            ("optimised", Profile::Optimised),
        ] {
            let mut previous = None;
            for (speed_name, speed) in [("regular", Speed::Regular), ("faster", Speed::Faster)] {
                let mut arguments = directory.arguments(&[
                    "--headless",
                    "unused",
                    "--frames",
                    "2",
                    "--speed",
                    speed_name,
                    "--profile",
                    profile_name,
                ]);
                let output = directory.0.join(format!("{profile_name}-{speed_name}"));
                arguments.headless = Some(output.clone());
                assert_eq!((arguments.profile, arguments.speed), (profile, speed));
                let mut machine = RecordingMachine::default();
                arguments.launch(&mut machine).unwrap();
                assert_eq!(
                    machine.booted,
                    Some((
                        vec![0xde, 0xad, 0xbe, 0xef],
                        directory.0.join("disc.iso"),
                        profile
                    ))
                );
                assert_eq!(machine.advances, 4); // Incomplete quanta produce no file.
                assert_eq!(machine.inputs, vec![(Pad::default(), profile); 5]);
                assert_eq!(std::fs::read_dir(&output).unwrap().count(), 2);
                let picture = std::fs::read(output.join("frame-000001.ppm")).unwrap();
                let second = std::fs::read(output.join("frame-000002.ppm")).unwrap();
                assert_ne!(picture, second);
                let (header, width, height) = if profile == Profile::Original {
                    (b"P6\n3 2\n255\n".as_slice(), 3, 2)
                } else {
                    (b"P6\n6 4\n255\n".as_slice(), 6, 4)
                };
                for (capture, source, interpolated) in [
                    (&picture, PIXELS, [6, 9, 12]),
                    (&second, SECOND_PIXELS, [133, 143, 153]),
                ] {
                    assert!(capture.starts_with(header));
                    let pixels = &capture[header.len()..];
                    assert_eq!(pixels.len(), width * height * 3);
                    // Distinct horizontal/vertical corners catch swapped axes,
                    // storage-order dumps, mirroring and channel reordering.
                    for (index, expected) in [
                        (0, source[0]),
                        (width - 1, source[2]),
                        ((height - 1) * width, source[3]),
                        (width * height - 1, source[5]),
                    ] {
                        assert_eq!(&pixels[index * 3..index * 3 + 3], &expected);
                    }
                    if profile == Profile::Original {
                        assert_eq!(pixels, source.as_flattened());
                    } else {
                        assert_eq!(&pixels[3..6], &interpolated);
                    }
                }
                let pictures = (picture, second);
                if let Some(previous) = previous {
                    assert_eq!(pictures, previous);
                }
                previous = Some(pictures);
            }
        }
    }

    #[test]
    fn validates_cli_without_coupling_profile_and_speed() {
        //! Authority: Brief 033, front.main, The two profiles, and the two speeds.
        let directory = Directory::new();
        let defaults = directory.arguments(&[]);
        assert_eq!(
            (defaults.profile, defaults.speed),
            (Profile::Original, Speed::Regular)
        );
        assert_eq!(
            directory.arguments(&["--profile", "optimised"]).speed,
            Speed::Regular
        );
        assert_eq!(
            directory.arguments(&["--speed", "faster"]).profile,
            Profile::Original
        );
        assert_eq!(defaults.scale, 2);
        assert_eq!(directory.arguments(&["--scale", "3"]).scale, 3);
        for invalid in [
            vec![],
            vec!["--rom"],
            vec!["--disc"],
            vec!["--unknown"],
            vec!["--profile", "fast"],
            vec!["--speed", "optimised"],
            vec!["--scale", "0"],
            vec!["--scale", "-1"],
            vec!["--scale", "wide"],
            vec!["--frames", "0"],
            vec!["--frames", "-1"],
            vec!["--frames", "18446744073709551616"],
            vec!["--frames", "1"],
            vec!["--rom", "one", "--rom", "two"],
        ] {
            assert!(Arguments::parse(invalid.into_iter().map(OsString::from)).is_err());
        }
        assert!(Arguments::parse([OsString::from("--help")])
            .unwrap()
            .is_none());
    }

    #[test]
    fn capture_preserves_files_and_reports_stops_or_missing_scanout() {
        //! Authority: Brief 033, front.main, What it does / Constraints (host gap policy).
        let directory = Directory::new();
        let mut arguments = directory.arguments(&["--headless", "unused", "--speed", "faster"]);
        let output = directory.0.join("captures");
        arguments.headless = Some(output.clone());
        let mut machine = RecordingMachine::default();
        assert_eq!(
            arguments.launch(&mut machine).unwrap_err(),
            "synthetic program stopped"
        );
        assert_eq!(
            machine.inputs.last(),
            Some(&(Pad::default(), Profile::Original))
        );
        let first = output.join("frame-000001.ppm");
        std::fs::write(&first, b"keep existing capture").unwrap();
        let mut machine = RecordingMachine::default();
        assert!(arguments
            .launch(&mut machine)
            .unwrap_err()
            .contains("create frame"));
        assert_eq!(std::fs::read(first).unwrap(), b"keep existing capture");
        assert_eq!(machine.advances, 2);
        assert_eq!(machine.inputs.len(), 3); // Includes neutral cleanup after I/O error.
        arguments.headless = Some(directory.0.join("missing"));
        let mut machine = RecordingMachine {
            missing_frame: true,
            ..RecordingMachine::default()
        };
        assert!(arguments
            .launch(&mut machine)
            .unwrap_err()
            .contains("no resolved RGB8"));
        assert_eq!(
            std::fs::read_dir(arguments.headless.unwrap())
                .unwrap()
                .count(),
            0
        );
    }
}
