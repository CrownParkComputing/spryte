// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
//! Authority: Brief 030, front.speed, The two speeds / The two profiles;
//! Opera Hardware Specification (1993-08-18), sections 2.2 and 2.2.1.
//! Authority: Brief 028, front.launch; Brief 029, front.image / front.playlist;
//! Brief 031, front.shell, What you must write.
//! Authority: Brief 033, front.main, What it does (headless capture).
//! The corpus defines no host UI. Policies below are project choices.
//! Authority: Brief 034, What the launcher does with it / The renderer.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use retro3do_core::clio::Revision;
use retro3do_core::enhance::present::{self, DisplayCorrection, Frame, PresentedFrame};
use retro3do_core::machine::{Machine as CoreMachine, ResetClock, ResetPhase, Run, Stop};
use retro3do_core::memory::{MemoryMap, ROM_SIZE};
use retro3do_core::pbus::{Pad, Stick};
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;

use crate::console::{Activity, MediumReads, Snapshot};
use crate::host::{self, AudioReader, Boot, Clock, WallClock};
use crate::image::SECTOR_BYTES;
use retro3do_core::audio::mix::Stereo;

/// Ordered, decoded host media; shared contract with front.image/front.playlist.
pub use crate::playlist::Playlist as Disc;

/// One host snapshot. The caller performs PBUS sampling at machine-defined times.
pub struct Input {
    pub pad: Pad,
    pub profile: Profile,
    pub disc: Option<Disc>,
}

/// Adapter to machine execution/register writes.
pub trait Machine {
    /// Attach the chosen medium and ROM, reset, and start under the chosen profile.
    fn boot(&mut self, rom: &[u8], disc: Disc, profile: Profile) -> Result<(), String>;

    /// Apply host input without advancing machine time.
    fn set_input(&mut self, input: Input) -> Result<(), String>;

    /// Advance a bounded quantum, stopping at the next completed frame.
    /// Report every consumed CPU cycle, including any final whole-instruction
    /// overshoot. Work, accesses and cycle counts must be independent of speed.
    fn advance(&mut self) -> Result<Advance, String>;

    /// Resolved RGB8 scanout, after palettes, native interpolation/field assembly.
    /// MADAM's literal Picture alone is insufficient for this contract.
    fn frame(&self) -> Option<Frame<'_>>;

    fn drain_audio(&mut self, _samples: &mut Vec<Stereo>) {
        //! Authority: Brief 035, host.audio, operator clarification.
        // CoreMachine exposes no completed output sample queue. Adapters append
        // only actual samples; the default supplies none, never silence.
    }

    fn console_snapshot(&self) -> Snapshot {
        //! Authority: Brief 034, What the launcher does with it.
        // Existing adapters run when advance succeeds. Adapters with drive
        // observations override this; absence never invents CD activity.
        Snapshot {
            running: true,
            ..Snapshot::default()
        }
    }
}

/// Execution report from the adapter, not a host frame timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Advance {
    /// Elapsed CPU clocks at the documented 12.5 MHz, never host time.
    pub cycles: u64,
    pub frame_complete: bool,
}

/// Host pacing only; neither setting changes machine timing or the profile.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    #[default]
    Regular,
    Faster,
}

/// Core execution adapter. Caller supplies board population and work budget.
pub struct Runner {
    pub machine: CoreMachine,
    pub cycles_per_advance: NonZeroU64,
    /// Latest legacy host snapshot; explicit GUI reports are loaded separately.
    pub pad: Pad,
    /// Caller-configured drive endpoint for the existing XBUS media-change path.
    pub media: Device,
    /// Retained order/index; the decoded image is owned by machine.drive().
    pub disc: Option<Disc>,
    /// Host-medium reads only; never changes a drive command or its timing.
    pub activity: Activity,
    /// Executed by this host launch, including the first ROM instruction.
    pub instructions: u64,
    /// Complete machine RGB acquisitions observed by this host launch.
    pub frames: u64,
    /// Bytes still owed to the pending Read Data command while the host
    /// streams medium bytes through the drive's bounded buffer.
    pub read_data_remaining: Option<u64>,
}

/// Bounded host evidence for a BIOS/title attempt, never title recognition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleBootReport {
    pub instructions: u64,
    pub cycles: u64,
    pub frames: u64,
    pub medium_reads: MediumReads,
    pub mounted_disc: Option<usize>,
    pub stopped: Option<Stop>,
}

impl Runner {
    /// The one machine every front end runs.
    ///
    /// The CLI, the batch headless verifier and the GUI share this
    /// construction, so a headless frame or a disc boot is evidence about
    /// the windowed path too. Board choice, byte order, picture delivery
    /// and the host quantum are fixed here for that reason.
    pub fn new(profile: Profile) -> Self {
        //! Authority: Opera Hardware Addresses, sections 2.1, 2.2, 2.5.
        let mut machine =
            CoreMachine::new(profile, Revision::Red, 0x0102_0000, MemoryMap::default());
        // Opera straps ARM byte order big-endian; this is not inferred from ROM.
        machine.cpu.configuration.big_endian = true;
        machine.enable_picture();
        Self {
            machine,
            cycles_per_advance: NonZeroU64::new(125_000).unwrap(),
            pad: Pad::default(),
            media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
            disc: None,
            activity: Activity::default(),
            instructions: 0,
            frames: 0,
            read_data_remaining: None,
        }
    }

    pub fn title_boot_report(&self) -> TitleBootReport {
        //! Authority: Brief 044, machine.boot_title, Constraints and deliverables.
        // Report direct machine/medium observations; neither inspect ROM/disc
        // contents nor identify a BIOS/title entry point.
        TitleBootReport {
            instructions: self.instructions,
            cycles: self.machine.cycles(),
            frames: self.frames,
            medium_reads: self.activity.medium_reads(),
            mounted_disc: self.disc.as_ref().and_then(Disc::mounted),
            stopped: self.machine.stopped(),
        }
    }

    fn record(&mut self, run: &Run) {
        //! Authority: Brief 044, machine.boot_title, Constraints and deliverables.
        //! Brief 052, instruction count at the captured picture's last change.
        // Counters saturate only in host diagnostics; never feed machine state.
        self.instructions = self.instructions.saturating_add(run.instructions);
        self.frames = self.frames.saturating_add(run.frames);
        static TRACE_FRAMES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if run.frames != 0
            && *TRACE_FRAMES.get_or_init(|| std::env::var_os("RETRO3DO_TRACE_FRAMES").is_some())
        {
            eprintln!(
                "title frame: complete {}; instructions {}; cycles {}",
                self.frames,
                self.instructions,
                self.machine.cycles(),
            );
        }
    }

    /// Load the latest host pad snapshot onto the MADAM player-bus wire.
    /// Authority: WO 94/10636, Detailed Description, pp.17–18,22–23;
    /// Opera Hardware Specification, §3.19, and Hardware Addresses §2.1.
    // Pad::report owns the patent's wire encoding. Chain::load snapshots the
    // whole field, so one basic report always fits; no FZ-1 pad codec is
    // inferred. The guest can arm the control port at any later point.
    fn service_pad(&mut self) {
        self.machine
            .board
            .chips
            .madam
            .player_bus
            .load(&[self.pad.report()])
            .expect("one basic pad report fits the player-bus field");
    }

    /// Reply to the pending drive command, if any. The guide fixes only the
    /// status FIFO lengths (§4-3-3, p.4-8); the front is the drive-side
    /// agent that supplies reply bytes, so a pending command must not wait
    /// for a machine-side actor that does not exist. Call once per quantum.
    pub fn service_drive(&mut self) -> Result<(), String> {
        use retro3do_core::drive::Operation;
        let drive = self.machine.drive();
        if drive.pending_operation() != Some(Operation::ReadData) {
            self.read_data_remaining = None;
        }
        let Some(command) = drive.pending_command() else {
            return Ok(());
        };
        let operation = command.operation;
        let packet = command.bytes.to_vec();
        // An empty drawer is an ordinary state of the machine, not a host
        // failure. Commands that need a disc are answered with the failure
        // status so the BIOS can find out there is no disc and carry on;
        // failing the call instead stops the machine mid-boot and freezes
        // the picture on whatever it had drawn.
        //
        // The guide fixes the status FIFO lengths but not the Status Byte's
        // bits (§4-3-3, p.4-8: it "describes the success or failure of the
        // command"), so the failure value is a gap choice made the same way
        // the success value was: the success byte with the ERROR bit of the
        // expansion bus's own status byte set (WO 94/16382, II.E).
        const STATUS_OK: u8 = 0xe1;
        const STATUS_NO_DISC: u8 = STATUS_OK | (1 << 4);
        if drive.medium_len().is_err()
            && matches!(
                operation,
                Operation::ReadData
                    | Operation::ReadDiscInformation
                    | Operation::ReadCapacity
                    | Operation::ReadSessionInformation
                    | Operation::ReadToc
            )
        {
            let payload = operation.status_bytes() - usize::from(operation.has_tag()) - 1;
            self.read_data_remaining = None;
            return drive
                .complete(&vec![0; payload], Some(STATUS_NO_DISC))
                .map_err(|error| format!("no-disc reply: {error}"));
        }
        match operation {
            Operation::ReadIdentification => {
                // The internal MEI drive: MANU_MEI / MANU_MEI_CD (dipir.h),
                // no downloaded driver and no ROM tag table.
                drive.complete(&[0, 0x10, 0, 1, 0, 0, 0, 0, 0, 0], Some(0xe1))
            }
            Operation::ReadData => {
                // Bytes 1..=3 carry the MSF block address and 4..=6 the
                // block count, matching the OS driver's conversions
                // (OffsetToMSF/MSFToOffset in the Portfolio sources).
                // Addresses are absolute disc positions: the medium's user
                // block 0 sits behind the two-second lead-in, MSF 00:02:00.
                let lba = ((u64::from(packet[1]) * 60 + u64::from(packet[2])) * 75
                    + u64::from(packet[3]))
                .saturating_sub(150);
                let count =
                    u64::from(packet[4]) << 16 | u64::from(packet[5]) << 8 | u64::from(packet[6]);
                let expected = count * SECTOR_BYTES as u64;
                let remaining = self.read_data_remaining.get_or_insert(expected);
                let grant = (*remaining).min(drive.free_buffer_bytes() as u64)
                    / SECTOR_BYTES as u64
                    * SECTOR_BYTES as u64;
                if grant != 0 {
                    drive
                        .refill_from_medium(
                            lba * SECTOR_BYTES as u64 + (expected - *remaining),
                            grant as usize,
                        )
                        .map_err(|error| format!("medium read: {error}"))?;
                    *remaining -= grant;
                }
                if *remaining != 0 {
                    return Ok(());
                }
                self.read_data_remaining = None;
                drive.complete(&[], Some(0xe1))
            }
            Operation::ReadDiscInformation => {
                // DiscInfo (dipir.h): DiscId 0, one data track, lead-out at
                // the medium's end plus the two-second lead-in, in absolute
                // disc positions.
                let end = drive.medium_len().unwrap_or(0) / SECTOR_BYTES as u64 + 150;
                let m = (end / (75 * 60)).min(0xff) as u8;
                let s = (end / 75 % 60) as u8;
                let f = (end % 75) as u8;
                drive.complete(&[0, 1, 1, m, s, f], Some(0xe1))
            }
            Operation::ReadCapacity => {
                // CDROMDriver reads the end MSF out of reply bytes
                // actual-6..actual-4; absolute positions include the
                // two-second lead-in.
                let end = drive.medium_len().unwrap_or(0) / SECTOR_BYTES as u64 + 150;
                let m = (end / (75 * 60)).min(0xff) as u8;
                let s = (end / 75 % 60) as u8;
                let f = (end % 75) as u8;
                drive.complete(&[m, s, f, 0, 0], Some(0xe1))
            }
            Operation::ReadSessionInformation => {
                // One session starting at absolute position 0:02:00.
                drive.complete(&[1, 0, 2, 0, 0, 0], Some(0xe1))
            }
            Operation::ReadToc => {
                // Track 1 as digital data (ACB_DIGITAL_TRACK) starting at
                // absolute position 00:02:00, the medium's user block 0.
                drive.complete(&[0, 4, packet[1].max(1), 0, 0, 2, 0, 0], Some(0xe1))
            }
            Operation::Reset => drive.complete(&[], None),
            Operation::DrawerOpen => {
                drive.set_tray_open(true);
                drive.complete(&[], Some(0xe1))
            }
            Operation::DrawerClose => {
                let was_open = drive.tray_open();
                let has_medium = drive.medium_len().is_ok();
                drive.set_tray_open(false);
                let result = drive.complete(&[], Some(0xe1));
                if result.is_ok() && was_open && has_medium {
                    // Opera §§3.22.1–3.22.2: closing the tray with a disc
                    // loaded asserts the device's media-change latch.
                    self.machine
                        .board
                        .chips
                        .clio
                        .xbus_mut()
                        .device0_mut()
                        .media_available();
                }
                result
            }
            Operation::DataPathCheck => {
                // CDROMDriverLevel2EndAction requires the 0xAA/0x55 pattern
                // (Portfolio CDROMDriver.c).
                drive.complete(&[0xaa, 0x55], Some(0xe1))
            }
            operation => {
                let payload = operation.status_bytes() - usize::from(operation.has_tag()) - 1;
                drive.complete(&vec![0; payload], Some(0xe1))
            }
        }
        .map_err(|reason| format!("drive reply: {reason}"))
    }

    fn notify_media_inserted(&mut self) {
        self.machine.drive().set_tray_open(false);
        self.machine
            .board
            .chips
            .clio
            .xbus_mut()
            .device0_mut()
            .media_available();
    }

    pub fn mount_next(&mut self) -> Result<bool, String> {
        //! Authority: Brief 029, front.playlist, The playlist; Brief 031, What you must write.
        // No documented game request encoding: caller invokes this on a known
        // request. Never infer a request by inspecting a BIOS or title image.
        let mounted = self.disc.as_mut().map_or(Ok(false), |disc| {
            disc.mount_next_observed(self.machine.drive(), &mut self.media, Some(&self.activity))
                .map_err(|error| format!("mount next disc: {error}"))
        })?;
        if mounted {
            self.notify_media_inserted();
        }
        Ok(mounted)
    }

    /// Mount a specific zero-based entry from the active playlist onto the
    /// drive, closing the tray and signalling XBUS media-available to the core.
    pub fn mount_disc(&mut self, index: usize) -> Result<bool, String> {
        let mounted = self.disc.as_mut().map_or(Ok(false), |disc| {
            disc.mount_at_observed(
                index,
                self.machine.drive(),
                &mut self.media,
                Some(&self.activity),
            )
            .map_err(|error| format!("mount disc {index}: {error}"))
        })?;
        if mounted {
            self.notify_media_inserted();
        }
        Ok(mounted)
    }
}

impl Machine for Runner {
    fn boot(&mut self, rom: &[u8], mut disc: Disc, profile: Profile) -> Result<(), String> {
        //! Authority: Brief 028, front.launch; Opera Hardware Specification, section 6.1.2;
        //! Panasonic FZ-1 Technical Guide (US), sections 4-2, 4-3.
        // Validate before replacing either medium. Host errors are not drive
        // status bytes. Once execution starts, retain effects on any CPU stop.
        if !(4..=ROM_SIZE as usize).contains(&rom.len()) {
            return Err("ROM image must contain at least four bytes and fit its aperture".into());
        }
        if self
            .machine
            .reset_phase()
            .is_some_and(|phase| phase != ResetPhase::Released)
        {
            return Err("reset already pending or held".into());
        }
        // Brief 031 resolves the file/playlist conflict in favour of Playlist:
        // mount cooked, memory-cached sectors before the first ROM instruction.
        if !disc
            .mount_next_observed(self.machine.drive(), &mut self.media, Some(&self.activity))
            .map_err(|error| format!("mount disc: {error}"))?
        {
            return Err("disc has no next image to mount".into());
        }
        self.instructions = 0;
        self.frames = 0;
        self.disc = Some(disc);
        self.machine.set_profile(profile);
        self.pad = Pad::default();
        let result = self.machine.boot(rom)?;
        self.service_pad();
        self.record(&result);
        running(&result)
    }

    fn set_input(&mut self, input: Input) -> Result<(), String> {
        //! Authority: Brief 028, front.launch; Brief 016, front.shell.
        if let Some(mut disc) = input.disc {
            if !disc
                .mount_next_observed(self.machine.drive(), &mut self.media, Some(&self.activity))
                .map_err(|error| format!("mount disc: {error}"))?
            {
                return Err("disc has no next image to mount".into());
            }
            self.disc = Some(disc);
            self.notify_media_inserted();
        }
        self.machine.set_profile(input.profile);
        self.pad = input.pad;
        self.service_pad();
        Ok(())
    }

    fn advance(&mut self) -> Result<Advance, String> {
        //! Authority: Brief 030, front.speed, The two speeds; Brief 028, front.launch;
        //! Brief 015, machine.run.
        // Service the drive at instruction boundaries. A partially served
        // read needs another whole sector of room before it can do work.
        let presentations = self.machine.presentation_frames();
        self.activity.begin_quantum();
        let mut advanced = Advance {
            cycles: 0,
            frame_complete: false,
        };
        loop {
            let waiting_for_space = self.read_data_remaining.is_some();
            let remaining = self.cycles_per_advance.get() - advanced.cycles;
            let result = self.machine.run_until_block(remaining, |machine| {
                if machine.presentation_frames() != presentations {
                    return true;
                }
                let drive = machine.drive();
                match drive.pending_operation() {
                    Some(retro3do_core::drive::Operation::ReadData) if waiting_for_space => {
                        drive.free_buffer_bytes() >= SECTOR_BYTES
                    }
                    None => waiting_for_space,
                    Some(_) => true,
                }
            });
            if result.stopped == Some(Stop::ResetHeld) {
                // Guest DR/SR/DIP reset holds for a four-pulse qualified
                // clock (§6.1); the host supplies the edges and the release.
                self.record(&result);
                advanced.cycles += result.cycles;
                self.machine.advance_reset(ResetClock::Mclk, 4);
                self.machine.advance_reset(ResetClock::Tick, 4);
                self.machine.release_reset();
                if self.machine.stopped() == Some(Stop::ResetHeld) {
                    return Err("machine stopped: ResetHeld".into());
                }
                continue;
            }
            self.service_drive()?;
            self.record(&result);
            running(&result)?;
            advanced.cycles += result.cycles;
            advanced.frame_complete = self.machine.presentation_frames() != presentations;
            if advanced.frame_complete || advanced.cycles >= self.cycles_per_advance.get() {
                return Ok(advanced);
            }
        }
    }

    fn frame(&self) -> Option<Frame<'_>> {
        //! Authority: Opera Hardware Specification, sections 3.2.4, 3.15.1–3.15.6; Brief 037.
        //! Authority: Brief 051; CLEAN-ROOM.md §6 (host surface selection).
        // machine.picture owns VDL addresses, CLUTs, fetch order and completion.
        self.machine.presentation_picture()
    }

    fn drain_audio(&mut self, samples: &mut Vec<Stereo>) {
        //! Authority: WO 94/16383, p.17 (3FEh-3FFh); Opera Hardware Addresses, p.22 (AUDOUT);
        //! Brief 035, host.audio.
        self.machine.drain_audio(samples);
    }

    fn console_snapshot(&self) -> Snapshot {
        //! Authority: Brief 034, What the launcher does with it.
        self.activity
            .snapshot(self.disc.is_some() && self.machine.stopped().is_none())
    }
}

fn running(result: &Run) -> Result<(), String> {
    //! Authority: Brief 028, front.launch; Brief 015, machine.run.
    // Takes the run by reference: `Run` carries an `Option<Stop>` with a
    // payload, so it is 56 bytes, and this is on the path that runs once per
    // emulated CPU instruction. Moving it through here and through `record`
    // was copying those bytes three times per instruction.
    match &result.stopped {
        Some(reason) => Err(format!("machine stopped: {reason:?}")),
        None => Ok(()),
    }
}

pub struct Options {
    pub profile: Profile,
    pub speed: Speed,
    pub scale: usize,
    pub display: DisplayCorrection,
    /// Timed pad entries for a headless capture, and how many presented
    /// frames each one is held for. The windowed path takes its input from
    /// the host instead and leaves these empty.
    pub presses: Vec<(u64, Pad)>,
    pub hold: u64,
}

impl Options {
    pub fn new(profile: Profile) -> Self {
        //! Authority: Brief 016, front.shell; Brief 030, front.speed, The two speeds.
        // No corpus UI defaults: choose 2x enhanced output and identity display
        // response, and regular speed. Original ignores presentation options
        // through enhance::present. Speed applies independently to both profiles.
        Self {
            profile,
            speed: Speed::Regular,
            scale: 2,
            display: DisplayCorrection::default(),
            presses: Vec::new(),
            hold: 6,
        }
    }
}

pub fn run(machine: &mut (impl Machine + Send), options: Options) -> Result<(), String> {
    //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
    //! Authority: Brief 030, front.speed, The two speeds / What you must write.
    //! Run on SDL's main thread. O opens a disc; F1/F2 select Original/Optimised.
    //! F3/F4 select Regular/Faster independently of the profile.
    //! Arrows and Z/X/A/S map to stick and fire-1/fire-2/switch-1/switch-2.
    if options.scale == 0 {
        return Err("presentation scale must be positive".into());
    }
    pump(machine, &mut crate::sdl::SdlHost::new()?, options)
}

pub fn launch(
    machine: &mut (impl Machine + Send),
    rom: &Path,
    disc: &Path,
    options: Options,
) -> Result<(), String> {
    //! Authority: Brief 028, front.launch; Opera Hardware Addresses, section 2.0;
    //! Opera Hardware Specification, section 6.1.2; Panasonic FZ-1 Technical Guide, sections 4-2, 4-3.
    //! Start caller-selected files on SDL's main thread. ROM bytes remain opaque.
    let image = read_rom(rom)?;
    let disc =
        Disc::open(disc).map_err(|error| format!("open disc {}: {error}", disc.display()))?;
    launch_with_host(
        machine,
        &image,
        disc,
        &mut crate::sdl::SdlHost::new()?,
        options,
    )
}

/// A timed headless pad script: `frame:button[+button...][;frame:...]`.
/// Buttons are `A`, `B`, `C`, `P`/`Play`, `X`/`Stop` and the four
/// directions. Each entry is held for `hold` presented frames, because a
/// title samples the pad on its own schedule and an instantaneous press can
/// fall between two samples. Unparseable entries are rejected rather than
/// silently ignored: a capture that proves a boot must not depend on a
/// typo being tolerated.
pub fn parse_presses(text: &str) -> Result<Vec<(u64, Pad)>, String> {
    let mut out = Vec::new();
    for entry in text.split(';').map(str::trim).filter(|e| !e.is_empty()) {
        let (at, buttons) = entry
            .split_once(':')
            .ok_or_else(|| format!("press entry {entry:?} is not FRAME:BUTTON"))?;
        let at: u64 = at
            .trim()
            .parse()
            .map_err(|_| format!("press entry {entry:?} has no frame number"))?;
        let mut pad = Pad::default();
        for name in buttons.split('+').map(str::trim).filter(|n| !n.is_empty()) {
            match name.to_ascii_lowercase().as_str() {
                "a" => pad.fire_1 = true,
                "b" => pad.fire_2 = true,
                "c" | "p" | "play" | "start" => pad.switch_1 = true,
                "x" | "stop" | "select" => pad.switch_2 = true,
                "up" => pad.stick = Stick::Up,
                "down" => pad.stick = Stick::Down,
                "left" => pad.stick = Stick::Left,
                "right" => pad.stick = Stick::Right,
                other => {
                    return Err(format!(
                        "press entry {entry:?} has unknown button {other:?}"
                    ))
                }
            }
        }
        out.push((at, pad));
    }
    out.sort_by_key(|(at, _)| *at);
    Ok(out)
}

pub fn launch_headless(
    machine: &mut (impl Machine + Send),
    rom: &Path,
    disc: &Path,
    options: Options,
    output: &Path,
    frames: Option<NonZeroU64>,
) -> Result<(), String> {
    //! Authority: Brief 033, front.main, What it does / Constraints.
    // Corpus specifies no capture container, naming or overwrite policy.
    // Choose P6 RGB8, one numbered file per presented frame, never overwrite.
    let image = read_rom(rom)?;
    let disc =
        Disc::open(disc).map_err(|error| format!("open disc {}: {error}", disc.display()))?;
    std::fs::create_dir_all(output)
        .map_err(|error| format!("create output directory {}: {error}", output.display()))?;
    let mut host = HeadlessHost {
        output,
        frames,
        written: 0,
        presses: options.presses.clone(),
        hold: options.hold.max(1),
    };
    launch_with_host(machine, &image, disc, &mut host, options)
}

fn read_rom(rom: &Path) -> Result<Vec<u8>, String> {
    //! Authority: Brief 033, front.main, What it must not do; Brief 028, front.launch.
    // No image discovery, content sniffing or demo/BIOS fallback. Bound host
    // allocation even for a huge file; the extra byte detects oversize images.
    let mut image = Vec::new();
    File::open(rom)
        .and_then(|file| file.take(u64::from(ROM_SIZE) + 1).read_to_end(&mut image))
        .map_err(|error| format!("read ROM {}: {error}", rom.display()))?;
    Ok(image)
}

struct HeadlessHost<'a> {
    output: &'a Path,
    frames: Option<NonZeroU64>,
    written: u64,
    presses: Vec<(u64, Pad)>,
    hold: u64,
}

impl Host for HeadlessHost<'_> {
    fn poll(&mut self) -> Result<Events, String> {
        //! Authority: Brief 033, front.main, What it does.
        // No headless input source is specified: supply the scripted pad, or
        // a neutral one when no entry covers this frame.
        let frame = self.written;
        let pad = self
            .presses
            .iter()
            .rev()
            .find(|(at, _)| frame >= *at && frame < at.saturating_add(self.hold))
            .map(|(_, pad)| *pad)
            .unwrap_or_default();
        Ok(Events {
            pad,
            quit: self.frames.is_some_and(|limit| self.written >= limit.get()),
            ..Events::default()
        })
    }

    fn present(&mut self, frame: &PresentedFrame) -> Result<(), String> {
        //! Authority: Brief 033, front.main, What it does (scanout order).
        let number = self.written.checked_add(1).ok_or("frame number overflow")?;
        let path = self.output.join(format!("frame-{number:06}.ppm"));
        let file = File::create_new(&path)
            .map_err(|error| format!("create frame {}: {error}", path.display()))?;
        let result = (|| -> std::io::Result<()> {
            let mut writer = BufWriter::new(file);
            write!(writer, "P6\n{} {}\n255\n", frame.width, frame.height)?;
            // PresentedFrame already contains resolved pixels in scanout order.
            // Never visit machine RAM, literal words or VRAM storage layout.
            for pixel in &frame.pixels {
                writer.write_all(pixel)?;
            }
            writer.flush()
        })();
        if let Err(error) = result {
            // Do not leave a partial capture looking like a completed frame.
            let _ = std::fs::remove_file(&path);
            return Err(format!("write frame {}: {error}", path.display()));
        }
        self.written = number;
        eprintln!(
            "wrote {} ({}x{})",
            path.display(),
            frame.width,
            frame.height
        );
        Ok(())
    }

    fn missing_frame(&mut self) -> Result<(), String> {
        //! Authority: Brief 033, front.main, What it does (picture required).
        Err("completed frame has no resolved RGB8 scanout; no PPM was fabricated".into())
    }

    fn audio(&mut self, samples: &mut AudioReader) -> Result<(), String> {
        //! A headless capture has no audio device. Drain the worker's samples so
        //! the ring cannot fill and abort the run; capturing frames must not fail
        //! merely because the core produced sound.
        while samples.pop().is_some() {}
        Ok(())
    }

    fn wait(&mut self, duration: Duration) {
        //! Authority: Brief 030, front.speed, The two speeds.
        std::thread::sleep(duration);
    }
}

fn launch_with_host(
    machine: &mut (impl Machine + Send),
    rom: &[u8],
    disc: Disc,
    host: &mut impl Host,
    options: Options,
) -> Result<(), String> {
    //! Authority: Brief 028, front.launch; Brief 016, front.shell.
    if options.scale == 0 {
        return Err("presentation scale must be positive".into());
    }
    if !(4..=ROM_SIZE as usize).contains(&rom.len()) {
        return Err("ROM image must contain at least four bytes and fit its aperture".into());
    }
    pump_start(machine, host, options, Some((rom, disc)))
}

#[derive(Default)]
pub(crate) struct Events {
    pub pad: Pad,
    pub profile: Option<Profile>,
    pub speed: Option<Speed>,
    pub disc: Option<PathBuf>,
    pub quit: bool,
    pub power_toggle: bool,
}

pub(crate) trait Host {
    fn poll(&mut self) -> Result<Events, String>;
    fn present(&mut self, frame: &PresentedFrame) -> Result<(), String>;
    fn missing_frame(&mut self) -> Result<(), String> {
        //! Authority: Brief 016, front.shell; Brief 033, front.main.
        // Window keeps its previous image; capture requires a real picture.
        Ok(())
    }
    fn console(&mut self, _snapshot: Snapshot) -> Result<(), String> {
        //! Authority: Brief 034, The renderer.
        Ok(())
    }
    fn clock(&self) -> Box<dyn Clock> {
        //! Authority: Brief 035, host.thread, The pacing policy.
        Box::<WallClock>::default()
    }
    fn audio(&mut self, samples: &mut AudioReader) -> Result<(), String> {
        //! Authority: Brief 035, host.audio, operator clarification.
        // Corpus/brief specify no host device format/backend. Refuse real audio
        // when no sink is installed, rather than discarding or inventing samples.
        if samples.pop().is_some() {
            return Err("host audio output unavailable: an audio sink is required".into());
        }
        Ok(())
    }
    fn wait(&mut self, duration: Duration);
}

fn pump(
    machine: &mut (impl Machine + Send),
    host: &mut impl Host,
    options: Options,
) -> Result<(), String> {
    //! Authority: Brief 035, host.thread / host.frame, operator clarification.
    pump_start(machine, host, options, None)
}

fn pump_start(
    machine: &mut (impl Machine + Send),
    host: &mut impl Host,
    options: Options,
    boot: Option<(&[u8], Disc)>,
) -> Result<(), String> {
    //! Authority: Brief 035, host.thread / host.frame / host.audio, operator clarification;
    //! Brief 034, What the launcher does with it; Brief 033, What it does.
    let boot: Option<Boot<'_>> = boot.map(|(rom, disc)| (rom, disc, options.profile));
    let clock = host.clock();
    let (result, snapshot) = host::with_worker(
        machine,
        boot,
        options.profile,
        options.speed,
        clock,
        |worker| {
            let mut profile = options.profile;
            let mut speed = options.speed;
            let mut powered = true;
            // Retain the displayed slot until its successor arrives. The worker can
            // write another slot while the frontend still holds the previous frame.
            let mut displayed = None;
            loop {
                let events = host.poll()?;
                if events.quit {
                    return Ok(());
                }
                if events.power_toggle {
                    powered = !powered;
                }
                profile = events.profile.unwrap_or(profile);
                worker.profile = profile;
                speed = events.speed.unwrap_or(speed);
                let disc = events
                    .disc
                    .map(|path| {
                        Disc::open(&path)
                            .map_err(|error| format!("open disc {}: {error}", path.display()))
                    })
                    .transpose()?;
                let update = worker.tick(
                    Input {
                        pad: events.pad,
                        profile,
                        disc,
                    },
                    speed,
                    powered,
                )?;
                if let Some(error) = &update.error {
                    return Err(error.clone());
                }
                let completed = update.report.is_some_and(|report| report.frame_complete);
                if completed {
                    if let Some(frame) = update.frame() {
                        let presented =
                            present::present(profile, frame, options.scale, &options.display)
                                .map_err(|error| format!("present frame: {error:?}"))?;
                        host.present(&presented)?;
                    } else {
                        host.missing_frame()?;
                    }
                }
                host.console(update.snapshot)?;
                host.audio(&mut worker.audio)?;
                if update.rejected_audio != 0 {
                    return Err(format!(
                        "host audio ring overflow: rejected {} newest samples",
                        update.rejected_audio
                    ));
                }
                if completed {
                    drop(displayed.replace(update));
                }
                worker.presented()?;
                if !powered {
                    host.wait(Duration::from_millis(8));
                }
            }
        },
    );
    let display = host.console(snapshot);
    result.and(display)
}

pub(crate) fn pad(directions: [bool; 4], buttons: [bool; 4]) -> Pad {
    //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
    //! Opposing host directions cancel; never synthesize PBUS's escape code.
    // Keyboard/gamepad mappings and opposing-direction cancellation are host
    // choices. Pad::report remains the sole owner of PBUS wire encoding.
    let [up, down, left, right] = directions;
    let stick = match (
        i8::from(right) - i8::from(left),
        i8::from(down) - i8::from(up),
    ) {
        (0, -1) => Stick::Up,
        (0, 1) => Stick::Down,
        (-1, 0) => Stick::Left,
        (1, 0) => Stick::Right,
        (-1, -1) => Stick::UpLeft,
        (1, -1) => Stick::UpRight,
        (-1, 1) => Stick::DownLeft,
        (1, 1) => Stick::DownRight,
        _ => Stick::Centre,
    };
    let [fire_1, fire_2, switch_1, switch_2] = buttons;
    Pad {
        stick,
        fire_1,
        fire_2,
        switch_1,
        switch_2,
    }
}

#[cfg(test)]
mod tests {

    //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
    //! Named unit tests use recording endpoints and synthetic data. Separate
    //! composition regressions exercise the existing core with an original ROM.

    use super::*;

    #[test]
    fn an_empty_drawer_is_answered_rather_than_failing_the_host() {
        //! Shutting the drawer on nothing used to stop the machine dead: the
        //! BIOS asked the drive to read, the host had no medium, and the read
        //! failed the call, freezing the picture mid-boot. A drive with no
        //! disc answers instead, so the BIOS can find out and carry on.
        use retro3do_core::drive::Operation;
        let mut runner = Runner {
            machine: CoreMachine::new(
                Profile::Original,
                Revision::Red,
                0x0102_0000,
                MemoryMap::default(),
            ),
            cycles_per_advance: NonZeroU64::new(1).unwrap(),
            pad: Pad::default(),
            media: Device::new(
                std::num::NonZeroUsize::new(8).unwrap(),
                std::num::NonZeroUsize::new(1).unwrap(),
            ),
            disc: None,
            activity: Activity::default(),
            instructions: 0,
            frames: 0,
            read_data_remaining: None,
        };
        assert!(
            runner.machine.drive().medium_len().is_err(),
            "the drawer is empty"
        );

        for operation in [
            Operation::ReadData,
            Operation::ReadDiscInformation,
            Operation::ReadCapacity,
            Operation::ReadSessionInformation,
            Operation::ReadToc,
        ] {
            let drive = runner.machine.drive();
            drive
                .submit(&[operation as u8, 0, 0, 0, 0, 0, 1])
                .unwrap_or_else(|error| panic!("submit {operation:?}: {error}"));

            runner
                .service_drive()
                .unwrap_or_else(|error| panic!("{operation:?} must not fail the host: {error}"));

            let drive = runner.machine.drive();
            assert_eq!(
                drive.pending_operation(),
                None,
                "{operation:?} was answered, not left hanging"
            );
            // The whole documented status FIFO comes back, ending in a status
            // byte that is not the success value.
            let mut reply = Vec::new();
            while let Some(byte) = drive.read_status() {
                reply.push(byte);
            }
            assert_eq!(
                reply.len(),
                operation.status_bytes(),
                "{operation:?} returns its documented status FIFO length"
            );
            let status = *reply.last().expect("a status byte");
            assert_ne!(status, 0xe1, "{operation:?} did not report success");
            assert_eq!(status & (1 << 4), 1 << 4, "{operation:?} set the error bit");
            assert_eq!(drive.data_pending(), 0, "and delivered no disc data");
        }
    }

    #[test]
    fn press_script_parses_sorts_and_maps_every_button() {
        let parsed = super::parse_presses("300:C;100:A+Up;200:x").expect("valid script");
        let frames: Vec<u64> = parsed.iter().map(|(at, _)| *at).collect();
        assert_eq!(frames, vec![100, 200, 300], "entries run in frame order");
        assert!(parsed[0].1.fire_1, "A is fire 1");
        assert_eq!(parsed[0].1.stick, super::Stick::Up, "direction rides along");
        assert!(parsed[1].1.switch_2, "X is switch 2");
        assert!(parsed[2].1.switch_1, "C is switch 1");
    }

    #[test]
    fn press_script_rejects_what_it_cannot_honour() {
        // A capture that claims to prove a boot must not quietly drop a press.
        for bad in ["100", "frame:A", "100:Triangle"] {
            assert!(
                super::parse_presses(bad).is_err(),
                "{bad:?} must be rejected, not ignored"
            );
        }
        assert_eq!(super::parse_presses("").expect("empty is valid"), vec![]);
    }

    #[test]
    fn headless_holds_each_press_then_returns_to_a_neutral_pad() {
        use super::{HeadlessHost, Host};
        let mut host = HeadlessHost {
            output: std::path::Path::new("unused"),
            frames: None,
            written: 0,
            presses: super::parse_presses("2:A").unwrap(),
            hold: 3,
        };
        let pressed_at = |host: &mut HeadlessHost, frame: u64| {
            host.written = frame;
            host.poll().expect("poll").pad.fire_1
        };
        assert!(
            !pressed_at(&mut host, 1),
            "before the entry the pad is idle"
        );
        assert!(pressed_at(&mut host, 2), "the entry starts on its frame");
        assert!(pressed_at(&mut host, 4), "and is held for hold frames");
        assert!(!pressed_at(&mut host, 5), "then releases");
    }
    use crate::image::{tests::Directory, Storage, SECTOR_BYTES};
    use crate::playlist::MediaChange;
    use retro3do_core::enhance::resolution::OutputMode;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Default, Clone)]
    struct TestTime(Arc<Mutex<Duration>>);
    impl TestTime {
        fn get(&self) -> Duration {
            //! Authority: Brief 035, host.thread, deterministic host clock.
            *self.0.lock().unwrap()
        }
        fn set(&self, value: Duration) {
            //! Authority: Brief 035, host.thread, deterministic host clock.
            *self.0.lock().unwrap() = value;
        }
    }

    struct TestClock {
        clock: TestTime,
        waits: Arc<Mutex<Vec<Duration>>>,
        oversleep: Duration,
        early_wake: bool,
    }
    impl Clock for TestClock {
        fn now(&self) -> Duration {
            //! Authority: Brief 035, host.thread, deterministic host clock.
            self.clock.get()
        }
        fn wait(&mut self, duration: Duration) {
            //! Authority: Brief 035, host.thread, deterministic host clock.
            self.waits.lock().unwrap().push(duration);
            let elapsed = if std::mem::take(&mut self.early_wake) {
                duration / 2
            } else {
                duration + self.oversleep
            };
            self.clock.set(self.clock.get() + elapsed);
        }
    }

    struct Media;

    impl MediaChange for Media {
        fn media_available(&mut self) {
            //! Authority: Brief 029, front.playlist, The playlist.
        }
    }

    struct MachineStub {
        frontend: std::thread::ThreadId,
        audio_per_advance: usize,
        pixels: Vec<[u8; 3]>,
        inputs: Vec<(Pad, Profile)>,
        discs: Vec<Vec<u8>>,
        advances: usize,
        boots: Vec<(Vec<u8>, PathBuf, Profile)>,
        clock: TestTime,
        starts: Vec<Duration>,
        work_time: Duration,
        reports: VecDeque<Advance>,
        reported: Vec<Advance>,
    }

    impl MachineStub {
        fn new() -> Self {
            //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
            Self {
                frontend: std::thread::current().id(),
                audio_per_advance: 0,
                pixels: (0..320)
                    .map(|x| if x % 2 == 0 { [0; 3] } else { [100, 200, 60] })
                    .collect(),
                inputs: Vec::new(),
                discs: Vec::new(),
                advances: 0,
                boots: Vec::new(),
                clock: TestTime::default(),
                starts: Vec::new(),
                work_time: Duration::ZERO,
                reports: VecDeque::new(),
                reported: Vec::new(),
            }
        }
    }

    impl MachineStub {
        fn check_owner(&mut self) {
            //! Authority: Brief 035, host.thread, one machine on its worker.
            let id = std::thread::current().id();
            assert_ne!(id, self.frontend);
        }
    }

    impl Machine for MachineStub {
        fn boot(&mut self, rom: &[u8], mut disc: Disc, profile: Profile) -> Result<(), String> {
            //! Authority: Brief 028, front.launch; Brief 029, front.image / front.playlist.
            self.check_owner();
            assert_eq!(self.advances, 0);
            let path = disc.discs()[0].clone();
            disc.mount_next(&mut Media)
                .map_err(|error| error.to_string())?;
            assert_eq!(disc.image().unwrap().storage(), Storage::Memory);
            let mut bytes = Vec::new();
            disc.image().unwrap().read_to_end(&mut bytes).unwrap();
            self.discs.push(bytes);
            self.boots.push((rom.to_vec(), path, profile));
            Ok(())
        }

        fn set_input(&mut self, input: Input) -> Result<(), String> {
            //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
            self.check_owner();
            self.inputs.push((input.pad, input.profile));
            if let Some(mut disc) = input.disc {
                let mut bytes = Vec::new();
                disc.mount_next(&mut Media)
                    .map_err(|error| error.to_string())?;
                assert_eq!(disc.image().unwrap().storage(), Storage::Memory);
                disc.image().unwrap().read_to_end(&mut bytes).unwrap();
                self.discs.push(bytes);
            }
            Ok(())
        }

        fn advance(&mut self) -> Result<Advance, String> {
            //! Authority: Brief 030, front.speed, The two speeds.
            self.check_owner();
            self.starts.push(self.clock.get());
            self.clock.set(self.clock.get() + self.work_time);
            self.advances += 1;
            let report = self.reports.pop_front().unwrap_or(Advance {
                cycles: 125_000,
                frame_complete: true,
            });
            self.reported.push(report);
            Ok(report)
        }

        fn drain_audio(&mut self, samples: &mut Vec<Stereo>) {
            //! Authority: Brief 035, host.audio, actual samples only.
            self.check_owner();
            samples.extend(std::iter::repeat_n(
                [self.advances as f64, -(self.advances as f64)],
                self.audio_per_advance,
            ));
        }

        fn frame(&self) -> Option<Frame<'_>> {
            //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
            Some(Frame {
                mode: OutputMode {
                    width: 320,
                    vdl_480res: false,
                    vdl_640sc: false,
                },
                height: 1,
                pixels: &self.pixels,
            })
        }
    }

    #[derive(Default)]
    struct HostStub {
        events: VecDeque<Events>,
        frames: Vec<PresentedFrame>,
        samples: Vec<Stereo>,
        fail: bool,
        clock: TestTime,
        waits: Arc<Mutex<Vec<Duration>>>,
        presented_at: Vec<Duration>,
        present_time: Duration,
        oversleep: Duration,
        early_wake: bool,
        observations: Vec<Snapshot>,
    }

    impl Host for HostStub {
        fn audio(&mut self, samples: &mut AudioReader) -> Result<(), String> {
            //! Authority: Brief 035, host.audio, worker-to-frontend handover.
            while let Some(sample) = samples.pop() {
                self.samples.push(sample);
            }
            Ok(())
        }

        fn console(&mut self, snapshot: Snapshot) -> Result<(), String> {
            //! Authority: Brief 034, What the launcher does with it.
            self.observations.push(snapshot);
            Ok(())
        }
        fn poll(&mut self) -> Result<Events, String> {
            //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
            Ok(self.events.pop_front().unwrap_or(Events {
                quit: true,
                ..Events::default()
            }))
        }

        fn present(&mut self, frame: &PresentedFrame) -> Result<(), String> {
            //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
            if self.fail {
                return Err("display failed".into());
            }
            self.frames.push(PresentedFrame {
                width: frame.width,
                height: frame.height,
                pixels: frame.pixels.clone(),
            });
            self.presented_at.push(self.clock.get());
            self.clock.set(self.clock.get() + self.present_time);
            Ok(())
        }

        fn clock(&self) -> Box<dyn Clock> {
            //! Authority: Brief 035, host.thread, deterministic host clock.
            Box::new(TestClock {
                clock: self.clock.clone(),
                waits: self.waits.clone(),
                oversleep: self.oversleep,
                early_wake: self.early_wake,
            })
        }

        fn wait(&mut self, duration: Duration) {
            //! Authority: Brief 030, front.speed, The two speeds.
            self.waits.lock().unwrap().push(duration);
            let elapsed = if std::mem::take(&mut self.early_wake) {
                duration / 2
            } else {
                duration + self.oversleep
            };
            self.clock.set(self.clock.get() + elapsed);
        }
    }

    #[test]
    fn worker_audio_reaches_shell_and_overflow_is_reported() {
        //! Authority: Brief 035, host.audio, operator clarification, explicit overflow.
        let mut machine = MachineStub::new();
        machine.audio_per_advance = 1;
        let mut host = HostStub {
            events: (0..3).map(|_| Events::default()).collect(),
            ..HostStub::default()
        };
        let mut options = Options::new(Profile::Original);
        options.speed = Speed::Faster;
        pump(&mut machine, &mut host, options).unwrap();
        assert_eq!(host.samples, [[1.0, -1.0], [2.0, -2.0], [3.0, -3.0]]);
        assert_eq!(host.frames.len(), 3);
        assert_eq!(machine.advances, 3);
        machine.audio_per_advance = 4097;
        let mut host = HostStub {
            events: [Events::default()].into(),
            ..HostStub::default()
        };
        assert_eq!(
            pump(&mut machine, &mut host, Options::new(Profile::Original)),
            Err("host audio ring overflow: rejected 1 newest samples".into())
        );
        assert_eq!(host.samples, [[4.0, -4.0]; 4096]);
        assert_eq!(host.frames.len(), 1);
        assert_eq!(
            machine.inputs.last(),
            Some(&(Pad::default(), Profile::Original))
        );
        let (mut writer, mut reader) =
            host::audio_ring(std::num::NonZeroUsize::new(1).unwrap()).unwrap();
        let mut headless = HeadlessHost {
            output: Path::new("unused"),
            frames: None,
            written: 0,
            presses: Vec::new(),
            hold: 6,
        };
        // A headless capture has no sink, but must still drain the ring so audio
        // production cannot abort frame capture.
        assert_eq!(headless.audio(&mut reader), Ok(()));
        writer.push([0.25, -0.5]).unwrap();
        assert_eq!(headless.audio(&mut reader), Ok(()));
        assert_eq!(reader.pop(), None);
    }

    #[test]
    fn power_suspends_advances_and_keeps_host_controls_alive() {
        //! Authority: Brief 034, What the launcher does with it / What this must not do.
        let mut machine = MachineStub::new();
        let mut host = HostStub {
            events: VecDeque::from([
                Events {
                    power_toggle: true,
                    ..Events::default()
                },
                Events::default(),
                Events {
                    power_toggle: true,
                    ..Events::default()
                },
                Events::default(),
            ]),
            clock: machine.clock.clone(),
            ..HostStub::default()
        };
        let mut options = Options::new(Profile::Original);
        options.speed = Speed::Faster;
        pump(&mut machine, &mut host, options).unwrap();
        assert_eq!(machine.advances, 2);
        assert_eq!(host.frames.len(), 2);
        assert_eq!(*host.waits.lock().unwrap(), [Duration::from_millis(8); 2]);
        assert_eq!(
            host.observations
                .iter()
                .map(|s| s.running)
                .collect::<Vec<_>>(),
            [false, false, true, true, false]
        );
        assert!(machine.boots.is_empty()); // Power never invents a reset/boot.
    }

    #[test]
    fn launch_hands_selected_media_and_profile_to_machine() {
        //! Authority: Brief 028, front.launch; Brief 016, front.shell.
        // Opaque synthetic bytes and recording endpoints; no other core routine.
        let directory = Directory::new();
        let path = directory.0.join("chosen.iso");
        let bytes = [0x31; SECTOR_BYTES];
        std::fs::write(&path, bytes).unwrap();
        for (profile, speed) in [Profile::Original, Profile::Optimised]
            .into_iter()
            .flat_map(|profile| [Speed::Regular, Speed::Faster].map(|speed| (profile, speed)))
        {
            let rom = b"chosen opaque ROM";
            let mut machine = MachineStub::new();
            let mut host = HostStub {
                events: VecDeque::from([Events::default()]),
                ..HostStub::default()
            };
            let mut options = Options::new(profile);
            options.speed = speed;
            launch_with_host(
                &mut machine,
                rom,
                Disc::open(&path).unwrap(),
                &mut host,
                options,
            )
            .unwrap();
            assert_eq!(machine.boots, [(rom.to_vec(), path.clone(), profile)]);
            assert_eq!(machine.discs, [bytes]);
            assert_eq!(machine.advances, 1);
            assert_eq!(
                host.waits.lock().unwrap().is_empty(),
                speed == Speed::Faster
            );
            assert_eq!(machine.inputs, [(Pad::default(), profile); 2]);

            let mut machine = MachineStub::new();
            assert!(launch_with_host(
                &mut machine,
                &[],
                Disc::open(&path).unwrap(),
                &mut HostStub::default(),
                Options::new(profile),
            )
            .is_err());
            assert!(machine.boots.is_empty());
            assert_eq!(machine.advances, 0);
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn runner_executes_selected_rom_and_drive_serves_selected_medium() {
        //! Authority: Brief 028; Opera Hardware Specification, section 6.1.2;
        //! Panasonic FZ-1 Technical Guide (US), sections 4-3-1, 4-3-3.
        use retro3do_core::{clio::Revision, drive::Operation, memory::MemoryMap};
        use std::io::Cursor;

        let directory = Directory::new();
        let path = directory.0.join("first.iso");
        let second = directory.0.join("second.iso");
        let list = directory.0.join("title.m3u");
        let mut bytes = [0x31; SECTOR_BYTES];
        bytes[..23].copy_from_slice(b"prefix:the chosen bytes");
        std::fs::write(&path, bytes).unwrap();
        std::fs::write(&second, [0x52; SECTOR_BYTES]).unwrap();
        std::fs::write(&list, "first.iso\nsecond.iso\n").unwrap();
        for profile in [Profile::Original, Profile::Optimised] {
            let mut runner = Runner {
                machine: CoreMachine::new(
                    Profile::Original,
                    Revision::Red,
                    0x0102_0000,
                    MemoryMap::default(),
                ),
                cycles_per_advance: NonZeroU64::new(1).unwrap(),
                pad: Pad::default(),
                media: Device::new(
                    std::num::NonZeroUsize::new(8).unwrap(),
                    std::num::NonZeroUsize::new(1).unwrap(),
                ),
                disc: None,
                activity: Activity::default(),
                instructions: 0,
                frames: 0,
                read_data_remaining: None,
            };
            // Assign only this caller-selected endpoint; no bus topology guess.
            runner.media.assignment_strobe(true).unwrap();
            runner
                .media
                .transact(retro3do_core::xbus::Transaction::Selection, 0);
            // Original test program: MOV r0,#42; MOV r0,#43; B .
            let rom: Vec<_> = [0xe3a0_002au32, 0xe3a0_002b, 0xeaff_fffe]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect();
            runner
                .boot(&rom, Disc::open(&list).unwrap(), profile)
                .unwrap();
            assert_eq!(runner.machine.profile(), profile);
            assert_eq!(runner.machine.cpu.register(0), 42);
            runner
                .set_input(Input {
                    pad: Pad::default(),
                    profile,
                    disc: None,
                })
                .unwrap();
            let before = runner.machine.cycles();
            let report = runner.advance().unwrap();
            assert_eq!(report.cycles, runner.machine.cycles() - before);
            assert!(!report.frame_complete);
            assert_eq!(runner.machine.cpu.register(0), 43);
            assert_eq!(
                runner.title_boot_report(),
                TitleBootReport {
                    instructions: 2,
                    cycles: runner.machine.cycles(),
                    frames: 0,
                    medium_reads: MediumReads::default(),
                    mounted_disc: Some(0),
                    stopped: None,
                }
            );
            assert_eq!(runner.disc.as_ref().unwrap().mounted(), Some(0));
            assert_eq!(runner.media.poll() & 4, 4);
            runner
                .media
                .transact(retro3do_core::xbus::Transaction::WritePoll, 0x0e);
            // Drive reads are from the snapshot, even if the source changes.
            std::fs::write(&path, [0x77; SECTOR_BYTES]).unwrap();
            assert!(runner.frame().is_none());

            let drive = runner.machine.drive();
            assert!(drive.refill_from_medium(7, 3).is_err());
            drive
                .submit(&[Operation::ReadData as u8, 0, 0, 0, 0, 0, 0])
                .unwrap();
            assert!(drive.mount(Cursor::new(b"wrong medium")).is_err());
            assert!(drive.refill_from_medium(0, 32769).is_err());
            assert!(drive.refill_from_medium(u64::MAX, 2).is_err());
            drive.refill_from_medium(7, 3).unwrap();
            assert_eq!(runner.activity.medium_reads().calls, 1);
            assert_eq!(runner.activity.medium_reads().bytes, 3);
            assert!(drive
                .refill_from_medium(SECTOR_BYTES as u64 - 1, 4)
                .is_err());
            let mut data = [0xa5; 8];
            assert_eq!(drive.read_data(&mut data).bytes, 3);
            assert_eq!(&data, b"the\xa5\xa5\xa5\xa5\xa5");
            drive.refill_from_medium(11, 6).unwrap();
            assert_eq!(drive.read_data(&mut data).bytes, 6);
            assert_eq!(&data[..6], b"chosen");
            drive.complete(&[], Some(0xe1)).unwrap();
            assert_eq!(drive.read_status(), Some(0x10));
            assert_eq!(drive.read_status(), Some(0xe1));

            // Failed swap retains the old drive/index and sends no notification.
            runner
                .machine
                .drive()
                .submit(&[Operation::ReadData as u8, 0, 0, 0, 0, 0, 0])
                .unwrap();
            assert!(runner.mount_next().is_err());
            assert_eq!(runner.disc.as_ref().unwrap().mounted(), Some(0));
            assert_eq!(runner.media.poll() & 4, 0);
            runner.machine.drive().refill_from_medium(7, 3).unwrap();
            let mut data = [0; 3];
            assert_eq!(runner.machine.drive().read_data(&mut data).bytes, 3);
            assert_eq!(&data, b"the");
            runner.machine.drive().complete(&[], Some(0xe1)).unwrap();
            while runner.machine.drive().read_status().is_some() {}
            assert!(runner.mount_next().unwrap());
            assert_eq!(runner.disc.as_ref().unwrap().mounted(), Some(1));
            assert_eq!(runner.media.poll() & 4, 4);
            runner
                .machine
                .drive()
                .submit(&[Operation::ReadData as u8, 0, 0, 0, 0, 0, 0])
                .unwrap();
            runner.machine.drive().refill_from_medium(0, 3).unwrap();
            assert_eq!(runner.machine.drive().read_data(&mut data).bytes, 3);
            assert_eq!(data, [0x52; 3]);
            runner.machine.drive().complete(&[], Some(0xe1)).unwrap();
            while runner.machine.drive().read_status().is_some() {}
            runner
                .media
                .transact(retro3do_core::xbus::Transaction::WritePoll, 0x0e);
            assert!(!runner.mount_next().unwrap());
            assert_eq!(runner.media.poll() & 4, 0);
            std::fs::write(&path, bytes).unwrap();

            // An actual unsupported MMIO read propagates through launch boot.
            runner.machine.cpu.set_register(1, 0x0320_1000);
            assert!(runner
                .boot(
                    &0xe591_0000u32.to_le_bytes(),
                    Disc::open(&path).unwrap(),
                    profile
                )
                .is_err());
            assert!(runner.machine.stopped().is_some());
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn runner_stops_at_first_capture_and_preserves_instruction_cycles() {
        //! Authority: Brief 030, front.speed, What you must write; Brief 015, machine.run.
        use retro3do_core::{
            clio::Revision,
            enhance::resolution::DisplayControl,
            madam::frame::{Framebuffer, PixelFormat},
            memory::MemoryMap,
        };
        use std::num::{NonZeroU32, NonZeroUsize};

        // Deliberately synthetic capture timing, not a hardware frame period.
        for profile in [Profile::Original, Profile::Optimised] {
            let mut runner = Runner {
                machine: CoreMachine::new(
                    profile,
                    Revision::Red,
                    0x0102_0000,
                    MemoryMap::default(),
                ),
                cycles_per_advance: NonZeroU64::new(1000).unwrap(),
                pad: Pad::default(),
                media: Device::new(NonZeroUsize::new(8).unwrap(), NonZeroUsize::new(1).unwrap()),
                disc: None,
                activity: Activity::default(),
                instructions: 0,
                frames: 0,
                read_data_remaining: None,
            };
            let rom: Vec<_> = [0xe3a0_002au32, 0xe3a0_002b, 0xeaff_fffe]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect();
            runner.machine.boot(&rom).unwrap();
            let frame =
                Framebuffer::new(DisplayControl::BlueMsysbits(0), 1, PixelFormat::Rgb555, 0)
                    .unwrap();
            runner
                .machine
                .attach_scanout(frame, vec![0x100; 320], NonZeroU32::new(7).unwrap())
                .unwrap();
            let before = runner.machine.cycles();
            let report = runner.advance().unwrap();
            // The capture is due after 7 cycles, and the run stops at the
            // first instruction boundary past it. Each fetch is from ROM,
            // 35 ticks (Opera Hardware Specification, section 2.2.1): the
            // MOV's one fetch ends at 35 ticks, cycle 18 with the odd tick
            // rounded into this cycle.
            assert_eq!(
                report,
                Advance {
                    cycles: 18,
                    frame_complete: true
                }
            );
            assert_eq!(runner.machine.cycles() - before, report.cycles);
            runner.cycles_per_advance = NonZeroU64::new(2).unwrap();
            let before = runner.machine.cycles();
            let report = runner.advance().unwrap();
            // The branch is three ROM fetches, 105 ticks: 52 cycles after
            // the tick carried from the first advance, and they pass a
            // capture.
            assert_eq!(
                report,
                Advance {
                    cycles: 52,
                    frame_complete: true
                }
            );
            assert_eq!(runner.machine.cycles() - before, report.cycles);
        }
    }

    #[test]
    fn speed_changes_host_pacing_without_changing_machine_cycles() {
        //! Authority: Brief 030, front.speed, The two speeds / The two profiles;
        //! Opera Hardware Specification (1993-08-18), section 2.2.1.
        // Synthetic reports and a virtual host clock; no core execution or sleep.
        let reports = [
            (12_500, false),
            (112_500, true),
            (125_000, true),
            (12_500, false),
            (37_500, true),
        ]
        .map(|(cycles, frame_complete)| Advance {
            cycles,
            frame_complete,
        });
        for profile in [Profile::Original, Profile::Optimised] {
            let mut observations = Vec::new();
            for speed in [Speed::Regular, Speed::Faster] {
                let mut machine = MachineStub::new();
                machine.reports = reports.into();
                machine.work_time = Duration::from_micros(250);
                let mut host = HostStub {
                    events: (0..reports.len()).map(|_| Events::default()).collect(),
                    clock: machine.clock.clone(),
                    present_time: Duration::from_micros(250),
                    ..HostStub::default()
                };
                let mut options = Options::new(profile);
                assert_eq!(options.speed, Speed::Regular);
                options.speed = speed;
                pump(&mut machine, &mut host, options).unwrap();
                assert_eq!(machine.reported, reports);
                assert_eq!(host.frames.len(), 3); // No stale/incomplete redraws.
                let (starts, presented, waits): (&[u64], &[u64], &[u64]) = match speed {
                    Speed::Regular => (
                        &[0, 1_000, 10_000, 20_000, 21_000],
                        &[1_250, 10_250, 21_250],
                        &[750, 8_500, 9_500, 750, 2_500],
                    ),
                    Speed::Faster => (&[0, 250, 750, 1_250, 1_500], &[500, 1_000, 1_750], &[]),
                };
                assert_eq!(
                    machine.starts,
                    starts
                        .iter()
                        .map(|&us| Duration::from_micros(us))
                        .collect::<Vec<_>>()
                );
                assert_eq!(
                    host.presented_at,
                    presented
                        .iter()
                        .map(|&us| Duration::from_micros(us))
                        .collect::<Vec<_>>()
                );
                assert_eq!(
                    *host.waits.lock().unwrap(),
                    waits
                        .iter()
                        .map(|&us| Duration::from_micros(us))
                        .collect::<Vec<_>>()
                );
                observations.push((
                    machine.inputs,
                    machine.reported,
                    host.frames
                        .into_iter()
                        .map(|frame| (frame.width, frame.height, frame.pixels))
                        .collect::<Vec<_>>(),
                ));
            }
            assert_eq!(observations[0], observations[1]);
        }
    }

    #[test]
    fn runner_delivers_register_derived_rgb_and_real_completion() {
        //! Authority: Opera Hardware Specification, sections 3.2.4, 3.15.1–3.15.6;
        //! Opera Hardware Addresses, DMA stack map p.17; Brief 037.
        use retro3do_core::{clio::Revision, machine::Device as _, memory::MemoryMap};
        use std::num::NonZeroUsize;

        for profile in [Profile::Original, Profile::Optimised] {
            let mut machine =
                CoreMachine::new(profile, Revision::Red, 0x0102_0000, MemoryMap::default());
            // Independent flat-background VDL vector, not a title picture.
            // CPU executes an ordinary RAM branch while real video counters run.
            for (address, word) in [
                (0, 0xeaff_fffeu32),
                (0x0020_0100, 16),
                (0x0020_010c, 0x0020_0200),
                (0x0020_0200, (1 << 21) | (3 << 15) | (2 << 9)),
                (0x0020_0204, 0x0021_0000),
                (0x0020_0208, 0x0021_0000),
                (0x0020_020c, 0x0020_0100),
                (0x0020_0210, 0xe00c_2238),
                (0x0020_0214, 0xc000_0020),
                (0x0330_0584, 0x0020_0100),
                (0x0330_0008, 1 << 13),
            ] {
                machine.write(address, &word.to_le_bytes());
            }
            machine.enable_picture();
            let mut runner = Runner {
                machine,
                cycles_per_advance: NonZeroU64::new(2_000_000).unwrap(),
                pad: Pad::default(),
                media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
                disc: None,
                activity: Activity::default(),
                instructions: 0,
                frames: 0,
                read_data_remaining: None,
            };
            assert!(runner.frame().is_none());
            let start = runner.machine.cycles();
            let advance = runner.advance().unwrap();
            assert!(advance.frame_complete);
            assert_eq!(runner.machine.cycles() - start, advance.cycles);
            // The first complete pair is available at the upper field; delivery
            // need not wait for the following lower-field frame boundary.
            assert!(advance.cycles > 400_000 && advance.cycles < 500_000);
            assert_eq!(runner.machine.presentation_frames(), 1);
            // The first pair includes the cold-start palette field. The next
            // field replaces it with the programmed background at field rate.
            let next = runner.advance().unwrap();
            assert!(next.frame_complete);
            assert!(next.cycles > 200_000 && next.cycles < 220_000);
            assert_eq!(runner.machine.presentation_frames(), 2);
            let frame = runner.frame().unwrap();
            assert_eq!((frame.mode.width, frame.height), (320, 480));
            assert!(frame.pixels.iter().all(|&rgb| rgb == [12, 34, 56]));
            runner.cycles_per_advance = NonZeroU64::new(2).unwrap();
            assert!(!runner.advance().unwrap().frame_complete);
            assert_eq!(runner.frame().unwrap().pixels[0], [12, 34, 56]);
        }
    }

    #[test]
    fn internal_surface_refusal_does_not_stop_runner_advance() {
        //! Authority: Brief 051; CLEAN-ROOM.md §6 (host refusal cannot change
        //! hardware execution); WO 94/10643, Tables 1.0–1.2.
        use retro3do_core::{
            machine::Device as _,
            madam::ccb::Flags,
            memory::{MemoryMap, MADAM_ADDR},
        };

        const CCB: u32 = 0x0020_1000;
        const SOURCE: u32 = 0x0020_2000;
        const READ: u32 = 0x0020_3000;
        const FRAME: u32 = 0x0020_4000;

        let mut machine = CoreMachine::new(
            Profile::Optimised,
            Revision::Red,
            0x0102_0000,
            MemoryMap::default(),
        );
        let put = |machine: &mut CoreMachine, address, word: u32| {
            machine.write(address, &word.to_le_bytes());
        };
        put(&mut machine, 0, 0xeaff_fffe); // Branch in place.
        let flags = Flags::LAST
            | Flags::NPABS
            | Flags::SPABS
            | Flags::PPABS
            | Flags::LDSIZE
            | Flags::LDPRS
            | Flags::LDPPMP
            | Flags::CCBPRE
            | Flags::YOXY
            | Flags::ACW
            | Flags::ACCW
            | Flags::NOBLK;
        for (i, word) in [
            flags,
            0,
            SOURCE,
            0,
            0,
            0,
            1 << 20,
            0,
            0,
            1 << 16,
            0,
            0,
            0x1f00_1f00,
            0x56,
            0x1000,
        ]
        .into_iter()
        .enumerate()
        {
            put(&mut machine, CCB + i as u32 * 4, word);
        }
        put(&mut machine, CCB + 24, 1 << 19);
        put(&mut machine, CCB + 52, 0x16);
        put(&mut machine, CCB + 56, 0x1003);
        put(&mut machine, SOURCE, 0x7c00_03e0);
        put(&mut machine, SOURCE + 4, 0x001f_4210);
        for (offset, word) in [
            (0x110, 0x2000_0000),
            (0x130, 0x1414),
            (0x134, 1),
            (0x138, READ),
            (0x13c, FRAME),
            (0x5a4, CCB),
            (0x100, 0),
        ] {
            put(&mut machine, MADAM_ADDR + offset, word);
        }
        assert!(machine.internal_cel_frame().unwrap().is_some());

        // The enhancement draws into FRAME, but this independent flat-background
        // VDL scans 0x0021_0000. The host enhancement is refused; scanout is not.
        for (address, word) in [
            (0x0020_0100, 16),
            (0x0020_010c, 0x0020_0200),
            (0x0020_0200, (1 << 21) | (3 << 15) | (2 << 9)),
            (0x0020_0204, 0x0021_0000),
            (0x0020_0208, 0x0021_0000),
            (0x0020_020c, 0x0020_0100),
            (0x0020_0210, 0xe00c_2238),
            (0x0020_0214, 0xc000_0020),
        ] {
            put(&mut machine, address, word);
        }
        put(&mut machine, MADAM_ADDR + 0x584, 0x0020_0100);
        put(&mut machine, MADAM_ADDR + 8, 1 << 13);
        machine.enable_picture();
        let mut runner = Runner {
            machine,
            cycles_per_advance: NonZeroU64::new(2_000_000).unwrap(),
            pad: Pad::default(),
            media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
            disc: None,
            activity: Activity::default(),
            instructions: 0,
            frames: 0,
            read_data_remaining: None,
        };
        let advance = runner.advance().unwrap();
        assert!(advance.frame_complete);
        assert!(matches!(
            runner.machine.internal_cel_frame(),
            Err(retro3do_core::madam::internal::Error::Source(
                "previous scanout outside internal target"
            ))
        ));
        // Replace the first field acquired before CLUT initialization.
        assert!(runner.advance().unwrap().frame_complete);
        let frame = runner.frame().unwrap();
        assert_eq!((frame.mode.width, frame.height), (320, 480));
        assert!(frame.pixels.iter().all(|&rgb| rgb == [12, 34, 56]));
    }

    #[test]
    fn speed_switches_rebase_and_late_hosts_keep_every_frame() {
        //! Authority: Brief 030, front.speed, The two speeds / The two profiles.
        let mut machine = MachineStub::new();
        let mut host = HostStub {
            events: [
                None,
                Some(Speed::Regular),
                Some(Speed::Faster),
                Some(Speed::Regular),
                Some(Speed::Regular),
            ]
            .into_iter()
            .map(|speed| Events {
                speed,
                ..Events::default()
            })
            .collect(),
            clock: machine.clock.clone(),
            present_time: Duration::from_millis(3),
            oversleep: Duration::from_millis(2),
            ..HostStub::default()
        };
        pump(&mut machine, &mut host, Options::new(Profile::Original)).unwrap();
        assert_eq!(
            machine.starts,
            [0, 12, 22, 25, 37].map(Duration::from_millis)
        );
        assert_eq!(
            *host.waits.lock().unwrap(),
            [7, 5, 7, 5].map(Duration::from_millis)
        );
        assert_eq!(
            machine
                .reported
                .iter()
                .map(|report| report.cycles)
                .sum::<u64>(),
            625_000
        );
        assert_eq!(host.frames.len(), 5);
        assert!(machine
            .inputs
            .iter()
            .all(|(_, profile)| *profile == Profile::Original));

        // A slow host never waits and still presents every completion.
        let mut machine = MachineStub::new();
        machine.work_time = Duration::from_millis(15);
        let mut host = HostStub {
            events: (0..3).map(|_| Events::default()).collect(),
            clock: machine.clock.clone(),
            ..HostStub::default()
        };
        pump(&mut machine, &mut host, Options::new(Profile::Optimised)).unwrap();
        assert!(host.waits.lock().unwrap().is_empty());
        assert_eq!(machine.starts, [0, 15, 30].map(Duration::from_millis));
        assert_eq!(host.frames.len(), 3);
    }

    #[test]
    fn regular_retains_single_cycles_and_rechecks_early_wakes() {
        //! Authority: Brief 030, front.speed, The two speeds;
        //! Opera Hardware Specification (1993-08-18), section 2.2.1.
        let mut machine = MachineStub::new();
        machine.reports = [1, 12_500_001, u64::from(u32::MAX) + 1]
            .map(|cycles| Advance {
                cycles,
                frame_complete: false,
            })
            .into();
        let mut host = HostStub {
            events: (0..3).map(|_| Events::default()).collect(),
            clock: machine.clock.clone(),
            early_wake: true,
            ..HostStub::default()
        };
        pump(&mut machine, &mut host, Options::new(Profile::Original)).unwrap();
        assert_eq!(
            *host.waits.lock().unwrap(),
            [
                Duration::from_nanos(80),
                Duration::from_nanos(40),
                Duration::from_nanos(1_000_000_080),
                Duration::from_nanos(343_597_383_680)
            ]
        );
        assert_eq!(
            machine.starts,
            [
                Duration::ZERO,
                Duration::from_nanos(80),
                Duration::from_nanos(1_000_000_160)
            ]
        );
        assert!(host.frames.is_empty());
    }

    #[test]
    fn presents_given_picture_without_modifying_it() {
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        let mut machine = MachineStub::new();
        let original = machine.pixels.clone();
        let held = Pad {
            stick: Stick::DownLeft,
            fire_1: true,
            switch_2: true,
            ..Pad::default()
        };
        let mut host = HostStub {
            events: VecDeque::from([
                Events {
                    pad: held,
                    ..Events::default()
                },
                Events {
                    profile: Some(Profile::Optimised),
                    ..Events::default()
                },
                Events {
                    profile: Some(Profile::Original),
                    ..Events::default()
                },
            ]),
            ..HostStub::default()
        };
        let mut options = Options::new(Profile::Original);
        options.display.channels[0] = std::array::from_fn(|x| 255 - x as u8);
        pump(&mut machine, &mut host, options).unwrap();
        assert_eq!(host.frames.len(), 3);
        for index in [0, 2] {
            assert_eq!(
                (host.frames[index].width, host.frames[index].height),
                (320, 1)
            );
            assert_eq!(host.frames[index].pixels, original);
        }
        let enhanced = &host.frames[1];
        assert_eq!((enhanced.width, enhanced.height), (640, 2));
        assert_eq!(enhanced.pixels.len(), 1280);
        assert_eq!(
            &enhanced.pixels[..3],
            &[[255, 0, 0], [230, 50, 15], [180, 150, 45]]
        );
        assert_eq!(&enhanced.pixels[..640], &enhanced.pixels[640..]);
        assert_eq!(machine.pixels, original);
        assert_eq!(machine.advances, 3);
        assert_eq!(
            machine.inputs,
            [
                (held, Profile::Original),
                (Pad::default(), Profile::Optimised),
                (Pad::default(), Profile::Original),
                (Pad::default(), Profile::Original),
            ]
        );

        // The initial caller profile also applies before any UI selection.
        let mut host = HostStub {
            events: VecDeque::from([Events::default()]),
            ..HostStub::default()
        };
        pump(&mut machine, &mut host, Options::new(Profile::Optimised)).unwrap();
        assert_eq!((host.frames[0].width, host.frames[0].height), (640, 2));
        assert_eq!(host.frames[0].pixels[0], [0, 0, 0]);
        assert_eq!(machine.pixels, original);
    }

    #[test]
    fn host_directions_and_buttons_use_only_the_existing_pad() {
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        for (directions, stick) in [
            ([false, false, false, false], Stick::Centre),
            ([true, false, false, false], Stick::Up),
            ([false, true, false, false], Stick::Down),
            ([false, false, true, false], Stick::Left),
            ([false, false, false, true], Stick::Right),
            ([true, false, true, false], Stick::UpLeft),
            ([true, false, false, true], Stick::UpRight),
            ([false, true, true, false], Stick::DownLeft),
            ([false, true, false, true], Stick::DownRight),
            ([true, true, true, true], Stick::Centre),
            ([true, true, false, true], Stick::Right),
        ] {
            assert_eq!(pad(directions, [false; 4]).stick, stick);
        }
        for bits in 0..16 {
            let buttons = std::array::from_fn(|bit| bits & (1 << bit) != 0);
            let pad = pad([false; 4], buttons);
            assert_eq!(
                [pad.fire_1, pad.fire_2, pad.switch_1, pad.switch_2],
                buttons
            );
        }
    }

    #[test]
    fn advance_loads_host_pad_onto_the_player_bus_wire() {
        //! Authority: WO 94/10636, Detailed Description, pp.17–18,22–23;
        //! Opera Hardware Specification, §3.19; Brief 016, front.shell.
        use retro3do_core::{clio::Revision, memory::MemoryMap, oma::request::Memory};
        use std::num::NonZeroUsize;

        #[derive(Default)]
        struct Ram {
            writes: Vec<(u32, u32)>,
        }
        impl Memory for Ram {
            fn read_word(&mut self, _address: u32) -> u32 {
                0
            }
            fn write_word(&mut self, address: u32, word: u32) {
                self.writes.push((address, word));
            }
        }

        let directory = Directory::new();
        let path = directory.0.join("disc.iso");
        std::fs::write(&path, [0x31; SECTOR_BYTES]).unwrap();
        let mut runner = Runner {
            machine: CoreMachine::new(
                Profile::Original,
                Revision::Red,
                0x0102_0000,
                MemoryMap::default(),
            ),
            cycles_per_advance: NonZeroU64::new(1).unwrap(),
            pad: Pad::default(),
            media: Device::new(NonZeroUsize::new(8).unwrap(), NonZeroUsize::new(1).unwrap()),
            disc: None,
            activity: Activity::default(),
            instructions: 0,
            frames: 0,
            read_data_remaining: None,
        };
        let rom: Vec<_> = [0xe3a0_002au32, 0xeaff_fffe]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        runner
            .boot(&rom, Disc::open(&path).unwrap(), Profile::Original)
            .unwrap();

        let pad = Pad {
            stick: Stick::Up,
            fire_1: true,
            ..Pad::default()
        };
        runner
            .set_input(Input {
                pad,
                profile: Profile::Original,
                disc: None,
            })
            .unwrap();
        runner.advance().unwrap();

        // One word pair: word 0 is the old shifter, word 1 is the first report
        // shifted MSB-first into it (§3.19).
        let port = &mut runner.machine.board.chips.madam.player_bus;
        port.write(0x570, 0x0001_0000);
        port.write(0x578, 0x0020_1000);
        port.write(0x574, 1 << 2);
        let mut ram = Ram::default();
        assert!(port.transfer(true, &mut ram).unwrap());
        let expected = pad
            .report()
            .bits()
            .iter()
            .fold(0u32, |word, bit| (word << 1) | u32::from(*bit))
            << 24;
        assert_eq!(ram.writes.len(), 2);
        assert_eq!(ram.writes[1].1, expected);
        assert_ne!(expected, 0);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn disc_is_read_only_and_errors_release_input_without_advancing() {
        //! Authority: Brief 016, front.shell; CLEAN-ROOM.md, section 6.
        let directory = Directory::new();
        let path = directory.0.join("disc.iso");
        let bytes = [0x31; SECTOR_BYTES];
        std::fs::write(&path, bytes).unwrap();
        let mut machine = MachineStub::new();
        let mut host = HostStub {
            events: VecDeque::from([Events {
                disc: Some(path.clone()),
                ..Events::default()
            }]),
            ..HostStub::default()
        };
        pump(&mut machine, &mut host, Options::new(Profile::Original)).unwrap();
        assert_eq!(machine.discs, [bytes]);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(&path).unwrap();
        let advances = machine.advances;
        let mut host = HostStub {
            events: VecDeque::from([Events {
                disc: Some(path),
                ..Events::default()
            }]),
            ..HostStub::default()
        };
        assert!(pump(&mut machine, &mut host, Options::new(Profile::Original)).is_err());
        assert_eq!(machine.advances, advances);
        assert_eq!(
            machine.inputs.last(),
            Some(&(Pad::default(), Profile::Original))
        );

        let mut host = HostStub {
            events: [Events {
                profile: Some(Profile::Optimised),
                disc: Some(directory.0.join("missing.iso")),
                ..Events::default()
            }]
            .into(),
            ..HostStub::default()
        };
        assert!(pump(&mut machine, &mut host, Options::new(Profile::Original)).is_err());
        assert_eq!(machine.advances, advances);
        assert_eq!(
            machine.inputs.last(),
            Some(&(Pad::default(), Profile::Optimised))
        );

        let held = Pad {
            fire_1: true,
            ..Pad::default()
        };
        let mut host = HostStub {
            events: VecDeque::from([Events {
                pad: held,
                ..Events::default()
            }]),
            fail: true,
            ..HostStub::default()
        };
        assert_eq!(
            pump(&mut machine, &mut host, Options::new(Profile::Original)),
            Err("display failed".into())
        );
        assert_eq!(machine.advances, advances + 1);
        assert_eq!(
            &machine.inputs[machine.inputs.len() - 2..],
            &[
                (held, Profile::Original),
                (Pad::default(), Profile::Original)
            ]
        );
    }

    #[test]
    fn runner_disc_swap_and_tray_close_rearm_clio_media_access() {
        //! Authority: Opera Hardware Specification, §§3.22.1–3.22.2, 3.22.4;
        //! WO 94/16382, Detailed Description, II.F–G.
        use retro3do_core::clio::xbus::{POLL, SEL};
        use retro3do_core::clio::CLIO_ADDR;
        use retro3do_core::drive::Operation;

        let directory = Directory::new();
        let disc1 = directory.0.join("disc1.iso");
        let disc2 = directory.0.join("disc2.iso");
        let disc3 = directory.0.join("disc3.iso");
        let m3u = directory.0.join("pair.m3u");
        std::fs::write(&disc1, [0x11; SECTOR_BYTES]).unwrap();
        std::fs::write(&disc2, [0x22; SECTOR_BYTES]).unwrap();
        std::fs::write(&disc3, [0x33; SECTOR_BYTES]).unwrap();
        std::fs::write(&m3u, "disc1.iso\ndisc2.iso\n").unwrap();

        let mut runner = Runner::new(Profile::Original);
        let rom: Vec<_> = [0xe3a0_0000u32, 0xeaff_fffe]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect();
        runner
            .boot(&rom, Disc::open(&m3u).unwrap(), Profile::Original)
            .unwrap();

        let clio = &mut runner.machine.board.chips.clio;
        clio.write(CLIO_ADDR + SEL, 0);
        assert_eq!(clio.read(CLIO_ADDR + POLL), 0xc0);
        // Host acknowledges the initial media-access latch -> 0x40.
        clio.write(CLIO_ADDR + POLL, 0x80);
        assert_eq!(clio.read(CLIO_ADDR + POLL), 0x40);

        // 1. mount_next() must re-arm CLIO device 0's media-access latch (0x40 -> 0xc0).
        runner.machine.drive().set_tray_open(true);
        assert!(runner.mount_next().unwrap());
        assert!(!runner.machine.drive().tray_open());
        let clio = &mut runner.machine.board.chips.clio;
        assert_eq!(
            clio.read(CLIO_ADDR + POLL),
            0xc0,
            "mount_next must re-arm CLIO device 0 media_access"
        );
        clio.write(CLIO_ADDR + POLL, 0x80);
        assert_eq!(clio.read(CLIO_ADDR + POLL), 0x40);

        // 2. set_input(disc: Some(...)) must re-arm CLIO device 0's media-access latch.
        runner.machine.drive().set_tray_open(true);
        runner
            .set_input(Input {
                pad: Pad::default(),
                profile: Profile::Original,
                disc: Some(Disc::open(&disc3).unwrap()),
            })
            .unwrap();
        assert!(!runner.machine.drive().tray_open());
        let clio = &mut runner.machine.board.chips.clio;
        assert_eq!(
            clio.read(CLIO_ADDR + POLL),
            0xc0,
            "set_input disc swap must re-arm CLIO device 0 media_access"
        );
        clio.write(CLIO_ADDR + POLL, 0x80);
        assert_eq!(clio.read(CLIO_ADDR + POLL), 0x40);

        // 3. DrawerOpen -> DrawerClose with a mounted medium must re-arm media_access.
        runner
            .machine
            .drive()
            .submit(&[Operation::DrawerOpen as u8, 0, 0, 0, 0, 0, 0])
            .unwrap();
        runner.service_drive().unwrap();
        while runner.machine.drive().read_status().is_some() {}
        assert!(runner.machine.drive().tray_open());
        assert_eq!(runner.machine.board.chips.clio.read(CLIO_ADDR + POLL), 0x40);

        runner
            .machine
            .drive()
            .submit(&[Operation::DrawerClose as u8, 0, 0, 0, 0, 0, 0])
            .unwrap();
        runner.service_drive().unwrap();
        while runner.machine.drive().read_status().is_some() {}
        assert!(!runner.machine.drive().tray_open());
        let clio = &mut runner.machine.board.chips.clio;
        assert_eq!(
            clio.read(CLIO_ADDR + POLL),
            0xc0,
            "DrawerClose after DrawerOpen must re-arm CLIO device 0 media_access"
        );
        clio.write(CLIO_ADDR + POLL, 0x80);
        assert_eq!(clio.read(CLIO_ADDR + POLL), 0x40);

        // A redundant DrawerClose when the tray is already closed must not re-arm it.
        runner
            .machine
            .drive()
            .submit(&[Operation::DrawerClose as u8, 0, 0, 0, 0, 0, 0])
            .unwrap();
        runner.service_drive().unwrap();
        while runner.machine.drive().read_status().is_some() {}
        assert_eq!(
            runner.machine.board.chips.clio.read(CLIO_ADDR + POLL),
            0x40,
            "redundant DrawerClose while tray is already closed must not re-arm media_access"
        );
    }
}
