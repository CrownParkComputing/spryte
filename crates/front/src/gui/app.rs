// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Emulation core (`retro3do-core`) and execution adapter (`shell::Runner`)
//! wiring for the `retro3do-gui` visual front end.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Key, TextureOptions};
use eframe::egui_wgpu;

use retro3do_core::audio::mix::Stereo;
use retro3do_core::enhance::present::Frame as CoreFrame;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::ROM_SIZE;
use retro3do_core::pbus::{Pad, Report};
use retro3do_core::profile::Profile;

#[cfg(not(target_os = "android"))]
use crate::gui::audio::HostFallback;
use crate::gui::config::{self, Config, Game, Overdrive};
use crate::gui::debug::DebugWindow;
use crate::gui::gpu_cels::{self, SpanRenderer};
use crate::gui::gpu_scale::GpuScaler;
use crate::gui::machine;
use crate::gui::playing_pipeline::{FrameGen, OverdrivePacer, PlayingPipeline};
use crate::gui::repaint_census::{CatchUpExit, RepaintCensus, RepaintSample};
#[cfg(not(target_os = "android"))]
use crate::gui::sdl_pad::Gamepads;
use crate::gui::touch_pad;
use crate::gui::{pad_from_mask, PadButton, MAX_PADS};
use crate::shell::{Disc, Machine as ShellMachine, Runner, Speed};

/// Nominal CPU cycles per advance quantum (~10 ms at 12.5 MHz).
pub const QUANTUM_CYCLES: u64 = 125_000;

const FIELD_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// How far ahead of the wall clock the playing worker may run the guest.
const RUN_AHEAD: Duration = Duration::from_nanos(2_000_000_000 / 60);
const ORIGINAL_CATCH_UP_BUDGET: Duration = Duration::from_nanos(2_000_000_000 / 60);

#[cfg(not(target_os = "android"))]
const PCM_BYTES_PER_SECOND: usize =
    retro3do_core::audio::clock::FZ1_PCM_HZ as usize * std::mem::size_of::<[f32; 2]>();

#[cfg(not(target_os = "android"))]
const AUDIO_START_BYTES: usize = PCM_BYTES_PER_SECOND * 3 / 40;

/// Periodic interval for automatic NVRAM persistence while running.
pub const NVRAM_SAVE_INTERVAL: Duration = Duration::from_secs(2);

/// How long software must leave the drive tray open before auto-swapping
/// to the next disc in a multi-disc playlist.
pub const TRAY_AUTO_SWAP_DELAY: Duration = Duration::from_millis(1500);

/// Default host directory for persisted console saves (such as `nvram.bin`).
pub fn default_saves_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("retro3do").join("saves");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("retro3do")
                .join("saves");
        }
    }
    PathBuf::from("saves")
}

/// Active screen of the GUI front end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The machine itself: the console on its table, its drawer and the
    /// disc it wears. Where the app opens.
    #[default]
    Machine,
    /// The library shelf: the titles on show, one row each.
    Launcher,
    Playing,
    /// First-run walkthrough: BIOS, games, artwork and BIOS choice.
    Setup,
    Settings,
}

/// The five pages of the full settings screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Controller,
    Video,
    Paths,
    System,
    Wiki,
}

pub const SETTINGS_TABS: [(SettingsTab, &str, &str); 5] = [
    (
        SettingsTab::Controller,
        "Controller",
        "the pad and its buttons",
    ),
    (SettingsTab::Video, "Video", "how the picture is drawn"),
    (SettingsTab::Paths, "Paths", "where the library lives"),
    (SettingsTab::System, "System", "the BIOS and the CPU"),
    (SettingsTab::Wiki, "Wiki", "how this machine was written"),
];

pub const BG: egui::Color32 = egui::Color32::from_rgb(14, 14, 20);
pub const PANEL: egui::Color32 = egui::Color32::from_rgb(22, 22, 32);
pub const CARD: egui::Color32 = egui::Color32::from_rgb(28, 28, 40);
pub const TEXT_DIM: egui::Color32 = egui::Color32::from_rgb(140, 140, 155);

pub fn settings_head(ui: &mut egui::Ui, title: &str, blurb: &str) {
    ui.label(egui::RichText::new(title).size(22.0).strong());
    ui.add_space(4.0);
    ui.label(egui::RichText::new(blurb).color(TEXT_DIM));
    ui.add_space(18.0);
}

pub fn settings_card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(CARD)
        .inner_margin(18.0)
        .corner_radius(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(title)
                    .size(15.0)
                    .strong()
                    .color(TEXT_DIM),
            );
            ui.add_space(12.0);
            add(ui);
        });
}

/// GPU and CPU fallback presentation textures for the active emulation picture.
#[derive(Default)]
pub struct PresentationTextures {
    pub scaler: Option<GpuScaler>,
    pub gpu_texture: Option<egui::TextureId>,
    pub fallback_texture: Option<egui::TextureHandle>,
    pub frame_size: [usize; 2],
    pub rgba_scratch: Vec<u8>,
    pub picture_live: bool,
    vulkan_upload: bool,
    pub span_renderer: Option<SpanRenderer>,
    pub span_verts: Vec<gpu_cels::Vert>,
}

impl PresentationTextures {
    /// Create presentation texture state, initializing `GpuScaler` if a wgpu
    /// render state is available.
    pub fn new(wgpu: Option<&egui_wgpu::RenderState>) -> Self {
        Self {
            scaler: wgpu.map(|rs| GpuScaler::new(&rs.device)),
            span_renderer: wgpu.map(|rs| SpanRenderer::new(&rs.device)),
            vulkan_upload: wgpu.is_some_and(|rs| {
                rs.adapter.get_info().backend == egui_wgpu::wgpu::Backend::Vulkan
            }),
            ..Self::default()
        }
    }

    /// Return the currently displayable texture id and source dimensions, if live.
    pub fn active_texture(&self) -> Option<(egui::TextureId, egui::Vec2)> {
        if !self.picture_live || self.frame_size[0] == 0 || self.frame_size[1] == 0 {
            return None;
        }
        let size = egui::vec2(self.frame_size[0] as f32, self.frame_size[1] as f32);
        if let Some(id) = self.gpu_texture {
            return Some((id, size));
        }
        self.fallback_texture
            .as_ref()
            .map(|handle| (handle.id(), handle.size_vec2()))
    }
}

#[derive(Default)]
struct PictureChanges {
    last: Vec<[u8; 3]>,
    count: u32,
}

impl PictureChanges {
    fn observe(&mut self, pixels: &[[u8; 3]]) {
        if self.last != pixels {
            self.count += u32::from(!self.last.is_empty());
            self.last.clear();
            self.last.extend_from_slice(pixels);
        }
    }

    fn sample(&mut self, elapsed: Duration) -> Option<f64> {
        let count = std::mem::take(&mut self.count);
        (!self.last.is_empty()).then(|| f64::from(count) / elapsed.as_secs_f64())
    }
}

#[derive(Default)]
struct PresentationRate {
    last_mark: Option<u64>,
    since: Option<Instant>,
    count: u32,
    fps: Option<f64>,
    pictures: PictureChanges,
    picture_fps: Option<f64>,
}

impl PresentationRate {
    fn update(&mut self, now: Instant, mark: u64, uploaded: bool) -> Option<f64> {
        if self.last_mark.is_some_and(|last| mark < last) {
            *self = Self::default();
        }
        if uploaded && self.last_mark != Some(mark) {
            if self.last_mark.is_some() {
                self.count += 1;
            } else {
                self.since = Some(now);
            }
            self.last_mark = Some(mark);
        }
        if let Some(since) = self.since {
            let elapsed = now.saturating_duration_since(since);
            if elapsed >= Duration::from_secs(1) {
                self.fps = Some(f64::from(self.count) / elapsed.as_secs_f64());
                self.picture_fps = self.pictures.sample(elapsed);
                self.since = Some(now);
                self.count = 0;
            }
        }
        self.fps
    }
}

#[cfg(test)]
#[test]
fn presentation_rate_counts_unique_uploads_over_elapsed_time() {
    let mut rate = PresentationRate::default();
    let start = Instant::now();
    assert_eq!(rate.update(start, 10, false), None);
    rate.pictures.observe(&[[16; 3]]);
    assert_eq!(rate.update(start, 10, true), None);
    assert_eq!(
        rate.update(start + Duration::from_millis(250), 10, true),
        None
    );
    rate.pictures.observe(&[[16; 3]]);
    assert_eq!(
        rate.update(start + Duration::from_millis(500), 13, true),
        None
    );
    assert_eq!(
        rate.update(start + Duration::from_millis(750), 14, false),
        None
    );
    rate.pictures.observe(&[[32; 3]]);
    assert_eq!(
        rate.update(start + Duration::from_secs(2), 15, true),
        Some(1.0)
    );
    assert_eq!(rate.picture_fps, Some(0.5));
    assert_eq!(
        rate.update(start + Duration::from_secs(3), 15, false),
        Some(0.0)
    );
    assert_eq!(rate.update(start + Duration::from_secs(4), 0, false), None);
    assert_eq!(rate.update(start + Duration::from_secs(5), 1, true), None);
}

/// Convert stereo `f64` samples from `retro3do-core` into interleaved `f32`
/// frames suitable for SDL3's `AudioStream::put_data_f32`, applying gain/mute
/// and clamping wide mixer output to `[-1.0, 1.0]`.
pub fn stereo_to_interleaved_f32(samples: &[Stereo], volume: f32, muted: bool, out: &mut Vec<f32>) {
    out.clear();
    out.reserve(samples.len().saturating_mul(2));
    let gain = if muted {
        0.0f32
    } else {
        volume.clamp(0.0, 1.0)
    };
    let sanitize = |v: f64| -> f32 {
        if v.is_finite() {
            (v as f32 * gain).clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };
    for &[left, right] in samples {
        out.push(sanitize(left));
        out.push(sanitize(right));
    }
}

#[cfg(not(target_os = "android"))]
#[derive(Clone, Copy, PartialEq, Eq)]
struct AudioMode {
    profile: Profile,
    speed: Speed,
    muted: bool,
    pitch_fallback: bool,
}

/// SDL3 audio playback stream and desktop gamepad handles owned by the GUI.
pub struct SoundAndPads {
    #[cfg(not(target_os = "android"))]
    _sdl: sdl3::Sdl,
    #[cfg(not(target_os = "android"))]
    pub gamepads: Option<Gamepads>,
    #[cfg(not(target_os = "android"))]
    pub audio_stream: Option<sdl3::audio::AudioStreamOwner>,
    #[cfg(not(target_os = "android"))]
    priming_audio: bool,
    #[cfg(not(target_os = "android"))]
    mode: Option<AudioMode>,
    #[cfg(not(target_os = "android"))]
    fallback: HostFallback,
    #[cfg(not(target_os = "android"))]
    fallback_scratch: Vec<[f32; 2]>,
    audio_f32_scratch: Vec<f32>,
    pub muted: bool,
    pub volume: f32,
}

impl SoundAndPads {
    /// Best-effort initialization of SDL3 audio playback and desktop gamepads.
    /// Returns `None` if SDL3 itself cannot be initialized (for example on a
    /// restricted headless host without drivers).
    #[cfg(not(target_os = "android"))]
    pub fn init() -> Option<Self> {
        let sdl = sdl3::init().ok()?;
        let gamepads = sdl.gamepad().ok().map(Gamepads::new);
        let audio_stream = crate::sdl::playback_stream(&sdl).ok();
        Some(Self {
            _sdl: sdl,
            gamepads,
            audio_stream,
            priming_audio: false,
            mode: None,
            fallback: HostFallback::default(),
            fallback_scratch: Vec::new(),
            audio_f32_scratch: Vec::new(),
            muted: false,
            volume: 1.0,
        })
    }

    #[cfg(target_os = "android")]
    pub fn init() -> Option<Self> {
        Some(Self {
            audio_f32_scratch: Vec::new(),
            muted: false,
            volume: 1.0,
        })
    }

    /// Poll attached gamepads for hotplug changes.
    pub fn refresh_pads(&mut self) -> bool {
        #[cfg(not(target_os = "android"))]
        {
            self.gamepads.as_mut().is_some_and(Gamepads::refresh)
        }
        #[cfg(target_os = "android")]
        {
            false
        }
    }

    /// Number of currently attached hardware gamepads.
    pub fn pad_count(&self) -> usize {
        #[cfg(not(target_os = "android"))]
        {
            self.gamepads.as_ref().map_or(0, Gamepads::count)
        }
        #[cfg(target_os = "android")]
        {
            0
        }
    }

    /// Display names of attached hardware gamepads.
    pub fn pad_names(&self) -> Vec<String> {
        #[cfg(not(target_os = "android"))]
        {
            self.gamepads
                .as_ref()
                .map_or_else(Vec::new, Gamepads::names)
        }
        #[cfg(target_os = "android")]
        {
            Vec::new()
        }
    }

    /// Button bitmask for hardware gamepad `index` (0-based).
    pub fn pad_mask(&self, index: usize) -> u32 {
        #[cfg(not(target_os = "android"))]
        {
            self.gamepads.as_ref().map_or(0, |pads| pads.mask(index))
        }
        #[cfg(target_os = "android")]
        {
            crate::gui::android_pad::pad_mask(index)
        }
    }

    /// The first SDL button currently held on gamepad `index`, if any.
    pub fn pressed(&self, index: usize) -> Option<&'static str> {
        #[cfg(not(target_os = "android"))]
        {
            self.gamepads.as_ref().and_then(|pads| pads.pressed(index))
        }
        #[cfg(target_os = "android")]
        {
            let _ = index;
            None
        }
    }

    /// Apply a persisted button mapping to the gamepad layer.
    pub fn set_bindings(&mut self, pairs: &[(String, String)]) {
        #[cfg(not(target_os = "android"))]
        if let Some(gamepads) = &mut self.gamepads {
            gamepads.set_bindings(pairs);
        }
        #[cfg(target_os = "android")]
        let _ = pairs;
    }

    /// Number of input bytes SDL3 has yet to process in the audio stream.
    pub fn queued_audio_bytes(&self) -> usize {
        self.queued_audio_sample().unwrap_or(0)
    }

    fn queued_audio_sample(&self) -> Option<usize> {
        #[cfg(not(target_os = "android"))]
        {
            self.audio_stream
                .as_ref()
                .and_then(|stream| stream.queued_bytes().ok())
                .map(|bytes| bytes.max(0) as usize)
        }
        #[cfg(target_os = "android")]
        {
            None
        }
    }

    /// Host instrumentation: the pitch-fallback tempo, when engaged.
    fn fallback_tempo(&self) -> Option<f64> {
        #[cfg(not(target_os = "android"))]
        {
            self.fallback.tempo()
        }
        #[cfg(target_os = "android")]
        {
            None
        }
    }

    fn low_audio(&self) -> bool {
        #[cfg(not(target_os = "android"))]
        {
            let target = if self.priming_audio {
                AUDIO_START_BYTES
            } else {
                PCM_BYTES_PER_SECOND / 20
            };
            self.audio_stream.is_some() && self.queued_audio_bytes() < target
        }
        #[cfg(target_os = "android")]
        {
            false
        }
    }

    fn has_audio_reserve(&self) -> bool {
        #[cfg(not(target_os = "android"))]
        {
            self.queued_audio_bytes() >= AUDIO_START_BYTES
        }
        #[cfg(target_os = "android")]
        {
            false
        }
    }

    /// Clear buffered samples and pause playback until the startup reserve is ready.
    pub fn clear_audio(&mut self) {
        #[cfg(not(target_os = "android"))]
        {
            self.fallback.clear();
            if let Some(stream) = &self.audio_stream {
                self.priming_audio = stream.pause().is_ok();
                let _ = stream.clear();
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    fn set_audio_mode(&mut self, profile: Profile, speed: Speed, pitch_fallback: bool) {
        let mode = AudioMode {
            profile,
            speed,
            muted: self.muted,
            pitch_fallback: pitch_fallback && speed == Speed::Regular && !self.muted,
        };
        if let Some(previous) = self.mode {
            if previous != mode
                && (previous.pitch_fallback
                    || mode.pitch_fallback
                    || previous.muted != mode.muted
                    || previous.speed != mode.speed)
            {
                self.clear_audio();
            }
        }
        self.mode = Some(mode);
    }

    #[cfg(not(target_os = "android"))]
    fn pitch_fallback_enabled(&self) -> bool {
        self.mode.is_some_and(|mode| mode.pitch_fallback)
    }

    /// Route stereo frames to desktop playback. Returns the source frames accepted.
    pub fn push_audio(&mut self, samples: &[Stereo]) -> Result<usize, String> {
        if samples.is_empty() {
            return Ok(0);
        }
        stereo_to_interleaved_f32(
            samples,
            self.volume,
            self.muted,
            &mut self.audio_f32_scratch,
        );
        #[cfg(not(target_os = "android"))]
        {
            self.submit_audio(Instant::now(), samples.len())
        }
        #[cfg(target_os = "android")]
        Ok(0)
    }

    #[cfg(not(target_os = "android"))]
    fn submit_audio(&mut self, now: Instant, source_frames: usize) -> Result<usize, String> {
        let Some(stream) = &self.audio_stream else {
            return Ok(0);
        };
        let source = &self.audio_f32_scratch[..source_frames * 2];
        let fallback = self.pitch_fallback_enabled() && !self.priming_audio;
        let output = if fallback {
            let queued = self.queued_audio_bytes() / std::mem::size_of::<[f32; 2]>();
            if self.fallback.process(
                now,
                bytemuck::cast_slice(source),
                queued,
                &mut self.fallback_scratch,
            ) {
                bytemuck::cast_slice(&self.fallback_scratch)
            } else {
                source
            }
        } else {
            source
        };
        if !output.is_empty() {
            stream
                .put_data_f32(output)
                .map_err(|error| format!("SDL3 audio put_data_f32: {error}"))?;
        }
        // Prime with guest PCM before measuring the live queue.
        if self.priming_audio && self.queued_audio_bytes() >= AUDIO_START_BYTES {
            stream.resume().map_err(|error| error.to_string())?;
            self.priming_audio = false;
        }
        Ok(source_frames)
    }

    #[cfg(not(target_os = "android"))]
    fn service_audio(&mut self) {
        if self.fallback.buffered() {
            let _ = self.submit_audio(Instant::now(), 0);
        }
    }
}

/// Build a freshly configured clean-room `CoreMachine` and `Runner` adapter
/// matching the production FZ-1 board population.
pub fn new_runner(profile: Profile) -> Runner {
    // One construction for every front end: the GUI must run the machine the
    // batch verifier and the compatibility measurements ran, or a headless
    // frame proves nothing about the windowed path.
    Runner::new(profile)
}

/// Convert a woven RGB8 `retro3do_core` presentation frame into tightly packed
/// RGBA8 bytes in `out`. Returns `Some((width, height))` on valid dimensions.
pub fn rgb8_frame_to_rgba(frame: &CoreFrame<'_>, out: &mut Vec<u8>) -> Option<(usize, usize)> {
    rgb8_frame_to_upload(frame, false, out)
}

fn rgb8_frame_to_upload(
    frame: &CoreFrame<'_>,
    repeat_rows: bool,
    out: &mut Vec<u8>,
) -> Option<(usize, usize)> {
    let width = usize::from(frame.mode.width);
    let height = frame.height;
    if width == 0 || height == 0 || (repeat_rows && !height.is_multiple_of(2)) {
        return None;
    }
    let expected = width.checked_mul(height)?;
    if frame.pixels.len() != expected {
        return None;
    }
    let row_step = 1 + usize::from(repeat_rows);
    out.resize((expected / row_step).checked_mul(4)?, 0);
    let rgba = out.as_chunks_mut::<4>().0;
    if repeat_rows {
        for (dst, row) in rgba
            .chunks_exact_mut(width)
            .zip(frame.pixels.chunks_exact(width).step_by(2))
        {
            pack_rgb8(row, dst);
        }
    } else {
        pack_rgb8(frame.pixels, rgba);
    }
    Some((width, height))
}

fn pack_rgb8(pixels: &[[u8; 3]], rgba: &mut [[u8; 4]]) {
    for (dst, &[r, g, b]) in rgba.iter_mut().zip(pixels) {
        *dst = [r, g, b, 0xff];
    }
}

/// Translate the keyboard bitmask (pad 0) and any attached hardware gamepad
/// bitmasks (pads 1..`MAX_PADS`) into `retro3do_core::pbus::Report` values.
/// Which attached gamepad drives 3DO pad 1, and which drive the pads after
/// it. A controller plugged into the desktop is the player's controller:
/// it joins the keyboard on the first 3DO pad rather than starting at the
/// second, where a one-player game would never see it. `primary` names the
/// gamepad the player chose; out of range, the first one stands in.
pub fn pad_routing(count: usize, primary: usize) -> (Option<usize>, Vec<usize>) {
    if count == 0 {
        return (None, Vec::new());
    }
    let first = if primary < count { primary } else { 0 };
    let rest = (0..count).filter(|index| *index != first).collect();
    (Some(first), rest)
}

pub fn collect_pad_reports(keyboard_mask: u32, gamepad_masks: &[u32]) -> (Pad, Vec<Report>) {
    let pad0 = pad_from_mask(keyboard_mask);
    let max_extra = (MAX_PADS as usize).saturating_sub(1);
    let mut reports = Vec::with_capacity(2 + gamepad_masks.len().min(max_extra));
    for mask in std::iter::once(keyboard_mask).chain(gamepad_masks.iter().take(max_extra).copied())
    {
        let down = |button: PadButton| mask & button.mask() != 0;
        reports.push(
            retro3do_core::pbus::ControlPad {
                stick: pad_from_mask(mask).stick,
                a: down(PadButton::A),
                b: down(PadButton::B),
                c: down(PadButton::C),
                play: down(PadButton::Play),
                stop: down(PadButton::Stop),
                right_shift: down(PadButton::RightShift),
                left_shift: down(PadButton::LeftShift),
            }
            .report(),
        );
    }
    reports.push(Report::no_device());
    (pad0, reports)
}

/// How much of a drained block was sound rather than silence, and how loud
/// it got: the count of stereo frames with any signal in them, and the
/// loudest magnitude in thousandths of full scale.
///
/// Host instrumentation only. It never feeds the machine or the audio
/// stream, and exists because "samples produced" alone cannot tell a live
/// mix from a silent one - the state this tree was in while an
/// unimplemented input-FIFO status word made every voice skip its decode.
fn audio_levels(samples: &[[f64; 2]]) -> (u64, u16) {
    samples.iter().fold((0u64, 0u16), |(n, p), &[left, right]| {
        let loudest = left.abs().max(right.abs());
        (
            n + u64::from(left != 0.0 || right != 0.0),
            // Thousandths, so the instrumentation struct stays an integer
            // one and can keep deriving Eq.
            p.max((loudest.clamp(0.0, 1.0) * 1000.0) as u16),
        )
    })
}

/// Complete GUI application state: emulation runner/core, presentation
/// textures, SDL3 audio + gamepads, and view/control state.
pub struct State {
    pub runner: Runner,
    pub textures: PresentationTextures,
    pub io: Option<SoundAndPads>,
    pub view: View,
    pub rom: Option<PathBuf>,
    pub disc: Option<PathBuf>,
    pub disc_paths: Vec<PathBuf>,
    /// Whole-disc decode running off the UI thread; the machine boots when
    /// the memory-resident image arrives. Without this the minute-long CHD
    /// decode froze the window inside `power_on`.
    pub pending_boot: Option<std::sync::mpsc::Receiver<Result<Disc, String>>>,
    pub running: bool,
    pub profile: Profile,
    pub speed: Speed,
    pub scale: usize,
    pub sharpen: f32,
    pub(crate) crisp: bool,
    pub keyboard_mask: u32,
    pub audio_scratch: Vec<Stereo>,
    pub status: String,
    pub deadline: Instant,
    pub saves_dir: PathBuf,
    pub nvram_last_saved: Instant,
    saved_nvram: Option<(PathBuf, Vec<u8>)>,
    pub tray_opened_at: Option<Instant>,
    /// Per-chip debug window state and host instrumentation counters.
    pub debug: DebugWindow,
    presentation_rate: PresentationRate,
    overdrive_pacer: OverdrivePacer,
    /// Fields the worker has finished and the display has yet to show.
    pub(crate) field_queue: std::collections::VecDeque<crate::gui::playing_pipeline::FieldCopy>,
    /// The guest field mark of the picture now on show.
    shown_mark: u64,
    /// RETRO3DO_PACE_LOG: (window start, guest cycles then, worker time, fields shown).
    pace: Option<(Instant, u64, Duration, u32)>,
    /// The frames the title itself draws, as distinct from the 60 fields
    /// the video output scans: last picture, window start, count, rate.
    game_pictures: PictureChanges,
    game_since: Instant,
    game_fps: Option<f64>,
    framegen: FrameGen,
}

/// An empty, formatted 32 KiB save memory: the image the console's
/// operating system itself wrote when BattleSport was booted on a zeroed
/// store in this emulator. No saves are in it.
const BLANK_NVRAM: &[u8] = include_bytes!("../blank-nvram.bin");

impl State {
    /// Construct initial GUI state without requiring an active display or GPU.
    pub fn new(wgpu: Option<&egui_wgpu::RenderState>, io: Option<SoundAndPads>) -> Self {
        let profile = Profile::Original;
        let now = Instant::now();
        Self {
            runner: new_runner(profile),
            textures: PresentationTextures::new(wgpu),
            io,
            view: View::Machine,
            rom: None,
            disc: None,
            disc_paths: Vec::new(),
            pending_boot: None,
            running: false,
            profile,
            speed: Speed::Regular,
            scale: 2,
            sharpen: 0.0,
            crisp: true,
            keyboard_mask: 0,
            audio_scratch: Vec::new(),
            status: "Select a BIOS ROM (and optional disc), then Power On".into(),
            deadline: now,
            saves_dir: default_saves_dir(),
            nvram_last_saved: now,
            saved_nvram: None,
            tray_opened_at: None,
            debug: DebugWindow::default(),
            presentation_rate: PresentationRate::default(),
            overdrive_pacer: OverdrivePacer::default(),
            field_queue: std::collections::VecDeque::new(),
            shown_mark: 0,
            pace: std::env::var_os("RETRO3DO_PACE_LOG").map(|_| (now, 0, Duration::ZERO, 0)),
            game_pictures: PictureChanges::default(),
            game_since: now,
            game_fps: None,
            framegen: FrameGen::default(),
        }
    }

    /// Directory where persisted console saves are stored.
    pub fn saves_dir(&self) -> &Path {
        &self.saves_dir
    }

    /// Host-side save identity of the software in the machine: the first
    /// disc's file stem, so each game keeps its own battery-backed store.
    /// Multi-disc sets share the game's store, as they shared the console's
    /// one NVRAM. A bare BIOS boot has no software identity and falls back
    /// to the console's own store.
    pub fn nvram_key(&self) -> String {
        let disc = self
            .disc_paths
            .first()
            .or(self.disc.as_ref())
            .or_else(|| self.runner.disc.as_ref().and(self.disc_paths.first()));
        let stem = disc
            .and_then(|path| path.file_stem())
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "console".to_string());
        stem.chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '(' | ')' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>()
            .trim()
            .to_string()
    }

    /// Full path to the persisted battery-backed NVRAM image
    /// (`<saves_dir>/<game>/nvram.bin`).
    pub fn nvram_path(&self) -> PathBuf {
        self.saves_dir.join(self.nvram_key()).join("nvram.bin")
    }

    /// Persist the current 32 KiB battery-backed NVRAM image to the store
    /// the running machine was powered on with. The drive may already hold
    /// the next game by the time the old machine is saved, so the path is
    /// the one fixed at power on, never worked out again from the disc.
    pub fn save_nvram(&mut self) -> Result<(), String> {
        let path = self
            .saved_nvram
            .as_ref()
            .map_or_else(|| self.nvram_path(), |(path, _)| path.clone());
        crate::battery::persist(&self.runner.machine, &path)?;
        self.saved_nvram = Some((path, self.runner.machine.nvram().to_vec()));
        self.nvram_last_saved = Instant::now();
        Ok(())
    }

    /// Restore battery-backed NVRAM from `<saves_dir>/nvram.bin` if present.
    /// Returns `Ok(true)` if an image was loaded, or `Ok(false)` if no file exists yet.
    pub fn restore_nvram(&mut self) -> Result<bool, String> {
        let path = self.nvram_path();
        Ok(crate::battery::restore(&mut self.runner.machine, &path)? != 0)
    }

    /// Periodically persist NVRAM every [`NVRAM_SAVE_INTERVAL`] (2 seconds) while running.
    /// Returns `Ok(true)` if a periodic save was performed.
    pub fn poll_nvram_autosave(&mut self, now: Instant) -> Result<bool, String> {
        if !self.running
            || now.saturating_duration_since(self.nvram_last_saved) < NVRAM_SAVE_INTERVAL
        {
            return Ok(false);
        }
        // The library may be on a network share. A movie with unchanged
        // battery RAM needs no filesystem traffic on the playback thread.
        if self
            .saved_nvram
            .as_ref()
            .is_some_and(|(_, saved)| saved.as_slice() == self.runner.machine.nvram())
        {
            self.nvram_last_saved = now;
            return Ok(false);
        }
        self.save_nvram()?;
        self.nvram_last_saved = now;
        Ok(true)
    }

    /// Active playlist entries and the zero-based index of the mounted disc.
    pub fn disc_queue(&self) -> (&[PathBuf], Option<usize>) {
        self.runner.disc.as_ref().map_or((&[], None), |playlist| {
            (playlist.discs(), playlist.mounted())
        })
    }

    /// Swap the mounted disc to `index` in the active [`crate::playlist::Playlist`].
    /// Persists NVRAM before replacing the medium, closes the tray, and notifies
    /// the expansion bus of media availability.
    pub fn swap_disc(&mut self, index: usize) -> Result<bool, String> {
        let count = self.disc_queue().0.len();
        if count == 0 || index >= count {
            return Ok(false);
        }
        if self.running {
            let _ = self.save_nvram();
        }
        let swapped = self.runner.mount_disc(index)?;
        if swapped {
            self.tray_opened_at = None;
            self.status = format!("Disc {} of {} inserted", index + 1, count);
        }
        Ok(swapped)
    }

    /// Rotate to the next disc in a multi-disc playlist (wrapping around to disc 0).
    /// Returns `Ok(false)` when fewer than two discs are queued.
    pub fn swap_next_disc(&mut self) -> Result<bool, String> {
        let (discs, mounted) = self.disc_queue();
        if discs.len() < 2 {
            return Ok(false);
        }
        let next = mounted.map_or(0, |idx| (idx + 1) % discs.len());
        self.swap_disc(next)
    }

    /// Inspect drive tray state and auto-swap to the next disc if software leaves
    /// the tray open for more than [`TRAY_AUTO_SWAP_DELAY`] (1.5 seconds).
    pub fn poll_disc_request(&mut self) -> Result<bool, String> {
        self.poll_disc_request_at(Instant::now())
    }

    /// Deterministic clock seam for [`Self::poll_disc_request`].
    pub fn poll_disc_request_at(&mut self, now: Instant) -> Result<bool, String> {
        if !self.running {
            self.tray_opened_at = None;
            return Ok(false);
        }
        if !self.runner.machine.drive().tray_open() {
            self.tray_opened_at = None;
            return Ok(false);
        }
        let opened_at = *self.tray_opened_at.get_or_insert(now);
        if now.saturating_duration_since(opened_at) > TRAY_AUTO_SWAP_DELAY
            && self.disc_queue().0.len() > 1
        {
            return self.swap_next_disc();
        }
        Ok(false)
    }

    /// Render the floating disc-swap strip overlay when a multi-disc playlist is loaded.
    /// Returns `true` if the overlay was displayed.
    pub fn disc_swap_strip(&mut self, ctx: &egui::Context) -> bool {
        let (discs, mounted) = self.disc_queue();
        if discs.len() <= 1 {
            return false;
        }
        let labels: Vec<(usize, String, String)> = discs
            .iter()
            .enumerate()
            .map(|(idx, path)| {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("disc")
                    .to_string();
                (idx, format!("Disc {}", idx + 1), name)
            })
            .collect();
        let tray_open = self.tray_opened_at.is_some();
        let mut swap_target: Option<usize> = None;
        let mut swap_next = false;

        egui::Area::new(egui::Id::new("disc_swap_strip"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -34.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Disc:");
                        for (idx, label, tooltip) in &labels {
                            let selected = mounted == Some(*idx);
                            let response =
                                ui.selectable_label(selected, label).on_hover_text(tooltip);
                            if response.clicked() && !selected {
                                swap_target = Some(*idx);
                            }
                        }
                        if ui.button("Next Disc").clicked() {
                            swap_next = true;
                        }
                        if tray_open {
                            ui.separator();
                            ui.label("Tray open — swapping…");
                        }
                    });
                });
            });

        if let Some(idx) = swap_target {
            let _ = self.swap_disc(idx);
        } else if swap_next {
            let _ = self.swap_next_disc();
        }
        true
    }

    /// Borrow the underlying clean-room `CoreMachine`.
    pub fn machine(&self) -> &CoreMachine {
        &self.runner.machine
    }

    /// Mutably borrow the underlying clean-room `CoreMachine`.
    pub fn machine_mut(&mut self) -> &mut CoreMachine {
        &mut self.runner.machine
    }

    /// Power on the emulated console using the selected BIOS ROM file (and
    /// optional disc image).
    pub fn power_on(&mut self) -> Result<(), String> {
        let Some(rom_path) = self.rom.clone() else {
            // The iOS app carries the project's own boot ROM, so a person
            // with no BIOS file of their own can still start a disc.
            #[cfg(target_os = "ios")]
            return self.power_on_bundled_rom();
            #[cfg(not(target_os = "ios"))]
            {
                let err = "no BIOS ROM selected".to_string();
                self.running = false;
                self.status = err.clone();
                return Err(err);
            }
        };
        let mut rom_bytes = Vec::new();
        File::open(&rom_path)
            .and_then(|file| {
                file.take(u64::from(ROM_SIZE) + 1)
                    .read_to_end(&mut rom_bytes)
            })
            .map_err(|error| {
                let msg = format!("read ROM {}: {error}", rom_path.display());
                self.running = false;
                self.status = msg.clone();
                msg
            })?;
        let disc = self.open_selected_disc()?;
        self.power_on_bytes(&rom_bytes, disc)
    }

    /// Open the disc (or disc set) the shelf selected, if any.
    fn open_selected_disc(&mut self) -> Result<Option<Disc>, String> {
        let disc = if !self.disc_paths.is_empty() {
            Some(Disc::from_discs(self.disc_paths.clone()).map_err(|error| {
                let msg = format!("open disc set: {error}");
                self.running = false;
                self.status = msg.clone();
                msg
            })?)
        } else {
            match self.disc.clone() {
                Some(disc_path) => Some(Disc::open(&disc_path).map_err(|error| {
                    let msg = format!("open disc {}: {error}", disc_path.display());
                    self.running = false;
                    self.status = msg.clone();
                    msg
                })?),
                None => None,
            }
        };
        Ok(disc)
    }

    /// `power_on` with the project's boot ROM, for the iOS app, where no
    /// BIOS file need be supplied.
    #[cfg(target_os = "ios")]
    fn power_on_bundled_rom(&mut self) -> Result<(), String> {
        let disc = self.open_selected_disc()?;
        self.power_on_bytes(retro3do_core::rom::IMAGE, disc)
    }

    /// Power on with a disc the caller already opened. The whole-disc decode
    /// is the expensive half of booting; doing it off the UI thread keeps the
    /// window alive, and this finishes the cheap half when it arrives.
    pub fn power_on_with_opened_disc(&mut self, disc: Disc) -> Result<(), String> {
        let Some(rom_path) = self.rom.clone() else {
            // The iOS app carries the project's own boot ROM, so a person
            // with no BIOS file of their own can still start a disc.
            #[cfg(target_os = "ios")]
            return self.power_on_bytes(retro3do_core::rom::IMAGE, Some(disc));
            #[cfg(not(target_os = "ios"))]
            {
                let err = "no BIOS ROM selected".to_string();
                self.running = false;
                self.status = err.clone();
                return Err(err);
            }
        };
        let mut rom_bytes = Vec::new();
        File::open(&rom_path)
            .and_then(|file| {
                file.take(u64::from(ROM_SIZE) + 1)
                    .read_to_end(&mut rom_bytes)
            })
            .map_err(|error| {
                let msg = format!("read ROM {}: {error}", rom_path.display());
                self.running = false;
                self.status = msg.clone();
                msg
            })?;
        self.power_on_bytes(&rom_bytes, Some(disc))
    }

    /// Power on the emulated console from an in-memory BIOS ROM image (and
    /// optional disc). Resets the machine and enters the running state.
    pub fn power_on_bytes(&mut self, rom: &[u8], disc: Option<Disc>) -> Result<(), String> {
        if !(4..=ROM_SIZE as usize).contains(&rom.len()) {
            let err = "ROM image must contain at least four bytes and fit its aperture".to_string();
            self.running = false;
            self.textures.picture_live = false;
            self.status = err.clone();
            return Err(err);
        }

        if self.running {
            let _ = self.save_nvram();
        }

        let mut runner = new_runner(self.profile);
        let _ = runner.machine.set_internal_scale(self.scale.max(1));
        let path = self.nvram_path();
        // A store that is missing or all zeros is unformatted, which no
        // console in use ever had: a title that does not format it itself
        // (Alone in the Dark) then reports room for no saves. Start from
        // the empty file system the console's own operating system writes.
        self.saved_nvram = std::fs::read(&path)
            .ok()
            .filter(|bytes| bytes.iter().any(|&byte| byte != 0))
            .or_else(|| Some(BLANK_NVRAM.to_vec()))
            .map(|bytes| {
                runner.machine.restore_nvram(&bytes);
                (path, bytes)
            });
        let boot_result = match disc {
            Some(disc) => runner.boot(rom, disc, self.profile),
            None => runner
                .machine
                .load_rom(rom)
                .map_err(|e| e.to_string())
                .map(|()| {
                    runner.machine.reset();
                }),
        };

        match boot_result {
            Ok(()) => {
                self.runner = runner;
                self.textures.picture_live = false;
                if let Some(io) = &mut self.io {
                    io.clear_audio();
                }
                self.running = true;
                self.view = View::Playing;
                let now = Instant::now();
                self.deadline = now;
                self.nvram_last_saved = now;
                self.tray_opened_at = None;
                self.status = "running".into();
                Ok(())
            }
            Err(error) => {
                self.running = false;
                self.textures.picture_live = false;
                self.status = error.clone();
                Err(error)
            }
        }
    }

    /// Stop machine execution, persist NVRAM, clear live video/audio buffers,
    /// and return to the launcher view.
    pub fn power_off(&mut self) {
        if self.running {
            let _ = self.save_nvram();
        }
        self.running = false;
        self.tray_opened_at = None;
        self.textures.picture_live = false;
        self.audio_scratch.clear();
        if let Some(io) = &mut self.io {
            io.clear_audio();
        }
        self.runner = new_runner(self.profile);
        if self.view == View::Playing {
            self.view = View::Machine;
        }
        self.status = "powered off".into();
    }

    /// Maximum quanta run in one repaint. A quantum is ~10 ms of machine time,
    /// so eight bounds a UI stall at ~80 ms when the host wakes from suspend.
    pub const MAX_CATCHUP_QUANTA: usize = 8;

    /// Advance the machine by one bounded quantum at a supplied host time.
    /// Returns `Ok(true)` if a complete video frame was produced.
    pub fn step_machine_at(&mut self, now: Instant) -> Result<bool, String> {
        if !self.running {
            return Ok(false);
        }
        self.runner.machine.set_profile(self.profile);
        self.runner.machine.set_crisp_presentation(self.crisp);
        self.runner
            .machine
            .set_cel_trace(self.profile.may_scale_output());
        #[cfg(not(target_os = "android"))]
        let old_mark = self.runner.machine.presentation_frames();
        let report = self.runner.advance();
        let completed = self.finish_step_at(now, old_mark, report)?;
        if completed {
            if let Some(picture) = self.runner.machine.presentation_picture() {
                self.game_pictures.observe(picture.pixels);
            }
        }
        Ok(completed)
    }

    /// Apply the outcome of one emulation quantum, however it was run: on
    /// this thread in `step_machine_at`, or on the playing worker whose
    /// runner hand-off `finish_step_at` completes.
    fn finish_step_at(
        &mut self,
        now: Instant,
        mark_before: u64,
        report: Result<crate::shell::Advance, String>,
    ) -> Result<bool, String> {
        match report {
            Ok(report) => {
                #[cfg(not(target_os = "android"))]
                if self.runner.machine.presentation_frames() < mark_before {
                    if let Some(io) = self.io.as_mut().filter(|io| io.pitch_fallback_enabled()) {
                        io.clear_audio();
                    }
                }
                self.deadline += Duration::from_secs_f64(report.cycles as f64 / 12_500_000.0);
                if self.speed == Speed::Faster {
                    self.deadline = now;
                }
                // The span trace is field-shaped: it becomes presentation
                // evidence exactly when the field it drew completes. Taking
                // it at any other time mixes the live field into the last
                // completed one, which is the visible ghosting. The worker
                // breaks at the first frame boundary, so at this point the
                // trace holds one field's spans — no more, no less.
                if report.frame_complete {
                    if let Some(trace) = self.runner.machine.take_cel_trace() {
                        gpu_cels::shade_spans(&trace, 1.0, 1.0, &mut self.textures.span_verts);
                        if trace.spans.is_empty() {
                            self.textures.span_verts.clear();
                        }
                    }
                }
                Ok(report.frame_complete)
            }
            Err(error) => {
                self.running = false;
                self.status = error.clone();
                Err(error)
            }
        }
    }

    /// Advance the machine by one bounded quantum when powered on.
    /// Returns `Ok(true)` if a complete video frame was produced.
    pub fn step_machine(&mut self) -> Result<bool, String> {
        self.step_machine_at(Instant::now())
    }

    /// Repay real-time deadline debt in bounded quanta. One quantum per repaint
    /// caps emulation at `repaint_rate * 10 ms` of machine time per second —
    /// 0.6x at 60 Hz, 0.3x at 30 Hz — which is the visible slow-motion fault.
    /// Regular speed can deliver a completed field when audio has a full reserve
    /// or the current repaint has spent its host catch-up budget.
    /// Faster runs a bounded burst every repaint. Returns true if a frame completed.
    pub fn catch_up_at(&mut self, now: Instant) -> Result<bool, String> {
        self.catch_up_with_sample(now, None, false)
    }

    fn catch_up_with_sample(
        &mut self,
        now: Instant,
        mut sample: Option<&mut RepaintSample>,
        display_each_field: bool,
    ) -> Result<bool, String> {
        if !self.running {
            return Ok(false);
        }
        if self.speed == Speed::Faster {
            let mut completed = false;
            for _ in 0..Self::MAX_CATCHUP_QUANTA {
                completed |= self.step_machine_at(now)?;
                let _ = self.drain_audio();
            }
            return Ok(completed);
        }
        let started = Instant::now();
        let result = self.catch_up_regular_at(
            now,
            || started.elapsed(),
            sample.as_deref_mut(),
            display_each_field,
        );
        if let Some(sample) = sample {
            sample.catch_up = started.elapsed();
            sample.guest_after = self.runner.machine.cycles();
        }
        result
    }

    fn catch_up_regular_at(
        &mut self,
        now: Instant,
        elapsed: impl Fn() -> Duration,
        mut sample: Option<&mut RepaintSample>,
        display_each_field: bool,
    ) -> Result<bool, String> {
        self.rebase_after_pause(now);
        let mut completed = false;
        let mut steps = 0;
        let mut refilled = false;
        let host_budget = match self.profile {
            Profile::Original => ORIGINAL_CATCH_UP_BUDGET,
            Profile::Optimised => FIELD_INTERVAL,
        };
        let exit = loop {
            if now < self.deadline {
                break CatchUpExit::Deadline;
            }
            if steps == Self::MAX_CATCHUP_QUANTA {
                break CatchUpExit::QuantumLimit;
            }
            let result = self.step_machine_at(now);
            steps += 1;
            if let Some(sample) = &mut sample {
                sample.observe_publication(self.runner.machine.presentation_frames());
            }
            completed |= result.inspect_err(|_| {
                if let Some(sample) = &mut sample {
                    sample.exit = CatchUpExit::MachineError;
                    sample.quanta = steps;
                }
            })?;
            let pushed = self.drain_audio().unwrap_or(0);
            let low_audio = pushed > 0 && self.io.as_ref().is_some_and(SoundAndPads::low_audio);
            if low_audio && !refilled && self.deadline > now {
                // The device clock consumed the reserve. Allow at most one
                // extra quantum per repaint to rebuild it with guest PCM.
                self.deadline = now;
                refilled = true;
            }
            // Once a field is available, bound how long deadline debt can keep
            // it from the display, even when audio has yet to refill.
            if completed {
                if display_each_field {
                    break CatchUpExit::FieldReady;
                }
                if !low_audio {
                    if now.saturating_duration_since(self.deadline) < FIELD_INTERVAL {
                        break CatchUpExit::FieldReady;
                    }
                    if self
                        .io
                        .as_ref()
                        .is_some_and(SoundAndPads::has_audio_reserve)
                    {
                        break CatchUpExit::AudioReserve;
                    }
                }
                if elapsed() >= host_budget {
                    break CatchUpExit::HostBudget;
                }
            }
        };
        if let Some(sample) = sample {
            sample.exit = exit;
            sample.quanta = steps;
        }
        #[cfg(not(target_os = "android"))]
        if let Some(io) = &mut self.io {
            io.service_audio();
        }
        Ok(completed)
    }

    fn rebase_after_pause(&mut self, now: Instant) {
        // A long suspend is not debt to repay.
        if now.saturating_duration_since(self.deadline) > Duration::from_millis(250) {
            self.deadline = now;
        }
    }

    /// Poll `machine.presentation_picture()`, convert the woven RGB8 frame to
    /// RGBA8, upload it to `GpuScaler` (or the egui texture fallback), and mark
    /// `textures.picture_live = true`.
    pub fn poll_frame(
        &mut self,
        ctx: &egui::Context,
        wgpu: Option<&egui_wgpu::RenderState>,
    ) -> bool {
        self.poll_frame_for_display(ctx, wgpu, None)
    }

    fn poll_frame_for_display(
        &mut self,
        ctx: &egui::Context,
        wgpu: Option<&egui_wgpu::RenderState>,
        display_points: Option<egui::Vec2>,
    ) -> bool {
        if std::env::var_os("RETRO3DO_SPAN_LOG").is_some() && !self.textures.span_verts.is_empty() {
            eprintln!("verts-live {}", self.textures.span_verts.len());
        }
        // Host instrumentation: a newly completed machine frame is either
        // uploaded (presented) or refused below; counting is host-only.
        // A field the worker banked is shown from its copy; without one the
        // machine's own latest picture is, as before the worker ran ahead.
        let queued = self.field_queue.pop_front();
        let frame_mark = queued.as_ref().map_or_else(
            || self.runner.machine.presentation_frames(),
            |field| field.mark,
        );
        let is_new_frame = frame_mark != self.debug.frame_mark;
        let (frame, native_rows) = match &queued {
            Some(field) => (
                CoreFrame {
                    mode: field.mode,
                    height: field.height,
                    pixels: &field.pixels,
                },
                field.repeats_rows,
            ),
            None => {
                let Some(frame) = self.runner.machine.presentation_picture() else {
                    return false;
                };
                (
                    frame,
                    self.runner.machine.presentation_repeats_native_rows(),
                )
            }
        };
        self.shown_mark = frame_mark;
        let crisp = self.crisp;
        let repeat_rows = crisp
            && self.textures.vulkan_upload
            && wgpu.is_some()
            && self.textures.scaler.is_some()
            && native_rows;
        let Some((width, height)) =
            rgb8_frame_to_upload(&frame, repeat_rows, &mut self.textures.rgba_scratch)
        else {
            if is_new_frame {
                self.debug.host.frames_refused += 1;
                self.debug.frame_mark = frame_mark;
            }
            return false;
        };
        if is_new_frame {
            self.debug.host.frames_uploaded += 1;
            self.debug.frame_mark = frame_mark;
            self.presentation_rate.pictures.observe(frame.pixels);
        }

        let sharpen = self.sharpen;
        // Split the presentation state into disjoint field borrows: the
        // scaler, the span renderer/vertices and the upload scratch all live
        // in `textures` but are used through independent references below.
        let textures = &mut self.textures;
        let PresentationTextures {
            scaler,
            span_renderer,
            span_verts,
            rgba_scratch,
            gpu_texture,
            frame_size,
            picture_live,
            ..
        } = textures;
        if let (Some(rs), Some(scaler)) = (wgpu, scaler.as_mut()) {
            let [out_w, out_h] = if let Some(area) = display_points {
                display_target(
                    area,
                    ctx.pixels_per_point(),
                    rs.device.limits().max_texture_dimension_2d,
                )
            } else {
                [width as u32, height as u32]
            };
            let upload_height = if repeat_rows { height / 2 } else { height };
            let spans = span_renderer
                .as_ref()
                .filter(|_| !span_verts.is_empty())
                .map(|r| (r, span_verts.as_slice()));
            if let Some(tex_id) = scaler.present(
                rs,
                rgba_scratch,
                width as u32,
                upload_height as u32,
                out_w,
                out_h,
                crisp,
                sharpen,
                spans,
            ) {
                *gpu_texture = Some(tex_id);
                *frame_size = [out_w as usize, out_h as usize];
                *picture_live = true;
                return true;
            }
        }

        if repeat_rows {
            rgb8_frame_to_rgba(&frame, &mut self.textures.rgba_scratch);
        }
        let image =
            ColorImage::from_rgba_unmultiplied([width, height], &self.textures.rgba_scratch);
        let options = if crisp {
            TextureOptions::NEAREST
        } else {
            TextureOptions::LINEAR
        };
        match &mut self.textures.fallback_texture {
            Some(handle) => handle.set(image, options),
            None => {
                self.textures.fallback_texture =
                    Some(ctx.load_texture("retro3do-screen", image, options));
            }
        }
        self.textures.gpu_texture = None;
        self.textures.frame_size = [width, height];
        self.textures.picture_live = true;
        true
    }

    /// Read `keyboard_mask` and `SoundAndPads` masks, translate them into
    /// `retro3do_core::pbus::Pad` reports, and apply them to MADAM's
    /// player-bus wire. Returns the number of pad reports loaded.
    pub fn push_pads(&mut self, primary: usize) -> Result<usize, &'static str> {
        let mut gamepad_masks = Vec::new();
        #[allow(unused_mut)]
        let mut pad0_mask = self.keyboard_mask;
        if let Some(io) = &mut self.io {
            io.refresh_pads();
            #[cfg(target_os = "android")]
            {
                pad0_mask |= io.pad_mask(0);
            }
            #[cfg(not(target_os = "android"))]
            {
                let count = io.pad_count().min(MAX_PADS as usize);
                let (first, rest) = pad_routing(count, primary);
                if let Some(index) = first {
                    pad0_mask |= io.pad_mask(index);
                }
                for index in rest {
                    gamepad_masks.push(io.pad_mask(index));
                }
            }
        }
        self.apply_pad_masks(pad0_mask, &gamepad_masks)
    }

    /// Translate explicit keyboard + gamepad masks into `pbus::Pad` reports
    /// and load them onto MADAM's player-bus wire.
    pub fn apply_pad_masks(
        &mut self,
        keyboard_mask: u32,
        gamepad_masks: &[u32],
    ) -> Result<usize, &'static str> {
        let (pad0, reports) = collect_pad_reports(keyboard_mask, gamepad_masks);
        self.runner.pad = pad0;
        self.runner.machine.load_pad_reports(&reports)?;
        Ok(reports.len() - 1) // The final byte is the end marker, not a controller.
    }

    /// Drain available stereo audio samples from `runner` into the SDL3 audio
    /// stream buffer. Returns the number of stereo frames pushed.
    pub fn drain_audio(&mut self) -> Result<usize, String> {
        self.audio_scratch.clear();
        self.runner.drain_audio(&mut self.audio_scratch);
        if self.audio_scratch.is_empty() {
            return Ok(0);
        }
        let pushed = match &mut self.io {
            Some(io) => io.push_audio(&self.audio_scratch)?,
            None => 0,
        };
        // Host instrumentation only; never feeds machine or audio behaviour.
        let (nonzero, peak) =
            audio_levels(&self.audio_scratch[..pushed.min(self.audio_scratch.len())]);
        self.debug.host.audio_nonzero += nonzero;
        self.debug.host.audio_peak = self.debug.host.audio_peak.max(peak);
        self.debug.host.audio_samples += pushed as u64;
        self.debug.host.audio_rejected += (self.audio_scratch.len() - pushed) as u64;
        self.audio_scratch.clear();
        Ok(pushed)
    }

    /// Push an explicit stereo sample slice into the SDL3 audio stream buffer.
    pub fn push_audio_buffer(&mut self, samples: &[Stereo]) -> Result<usize, String> {
        match &mut self.io {
            Some(io) => io.push_audio(samples),
            None => Ok(0),
        }
    }
}

/// Top-level `eframe::App` wiring `State` into egui.
pub struct GuiApp {
    pub state: State,
    pub cfg: Config,
    pub games: Vec<Game>,
    pub bioses: Vec<String>,
    pub media_count: usize,
    pub docs_count: usize,
    pub selected: Option<usize>,
    pub bios_choice: Option<String>,
    pub script: Vec<(f32, String)>,
    pub shots: VecDeque<String>,
    pub script_pad: u32,
    pub launched: Instant,
    pub setup_step: usize,
    pub setup_library: String,
    pub picker: Option<PathBuf>,
    pub picker_step: usize,
    pub settings_back: View,
    pub settings_tab: SettingsTab,
    pub rebind: Option<usize>,
    pub settings_scroll: Option<f32>,
    pub set_library: Option<String>,
    /// Where `launcher.conf` is written. Defaults to the real config path;
    /// tests redirect this to a scratch directory so a test run can never
    /// again leave the operator's library pointing at a deleted fixture.
    pub settings_path: PathBuf,
    pub texdir_edit: String,
    pub wiki_page: usize,
    /// Which built-in wiki is open: the clean-room one or the 3DO one.
    pub wiki_book: usize,
    /// Whether the illustrated disc lid is open.
    pub lid_open: bool,
    /// The console: its scene, its drawer and the artwork on its way to the
    /// GPU.
    pub machine: machine::MachineState,
    /// Cached front-cover textures for the visual launcher grid, keyed by game path.
    pub cover_cache: HashMap<PathBuf, egui::TextureHandle>,
    /// Drawn spines for the shelf, uploaded once each.
    pub spine_cache: HashMap<PathBuf, egui::TextureHandle>,
    /// Whether titles that have been put away are on show.
    pub show_hidden: bool,
    /// When true, show the compact text list instead of the cover-art grid.
    pub launcher_list_view: bool,
    /// Fingers on the on-screen pad (iOS, or `RETRO3DO_TOUCH_PAD` anywhere).
    pub(crate) touch_pad: touch_pad::TouchPad,
    repaint_census: Option<RepaintCensus>,
    playing_pipeline: Option<PlayingPipeline>,
    display_each_field: bool,
}

impl GuiApp {
    /// Build the launcher from remembered configuration. No window or GPU is
    /// required: headless tests can construct this with `None`.
    pub fn new(cc: Option<&eframe::CreationContext<'_>>, cfg: Config) -> Self {
        let wgpu = cc.and_then(|context| context.wgpu_render_state.as_ref());
        Self::with_state(cfg, State::new(wgpu, SoundAndPads::init()))
    }

    fn with_state(mut cfg: Config, mut state: State) -> Self {
        state.saves_dir = cfg.saves_dir.clone();
        let games = config::library_games(&cfg);
        let bioses = config::scan_bios(&cfg);
        let media_count = config::scan_media(&cfg).len();
        let docs_count = config::scan_docs(&cfg).len();
        let bios_choice = cfg
            .bios_choice
            .clone()
            .filter(|name| bioses.contains(name))
            .or_else(|| config::default_bios_choice(&bioses));
        cfg.bios_choice = bios_choice.clone();
        if let Some(name) = &bios_choice {
            state.rom = config::bios_candidates(cfg.library_root())
                .into_iter()
                .find(|path| &config::file_stem(path) == name);
        }
        let selected = cfg.play.or(cfg.boot).filter(|index| *index < games.len());
        let script = std::env::var("RETRO3DO_SCRIPT")
            .map(|text| crate::gui::script::parse_script(&text))
            .unwrap_or_default();
        let mut app = Self {
            state,
            cfg,
            games,
            bioses,
            media_count,
            docs_count,
            selected,
            bios_choice,
            script,
            shots: VecDeque::new(),
            script_pad: 0,
            launched: Instant::now(),
            setup_step: 0,
            setup_library: String::new(),
            picker: None,
            picker_step: 0,
            settings_back: View::Machine,
            settings_tab: SettingsTab::default(),
            rebind: None,
            settings_scroll: None,
            set_library: None,
            settings_path: config::settings_path(),
            texdir_edit: String::new(),
            wiki_page: 0,
            wiki_book: 0,
            lid_open: false,
            machine: machine::MachineState::new(),
            cover_cache: HashMap::new(),
            spine_cache: HashMap::new(),
            show_hidden: false,
            repaint_census: RepaintCensus::from_env(),
            playing_pipeline: PlayingPipeline::spawn_always(),
            display_each_field: true,
            launcher_list_view: false,
            touch_pad: touch_pad::TouchPad::default(),
        };
        app.setup_library = app
            .cfg
            .library_dir
            .as_ref()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        app.apply_video_settings();
        if let Some(io) = &mut app.state.io {
            io.set_bindings(&app.cfg.pad_bind);
        }
        if app.cfg.library_missing() {
            app.cfg.configured = false;
            // Start at the folder step so the picker is immediately available.
            app.setup_step = 1;
            app.state.status = format!(
                "the library folder {} is gone — pick it again",
                app.cfg
                    .library_dir
                    .as_ref()
                    .map_or_else(|| "?".to_string(), |dir| dir.display().to_string())
            );
        }
        // On iOS the bundled boot ROM stands in for a missing BIOS file.
        let needs_bios = cfg!(not(target_os = "ios")) && app.bioses.is_empty();
        if !app.cfg.configured || needs_bios {
            app.state.view = View::Setup;
        }
        if let Some(index) = app.cfg.play {
            if index < app.games.len() {
                app.launch_game(index, true);
            }
        } else if let Some(index) = app.cfg.boot {
            if index < app.games.len() {
                app.launch_game(index, false);
            }
        }
        app
    }

    /// Power on the machine with the configured BIOS ROM and optional disc.
    pub fn power_on(&mut self) -> Result<(), String> {
        self.state.power_on()
    }

    /// Power on the built-in demonstration ROM. It needs no BIOS file and no
    /// disc: the demo is part of the app on every platform.
    pub fn power_on_demo(&mut self) -> Result<(), String> {
        self.state.power_on_bytes(retro3do_core::rom::DEMO, None)
    }

    /// Power off the machine and stop execution.
    pub fn power_off(&mut self) {
        self.state.power_off();
    }

    /// Full path to the persisted NVRAM file (`<saves_dir>/nvram.bin`).
    pub fn nvram_path(&self) -> PathBuf {
        self.state.nvram_path()
    }

    /// Persist battery-backed NVRAM to disk.
    pub fn save_nvram(&mut self) -> Result<(), String> {
        self.state.save_nvram()
    }

    /// Restore battery-backed NVRAM from disk if present.
    pub fn restore_nvram(&mut self) -> Result<bool, String> {
        self.state.restore_nvram()
    }

    /// Active playlist entries and currently mounted disc index.
    pub fn disc_queue(&self) -> (&[PathBuf], Option<usize>) {
        self.state.disc_queue()
    }

    /// Swap to a specific zero-based disc in the active playlist.
    pub fn swap_disc(&mut self, index: usize) -> Result<bool, String> {
        self.state.swap_disc(index)
    }

    /// Rotate to the next disc in a multi-disc playlist.
    pub fn swap_next_disc(&mut self) -> Result<bool, String> {
        self.state.swap_next_disc()
    }

    /// Poll drive tray state and auto-swap if left open for >1.5 seconds.
    pub fn poll_disc_request(&mut self) -> Result<bool, String> {
        self.state.poll_disc_request()
    }

    /// Render the floating disc-swap strip overlay for multi-disc playlists.
    pub fn disc_swap_strip(&mut self, ctx: &egui::Context) -> bool {
        self.state.disc_swap_strip(ctx)
    }

    /// Upload the current presentation frame at its source dimensions.
    pub fn poll_frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame) -> bool {
        self.state.poll_frame(ctx, frame.wgpu_render_state())
    }

    /// Translate keyboard and gamepad masks to `pbus::Pad` reports and load
    /// them onto MADAM's player-bus wire.
    pub fn push_pads(&mut self) -> Result<usize, &'static str> {
        self.state.push_pads(self.cfg.pad_primary)
    }

    /// Drain audio samples from the runner into the SDL3 audio stream buffer.
    pub fn drain_audio(&mut self) -> Result<usize, String> {
        self.state.drain_audio()
    }

    /// Sample keyboard state from egui into a `PadButton` bitmask.
    pub fn read_keyboard_mask(ctx: &egui::Context) -> u32 {
        let down = |key: Key| ctx.input(|input| input.key_down(key));
        let mut mask = 0u32;
        let bindings = [
            (Key::ArrowUp, PadButton::Up),
            (Key::ArrowDown, PadButton::Down),
            (Key::ArrowLeft, PadButton::Left),
            (Key::ArrowRight, PadButton::Right),
            (Key::Z, PadButton::A),
            (Key::X, PadButton::B),
            (Key::C, PadButton::C),
            (Key::Enter, PadButton::Play),
            (Key::Backspace, PadButton::Stop),
            (Key::A, PadButton::LeftShift),
            (Key::S, PadButton::RightShift),
        ];
        for (key, button) in bindings {
            if down(key) {
                mask |= button.mask();
            }
        }
        mask
    }

    fn overclock_worker_active(&self) -> bool {
        self.cfg.effective_overclock() > 0
            && self.state.speed == Speed::Regular
            && self.state.view == View::Playing
            && self.playing_pipeline.is_some()
    }
}

impl eframe::App for GuiApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let repaint_started = self.repaint_census.as_ref().map(|_| Instant::now());
        // Harvest the quantum the worker overlapped with the last present:
        // the runner comes back before any other machine access this repaint.
        let prefetched = self
            .playing_pipeline
            .as_mut()
            .and_then(|pipeline| pipeline.try_wait(&mut self.state.runner))
            .map(|(report, mark_before, cycles_before, worked)| {
                let completed = self
                    .state
                    .finish_step_at(Instant::now(), mark_before, report)
                    .unwrap_or(false);
                let _ = self.state.drain_audio();
                if let Some((since, cycles, busy, _)) = &mut self.state.pace {
                    *busy += worked;
                    let elapsed = since.elapsed();
                    if elapsed >= Duration::from_secs(1) {
                        let now_cycles = self.state.runner.machine.cycles();
                        let speed = now_cycles.wrapping_sub(*cycles) as f64
                            / (12_500_000.0 * elapsed.as_secs_f64());
                        let tempo = self.state.io.as_ref().and_then(SoundAndPads::fallback_tempo);
                        let queued = self
                            .state
                            .io
                            .as_ref()
                            .map_or(0, |io| io.queued_audio_bytes() * 1000 / PCM_BYTES_PER_SECOND);
                        println!(
                            "pace speed={speed:.3} game_fps={:.1} worker={:.0}% audio_ms={queued} stretch={tempo:?} queue={} output_fps={:.1} picture_fps={:.1}",
                            self.state.game_fps.unwrap_or(0.0),
                            busy.as_secs_f64() * 100.0 / elapsed.as_secs_f64(),
                            self.state.field_queue.len(),
                            self.state.presentation_rate.fps.unwrap_or(0.0),
                            self.state.presentation_rate.picture_fps.unwrap_or(0.0),
                        );
                        *since = Instant::now();
                        *cycles = now_cycles;
                        *busy = Duration::ZERO;
                    }
                }
                (
                    completed,
                    mark_before,
                    cycles_before,
                    self.state.runner.machine.cycles(),
                    worked,
                )
            });
        let overdrive = if self.state.running && self.overclock_worker_active() {
            self.cfg.overdrive
        } else {
            Overdrive::Off
        };
        if self.state.overdrive_pacer.target != overdrive {
            self.state.framegen.flush(&mut self.state.field_queue);
            self.state.field_queue.clear();
            self.state.presentation_rate = PresentationRate::default();
            self.state.overdrive_pacer = OverdrivePacer::default();
            self.state.overdrive_pacer.target = overdrive;
        }
        let generate_frames = overdrive == Overdrive::Fps60
            || (overdrive == Overdrive::Off
                && self.cfg.frame_generation
                && self.overclock_worker_active());
        if let Some(pipeline) = &mut self.playing_pipeline {
            let fields = pipeline.take_fields();
            // A field whose picture differs from the one before it is a
            // frame the game drew; the rest are the same frame scanned again.
            for field in &fields {
                self.state.game_pictures.observe(&field.pixels);
            }
            // Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
            if generate_frames {
                for field in fields {
                    if overdrive == Overdrive::Fps60 {
                        self.state.framegen.push_buffered(
                            field,
                            FrameGen::OVERDRIVE_LOOKAHEAD,
                            &mut self.state.field_queue,
                        );
                    } else {
                        self.state.framegen.push(field, &mut self.state.field_queue);
                    }
                }
            } else {
                self.state.framegen.flush(&mut self.state.field_queue);
                self.state.field_queue.extend(
                    fields.into_iter().filter(|field| {
                        overdrive != Overdrive::Fps30 || field.mark.is_multiple_of(2)
                    }),
                );
            }
        }
        if !self.state.running {
            // Release only the latest picture from the look-ahead buffer.
            self.state.field_queue.clear();
            self.state.framegen.flush(&mut self.state.field_queue);
            let latest = self.state.field_queue.pop_back();
            self.state.field_queue.clear();
            self.state.field_queue.extend(latest);
            // The picture the frames-per-second count compares against and
            // the second it counts over belong to the stream that just ended;
            // the next one starts both from nothing, as `flush` restarts the
            // cadence count beside it.
            self.state.game_pictures = PictureChanges::default();
            self.state.game_fps = None;
            self.state.game_since = Instant::now();
        }
        // Never more than a few fields of latency: a backlog is shown from
        // its newest end.
        let queue_limit = if overdrive == Overdrive::Fps60 { 6 } else { 4 };
        while self.state.field_queue.len() > queue_limit {
            self.state.field_queue.pop_front();
        }
        let ctx = ui.ctx().clone();
        if ctx.input(|input| input.key_pressed(Key::F10)) {
            self.state.debug.open = !self.state.debug.open;
        }
        self.run_script(&ctx);
        // The on-screen pad: iOS only, in a game, with no controller attached.
        let touch_mask = if self.state.view == View::Playing
            && touch_pad::enabled_by_host()
            && self.state.io.as_ref().map_or(0, SoundAndPads::pad_count) == 0
        {
            let area = ctx.content_rect();
            let held = self.touch_pad.read(&ctx, area);
            self.touch_pad.paint(&ctx, area, held);
            held
        } else {
            self.touch_pad.release_all();
            0
        };
        self.state.keyboard_mask = Self::read_keyboard_mask(&ctx) | self.script_pad | touch_mask;
        let _ = self.push_pads();
        #[cfg(not(target_os = "android"))]
        if let Some(io) = &mut self.state.io {
            io.set_audio_mode(
                self.state.profile,
                self.state.speed,
                self.cfg.pitch_fallback_enabled(),
            );
        }
        let mut sample = repaint_started
            .filter(|_| self.state.running && self.state.speed == Speed::Regular)
            .map(|started| {
                RepaintSample::new(
                    started,
                    self.state.view,
                    self.state.runner.machine.cycles(),
                    self.state.runner.machine.presentation_frames(),
                )
            });
        let prefetched = prefetched.filter(|(_, _, _, advanced, _)| {
            self.state.running && self.state.runner.machine.cycles() == *advanced
        });
        let each_field = self.display_each_field
            && self.state.view == View::Playing
            && self.state.speed == Speed::Regular;
        let prefetch_completed = prefetched.is_some_and(|(completed, _, _, _, _)| completed);
        if let (Some(sample), Some((_, mark_before, cycles_before, advanced, worked))) =
            (&mut sample, prefetched)
        {
            sample.guest_before = cycles_before;
            sample.guest_after = advanced;
            sample.catch_up = worked;
            sample.quanta = 1;
            let _ = mark_before;
            if prefetch_completed {
                sample.exit = CatchUpExit::FieldReady;
            }
        }
        let pipeline_busy = self
            .playing_pipeline
            .as_ref()
            .is_some_and(|pipeline| pipeline.is_busy());
        if !pipeline_busy {
            self.state
                .runner
                .machine
                .set_overclock(self.cfg.effective_overclock());
        }
        let mut frame_complete = self.state.running && prefetch_completed;
        if self.state.running && !pipeline_busy && !prefetch_completed {
            let now = Instant::now();
            if self.overclock_worker_active() {
                // Every completed overclock field goes through the worker's queue.
                self.state.rebase_after_pause(now);
                #[cfg(not(target_os = "android"))]
                if let Some(io) = &mut self.state.io {
                    io.service_audio();
                }
            } else {
                frame_complete = self
                    .state
                    .catch_up_with_sample(now, sample.as_mut(), each_field)
                    .unwrap_or(false);
            }
        }
        let _ = self.state.poll_nvram_autosave(Instant::now());
        let _ = self.state.poll_disc_request();
        // A finished whole-disc decode boots the machine here, off the UI
        // thread's critical path.
        if let Some(pending) = &self.state.pending_boot {
            if let Ok(result) = pending.try_recv() {
                self.state.pending_boot = None;
                self.finish_pending_boot(result);
            }
        }

        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.state.game_since);
        if elapsed >= Duration::from_secs(1) {
            self.state.game_fps = self.state.game_pictures.sample(elapsed);
            self.state.game_since = now;
        }

        // The status line carries messages only, small and dim: no chrome.
        if !self.state.status.is_empty() {
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.label(
                    egui::RichText::new(&self.state.status)
                        .small()
                        .color(TEXT_DIM),
                );
            });
        }

        if self.state.view == View::Settings && ctx.input(|input| input.key_pressed(Key::Escape)) {
            self.close_settings();
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(sample) = &mut sample {
                sample.view = self.state.view;
            }
            let measure_rate = self.state.view == View::Playing
                && self.state.running
                && !ctx.input(|input| input.viewport().minimized == Some(true));
            if !measure_rate || !self.state.textures.picture_live {
                self.state.presentation_rate = PresentationRate::default();
            }
            // A field left in the queue is shown even once the machine has
            // stopped, so the last picture frame generation was holding still
            // reaches the display; every other upload needs the machine running.
            let picture_due = if overdrive == Overdrive::Off {
                !self.state.field_queue.is_empty()
                    || (self.state.running
                        && !self.state.framegen.is_holding()
                        && (frame_complete || !self.state.textures.picture_live))
            } else {
                self.state
                    .overdrive_pacer
                    .ready(Instant::now(), self.state.field_queue.len())
            };
            let uploaded = if picture_due {
                let area = (self.state.view == View::Playing).then(|| ui.available_size());
                self.state
                    .poll_frame_for_display(&ctx, frame.wgpu_render_state(), area)
            } else {
                false
            };
            match self.state.view {
                View::Setup => self.view_setup(ui),
                View::Settings => self.view_settings(ui),
                View::Machine => {
                    self.view_machine(ui, frame);
                    self.chrome_overlay(ui);
                }
                View::Launcher => self.view_launcher(ui),
                View::Playing => {
                    let area = ui.available_rect_before_wrap();
                    let mut measured_rate = false;
                    if let Some((tex_id, source)) = self.state.textures.active_texture() {
                        let available = ui.available_size();
                        let display = display_size_4_3(source);
                        let fit = (available / display).min_elem().max(0.1);
                        ui.centered_and_justified(|ui| ui.image((tex_id, display * fit)));
                        if measure_rate {
                            // The newest displayable field excludes look-ahead.
                            if let Some(sample) = &mut sample {
                                let newest_presentable = sample
                                    .mark_after
                                    .saturating_sub(self.state.framegen.held_fields() as u64);
                                sample.drew_latest =
                                    uploaded && self.state.shown_mark == newest_presentable;
                            }
                            measured_rate = self
                                .state
                                .presentation_rate
                                .update(Instant::now(), self.state.shown_mark, uploaded)
                                .is_some();
                        }
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(&self.state.status);
                        });
                    }
                    let controls = self.chrome_overlay(ui);
                    if measured_rate && self.cfg.show_fps {
                        let mode =
                            match (self.state.speed, overdrive, self.cfg.effective_overclock()) {
                                (Speed::Faster, _, _) => "UNTHROTTLED",
                                (_, Overdrive::Fps30, _) => "OVERDRIVE 30",
                                (_, Overdrive::Fps60, _) => "OVERDRIVE 60",
                                (_, _, 0) => "stock clock",
                                (_, _, 1) => "OVERCLOCK: free bus",
                                _ => "OVERCLOCK: full",
                            };
                        paint_presentation_rate(
                            ui,
                            area,
                            controls,
                            &self.state.presentation_rate,
                            self.state.game_fps,
                            mode,
                        );
                    }
                }
            }
        });

        if self.picker.is_some() {
            self.dir_picker_overlay(&ctx);
        }
        self.disc_swap_strip(&ctx);

        // One statistics copy per repaint, only when the window is open.
        if self.state.debug.open {
            let statistics = self.state.runner.machine.statistics();
            let pc = self.state.runner.machine.program_counter();
            let stopped = self
                .state
                .runner
                .machine
                .stopped()
                .map(|stop| format!("stopped: {stop:?}"));
            self.state.debug.show(&ctx, statistics, pc, stopped);
        }

        if self.state.running {
            if overdrive != Overdrive::Off && !self.state.field_queue.is_empty() {
                if let Some(delay) = self.state.overdrive_pacer.repaint_delay(Instant::now()) {
                    ctx.request_repaint_after(delay);
                }
            }
            if self.state.speed == Speed::Regular && Instant::now() < self.state.deadline {
                ctx.request_repaint_after(
                    self.state
                        .deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(16)),
                );
            } else {
                ctx.request_repaint();
            }
        }
        if let Some(pipeline) = &mut self.playing_pipeline {
            // Run ahead of the deadline by at most one field: enough to keep
            // the worker continuously overlapped, little enough that audio
            // stays lip-close and a high-refresh host cannot outrun time.
            let now = Instant::now();
            let run_ahead = match overdrive {
                Overdrive::Off => RUN_AHEAD,
                Overdrive::Fps30 => RUN_AHEAD + FIELD_INTERVAL,
                Overdrive::Fps60 => {
                    RUN_AHEAD + FIELD_INTERVAL * FrameGen::OVERDRIVE_LOOKAHEAD as u32
                }
            };
            if self.state.running
                && self.state.speed == Speed::Regular
                && self.state.view == View::Playing
                && !pipeline.is_busy()
                && (overdrive != Overdrive::Off || self.state.field_queue.len() < 3)
                && now + Duration::from_millis(17) + run_ahead >= self.state.deadline
            {
                // Bank up to RUN_AHEAD of fields: a heavy field then costs
                // the reserve, not a repaint.
                let short = (now + Duration::from_millis(17) + run_ahead)
                    .saturating_duration_since(self.state.deadline);
                let fields = (short.as_secs_f64() / FIELD_INTERVAL.as_secs_f64())
                    .ceil()
                    .clamp(1.0, 3.0) as u32;
                self.state.runner.machine.set_profile(self.state.profile);
                self.state
                    .runner
                    .machine
                    .set_crisp_presentation(self.state.crisp);
                self.state
                    .runner
                    .machine
                    .set_overclock(self.cfg.effective_overclock());
                pipeline.start_fields(
                    &mut self.state.runner,
                    fields,
                    (overdrive != Overdrive::Off).then(|| ctx.clone()),
                );
            }
        }
        if let (Some(census), Some(sample)) = (&mut self.repaint_census, sample) {
            let queued_audio = self
                .state
                .io
                .as_ref()
                .and_then(SoundAndPads::queued_audio_sample);
            if let Err(error) = census.write(sample, queued_audio) {
                eprintln!("Could not write repaint census: {error}");
                self.repaint_census = None;
            }
        }
    }
}

/// The readout: what the video output scans, what the title itself draws,
/// and whether the machine is held to its own clock.
fn paint_presentation_rate(
    ui: &egui::Ui,
    area: egui::Rect,
    controls: Option<egui::Rect>,
    rate: &PresentationRate,
    game: Option<f64>,
    mode: &str,
) {
    let painter = ui.painter_at(area);
    let fps = rate.fps.unwrap_or(0.0);
    let game = game.map_or_else(|| "–".to_string(), |fps| format!("{fps:.0}"));
    let output = rate
        .picture_fps
        .map_or_else(|| "–".to_string(), |fps| format!("{fps:.0}"));
    let label = format!("{game} game fps · {output} output fps · {fps:.0} fields/s · {mode}");
    let galley = painter.layout(
        label,
        egui::FontId::monospace(12.0),
        egui::Color32::WHITE,
        (area.width() - 24.0).max(1.0),
    );
    let mut pos = area.left_top() + egui::vec2(12.0, 12.0);
    let mut background =
        egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(4.0, 2.0));
    if let Some(controls) = controls.filter(|bounds| bounds.intersects(background)) {
        let offset = egui::vec2(0.0, controls.bottom() + 6.0 - background.top());
        pos += offset;
        background = background.translate(offset);
    }
    painter.rect_filled(background, 3.0, egui::Color32::from_black_alpha(192));
    painter.galley(pos, galley, egui::Color32::WHITE);
}

/// Convert a texture's pixel dimensions into its 4:3 NTSC display aspect size.
/// Woven two-field 3DO frames are 320x480 (non-square 2:1 horizontal pixels);
/// displaying them at raw pixel aspect squashes the picture to half width.
pub fn display_size_4_3(source: egui::Vec2) -> egui::Vec2 {
    if source.y <= 0.0 {
        return source;
    }
    egui::vec2(source.y * (4.0 / 3.0), source.y)
}

impl GuiApp {
    fn finish_pending_boot(&mut self, result: Result<Disc, String>) {
        match result {
            Ok(disc) => match self.state.power_on_with_opened_disc(disc) {
                Ok(()) => {
                    self.state.textures.picture_live = false;
                    self.machine.boot_dwell = crate::gui::machine::BOOT_DWELL;
                    self.state.view = View::Machine;
                }
                Err(error) => self.state.status = error,
            },
            Err(error) => self.state.status = error,
        }
    }

    /// Tests drive the machine without a repaint loop: drain the decode
    /// worker the way the UI poll would.
    #[doc(hidden)]
    pub fn complete_pending_boot(&mut self) {
        let Some(pending) = self.state.pending_boot.take() else {
            return;
        };
        if let Ok(result) = pending.recv() {
            self.finish_pending_boot(result);
        }
    }
}

impl Drop for GuiApp {
    fn drop(&mut self) {
        if let Some(pipeline) = &mut self.playing_pipeline {
            let _ = pipeline.wait(&mut self.state.runner);
        }
        if self.state.running {
            let _ = self.state.save_nvram();
        }
    }
}

/// Physical size of the 4:3 game image inside the playing view.
fn display_target(area: egui::Vec2, pixels_per_point: f32, limit: u32) -> [u32; 2] {
    let pixels = area * pixels_per_point;
    let width = pixels.x.min(pixels.y * (4.0 / 3.0)).min(limit as f32);
    [
        width.round().max(1.0) as u32,
        (width * 0.75).round().max(1.0) as u32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_initializes_core_runner_textures_io_and_view() {
        let state = State::new(None, None);
        assert_eq!(state.view, View::Machine);
        assert!(!state.running);
        assert!(!state.textures.picture_live);
        assert!(state.textures.active_texture().is_none());
        assert_eq!(state.profile, Profile::Original);
        assert_eq!(state.speed, Speed::Regular);
        assert_eq!(state.runner.cycles_per_advance.get(), QUANTUM_CYCLES);
        assert!(state.machine().cpu.configuration.big_endian);
        assert_eq!(state.machine().profile(), Profile::Original);
        assert!(state.io.is_none());
        let _ = &state.runner as &dyn ShellMachine;
    }

    #[test]
    fn sound_and_pads_initializes_under_dummy_audio_driver() {
        // Under SDL_AUDIODRIVER=dummy (set in headless test runs), SoundAndPads::init
        // should initialize cleanly without panicking and expose a valid stream or None.
        if let Some(mut io) = SoundAndPads::init() {
            let _ = io.refresh_pads();
            assert_eq!(io.pad_names().len(), io.pad_count());
            assert_eq!(io.queued_audio_bytes(), 0);
            io.clear_audio();
        }
    }

    #[test]
    fn power_on_rejects_missing_or_invalid_rom() {
        let mut state = State::new(None, None);
        assert!(state.power_on().is_err());
        assert!(!state.running);
        assert_eq!(state.view, View::Machine);

        assert!(state.power_on_bytes(&[0, 1], None).is_err());
        assert!(!state.running);
    }

    #[test]
    fn power_on_loads_bios_resets_machine_and_sets_running_state() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("bundled diagnostic BIOS should power on");
        assert!(state.running);
        assert_eq!(state.view, View::Playing);
        assert_eq!(state.status, "running");
        assert_eq!(state.machine().cycles(), 0);
        // Advancing executes instructions from the loaded BIOS without stopping.
        let report = state.runner.advance().expect("BIOS quantum should advance");
        assert!(report.cycles > 0);
        assert!(state.runner.instructions > 0);
    }

    #[test]
    fn the_on_screen_pad_recolours_the_demo_marker_while_a_b_or_c_is_held() {
        use crate::gui::PadButton;

        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::DEMO, None)
            .expect("the built-in demo needs no BIOS and no disc");
        let marker = |state: &State| {
            state
                .machine()
                .presentation_picture()
                .map(|picture| picture.pixels[408 * 320 + 152])
        };
        // The front end advances in 125k-cycle quanta and can stop at each
        // presentation; the demo's CPU-drawn opening takes tens of millions of
        // cycles before the marker is on screen.
        let mut white = false;
        for _ in 0..480 {
            state.runner.advance().expect("the demo keeps running");
            if marker(&state) == Some([248, 248, 240]) {
                white = true;
                break;
            }
        }
        assert!(white, "with no pad held the marker is white");

        for (name, button, expected) in [
            ("A", PadButton::A, [248, 0, 0]),
            ("B", PadButton::B, [0, 248, 0]),
            ("C", PadButton::C, [0, 0, 240]),
        ] {
            state
                .apply_pad_masks(button.mask(), &[])
                .expect("one pad and an end marker fit the field");
            let mut recoloured = false;
            for _ in 0..64 {
                state.runner.advance().expect("the demo keeps running");
                if marker(&state) == Some(expected) {
                    recoloured = true;
                    break;
                }
            }
            assert!(recoloured, "{name} recolours the marker");

            state
                .apply_pad_masks(0, &[])
                .expect("one pad and an end marker fit the field");
            let mut released = false;
            for _ in 0..64 {
                state.runner.advance().expect("the demo keeps running");
                if marker(&state) == Some([248, 248, 240]) {
                    released = true;
                    break;
                }
            }
            assert!(released, "released, the marker is white again");
        }
    }
    #[test]
    fn power_off_stops_machine_execution_and_clears_live_state() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("BIOS should power on");
        state.textures.picture_live = true;
        let _ = state.step_machine().expect("running machine should step");
        assert!(state.runner.instructions > 0);

        state.power_off();
        assert!(!state.running);
        assert!(!state.textures.picture_live);
        assert_eq!(state.view, View::Machine);
        assert_eq!(state.runner.instructions, 0);
        assert_eq!(state.machine().cycles(), 0);

        // Subsequent step_machine() calls must be a no-op while powered off.
        let frame_done = state.step_machine().expect("powered off step is ok");
        assert!(!frame_done);
        assert_eq!(state.runner.instructions, 0);
        assert_eq!(state.machine().cycles(), 0);
    }

    #[test]
    fn optimised_display_fits_physical_pixels_and_gpu_limits() {
        assert_eq!(
            display_target(egui::vec2(1920., 1080.), 1., 8192),
            [1440, 1080]
        );
        assert_eq!(
            display_target(egui::vec2(600., 800.), 2., 8192),
            [1200, 900]
        );
        assert_eq!(
            display_target(egui::vec2(4000., 3000.), 2., 4096),
            [4096, 3072]
        );
    }

    #[test]
    fn rgb8_frame_to_rgba_converts_woven_pixels_and_rejects_bad_dims() {
        use retro3do_core::enhance::resolution::OutputMode;

        let pixels = [[10, 20, 30], [200, 150, 100]];
        let frame = CoreFrame {
            mode: OutputMode {
                width: 2,
                vdl_480res: false,
                vdl_640sc: false,
            },
            height: 1,
            pixels: &pixels,
        };
        let mut rgba = Vec::new();
        assert_eq!(rgb8_frame_to_rgba(&frame, &mut rgba), Some((2, 1)));
        assert_eq!(rgba, vec![10, 20, 30, 255, 200, 150, 100, 255]);

        let bad_frame = CoreFrame {
            mode: OutputMode {
                width: 3,
                vdl_480res: false,
                vdl_640sc: false,
            },
            height: 1,
            pixels: &pixels,
        };
        assert_eq!(rgb8_frame_to_rgba(&bad_frame, &mut rgba), None);
    }

    #[test]
    fn poll_frame_uploads_presentation_picture_to_egui_fallback_and_sets_picture_live() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("BIOS should power on");

        let mut produced_frame = false;
        for _ in 0..4000 {
            if state.step_machine().expect("BIOS should advance") {
                produced_frame = true;
                break;
            }
        }
        assert!(produced_frame, "BIOS should produce a presentation frame");
        assert!(!state.textures.picture_live);

        let ctx = egui::Context::default();
        assert!(state.poll_frame(&ctx, None));
        assert!(state.textures.picture_live);
        let [w, h] = state.textures.frame_size;
        assert!(w > 0 && h > 0);
        assert_eq!(state.textures.rgba_scratch.len(), w * h * 4);
        assert!(state.textures.active_texture().is_some());
        // Verify alpha is opaque and frame is not a single flat colour.
        let mut unique = std::collections::HashSet::new();
        for px in state.textures.rgba_scratch.as_chunks::<4>().0 {
            assert_eq!(px[3], 0xff);
            unique.insert([px[0], px[1], px[2]]);
        }
        assert!(
            unique.len() > 1,
            "BIOS presentation frame should contain more than one colour"
        );
    }

    #[test]
    fn a_plugged_in_controller_is_player_one_not_player_two() {
        //! A pad on the desk is the player's pad. Starting it at the second
        //! 3DO port leaves a one-player game seeing nothing at all.
        assert_eq!(pad_routing(0, 0), (None, vec![]), "no pads, no routing");
        assert_eq!(
            pad_routing(1, 0),
            (Some(0), vec![]),
            "the only pad is pad 1"
        );
        assert_eq!(
            pad_routing(3, 0),
            (Some(0), vec![1, 2]),
            "the rest follow in order behind it"
        );
        assert_eq!(
            pad_routing(3, 2),
            (Some(2), vec![0, 1]),
            "the pad the player chose leads"
        );
        assert_eq!(
            pad_routing(2, 9),
            (Some(0), vec![1]),
            "a choice that is no longer plugged in falls back to the first"
        );
    }

    #[test]
    fn the_primary_controller_shares_the_first_pad_with_the_keyboard() {
        //! Keyboard and pad drive the same 3DO controller, so either works
        //! without the player choosing between them.
        let keyboard = PadButton::Up.mask();
        let gamepad = PadButton::A.mask();
        let (pad0, reports) = collect_pad_reports(keyboard | gamepad, &[]);
        assert_eq!(pad0.stick, retro3do_core::pbus::Stick::Up, "keyboard moves");
        assert!(pad0.fire_1, "and the pad fires, on the same controller");
        assert_eq!(
            reports.len(),
            2,
            "one controller followed by the end marker"
        );
        assert_eq!(reports[0].bits().len(), 16);
        assert_eq!(reports[1].bits(), &[true; 8]);
    }

    #[test]
    fn push_pads_translates_masks_and_loads_madam_player_bus_wire() {
        use retro3do_core::oma::request::Memory;
        use retro3do_core::pbus::Stick;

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

        let mut state = State::new(None, None);
        state
            .runner
            .machine
            .load_rom(&[0xea, 0xff, 0xff, 0xfe])
            .unwrap(); // B .
        state.runner.cycles_per_advance = std::num::NonZeroU64::new(1).unwrap();
        state.keyboard_mask = PadButton::Up.mask() | PadButton::A.mask();
        let count = state.push_pads(0).expect("push_pads should load wire");
        assert_eq!(count, 1);
        assert_eq!(state.runner.pad.stick, Stick::Up);
        assert!(state.runner.pad.fire_1);
        assert!(!state.runner.pad.fire_2);
        state.runner.advance().unwrap(); // Must preserve the GUI's reports.

        // Word 0 is the prior shifter; word 1 contains the sixteen-bit pad
        // shifted MSB-first into bits 31..16 (§3.19).
        let port = &mut state.runner.machine.board.chips.madam.player_bus;
        port.write(0x570, 0x0001_0000);
        port.write(0x578, 0x0020_1000);
        port.write(0x574, 1 << 2);
        let mut ram = Ram::default();
        assert!(port.transfer(true, &mut ram).unwrap());
        assert_eq!(ram.writes.len(), 2);
        // Opera §3.19.6: ID 100, Up at bit 11, A at bit 8; then no device.
        assert_eq!(ram.writes[1].1, 0x8900_ff00);

        // Multi-pad daisy chain: keyboard (pad 0) + 2 gamepads (pads 1 and 2).
        let pad1_mask = PadButton::Down.mask() | PadButton::B.mask();
        let pad2_mask = PadButton::Left.mask() | PadButton::C.mask();
        let count = state
            .apply_pad_masks(state.keyboard_mask, &[pad1_mask, pad2_mask])
            .expect("multi-pad chain should fit player-bus field");
        assert_eq!(count, 3);
        let port = &mut state.runner.machine.board.chips.madam.player_bus;
        port.write(0x570, 0x0001_0000);
        port.write(0x578, 0x0020_1000);
        port.write(0x574, 2 << 2); // Three pairs capture all three 16-bit pads.
        let mut ram = Ram::default();
        assert!(port.transfer(true, &mut ram).unwrap());
        assert_eq!(ram.writes[1].1, 0x8900_9080); // Up+A, Down+B.
        assert_eq!(ram.writes[2].1, 0x8240_ff00); // Left+C, no device.

        // Clamps to MAX_PADS even if more gamepad masks are supplied.
        let many = vec![0u32; MAX_PADS as usize + 4];
        let clamped = state
            .apply_pad_masks(0, &many)
            .expect("clamped chain fits player-bus field");
        assert_eq!(clamped, MAX_PADS as usize);
    }

    #[test]
    fn stereo_to_interleaved_f32_scales_clamps_and_mutes() {
        let input: [Stereo; 3] = [[0.5, -0.5], [2.5, -3.0], [f64::NAN, f64::INFINITY]];
        let mut out = Vec::new();
        stereo_to_interleaved_f32(&input, 0.5, false, &mut out);
        assert_eq!(out, vec![0.25, -0.25, 1.0, -1.0, 0.0, 0.0]);

        stereo_to_interleaved_f32(&input, 1.0, true, &mut out);
        assert_eq!(out, vec![0.0; 6]);
    }

    #[test]
    fn drain_audio_from_runner_and_push_to_sdl3_stream_buffer() {
        let io = SoundAndPads::init();
        let mut state = State::new(None, io);

        // Runner supplies no invented silence when the core has no queued audio.
        assert_eq!(state.drain_audio().expect("drain_audio should succeed"), 0);

        #[cfg(not(target_os = "android"))]
        if state
            .io
            .as_ref()
            .is_some_and(|io| io.audio_stream.is_some())
        {
            state
                .power_on_bytes(retro3do_core::rom::IMAGE, None)
                .unwrap();
            let io = state.io.as_mut().unwrap();
            let samples = [[0.25, -0.25]; 128];
            assert_eq!(io.push_audio(&samples).unwrap(), 128);
            assert_eq!(
                io.queued_audio_bytes(),
                128 * std::mem::size_of::<[f32; 2]>()
            );
            assert!(io.audio_stream.as_ref().unwrap().device_paused().unwrap());
            assert!(io.low_audio(), "priming should request the bounded refill");
            io.push_audio(&vec![[0.25, -0.25]; 3308 - 128]).unwrap();
            assert!(!io.audio_stream.as_ref().unwrap().device_paused().unwrap());
            // Freeze consumption to exercise the running stream's refill threshold.
            let stream = io.audio_stream.as_ref().unwrap();
            stream.pause().unwrap();
            stream.clear().unwrap();
            stream.put_data_f32(&vec![0.0; 2204 * 2]).unwrap();
            assert!(io.low_audio());
            stream.put_data_f32(&[0.0; 2]).unwrap();
            assert!(!io.low_audio());
            stream.resume().unwrap();

            let timeout = Instant::now() + Duration::from_secs(2);
            while io.queued_audio_bytes() != 0 && Instant::now() < timeout {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(io.queued_audio_bytes(), 0, "SDL should consume the input");
            assert_eq!(io.push_audio(&samples).unwrap(), 128);
            let stream = io.audio_stream.as_ref().unwrap();
            assert!(!stream.device_paused().unwrap());

            stream.clear().unwrap();
            let now = state.deadline + Duration::from_millis(251);
            state.catch_up_at(now).unwrap();
            let io = state.io.as_mut().unwrap();
            assert!(!io.audio_stream.as_ref().unwrap().device_paused().unwrap());

            io.clear_audio();
            assert!(io.audio_stream.as_ref().unwrap().device_paused().unwrap());
            assert_eq!(io.queued_audio_bytes(), 0);
            assert_eq!(io.push_audio(&samples).unwrap(), 128);
            assert!(io.audio_stream.as_ref().unwrap().device_paused().unwrap());
            io.push_audio(&vec![[0.25, -0.25]; 3308 - 128]).unwrap();
            assert!(!io.audio_stream.as_ref().unwrap().device_paused().unwrap());
        }
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn original_desktop_audio_fallback_submits_extra_frames_and_clears_on_switch() {
        let Some(mut io) = SoundAndPads::init() else {
            return;
        };
        let Some(stream) = &io.audio_stream else {
            return;
        };
        stream.pause().unwrap();
        stream.clear().unwrap();
        let enabled = Config::with_defaults().pitch_fallback_enabled();
        io.set_audio_mode(Profile::Original, Speed::Regular, enabled);
        let start = Instant::now();
        let frames = 600;
        let bytes_per_frame = std::mem::size_of::<[f32; 2]>();
        io.audio_f32_scratch = vec![0.25; frames * 2];
        io.submit_audio(start, frames).unwrap();
        io.submit_audio(start + Duration::from_millis(30), frames)
            .unwrap();
        assert_eq!(io.queued_audio_bytes(), 2 * frames * bytes_per_frame);
        io.submit_audio(start + Duration::from_millis(75), frames)
            .unwrap();
        io.submit_audio(start + Duration::from_millis(79), frames)
            .unwrap();
        assert!(io.fallback.buffered());
        assert!(io.queued_audio_bytes() > 4 * frames * bytes_per_frame);

        io.set_audio_mode(Profile::Optimised, Speed::Regular, enabled);
        assert!(!io.fallback.buffered());
        assert_eq!(io.queued_audio_bytes(), 0);
        assert!(io.audio_stream.as_ref().unwrap().device_paused().unwrap());

        io.set_audio_mode(Profile::Original, Speed::Faster, enabled);
        assert!(!io.pitch_fallback_enabled());
        assert!(!io.fallback.buffered());
        assert_eq!(io.queued_audio_bytes(), 0);
        io.submit_audio(start + Duration::from_millis(120), frames)
            .unwrap();
        assert_eq!(io.queued_audio_bytes(), frames * bytes_per_frame);
        assert!(!io.fallback.buffered());
    }

    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            let base = PathBuf::from(home).join("ai-scratch");
            let path = base.join(format!(
                "retro3do-{tag}-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).expect("create scratch test dir");
            Self(path)
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make_two_disc_playlist(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
        use crate::image::SECTOR_BYTES;
        let disc1 = dir.join("game-disc1.iso");
        let disc2 = dir.join("game-disc2.iso");
        let m3u = dir.join("game.m3u");
        std::fs::write(&disc1, [0x11u8; SECTOR_BYTES]).expect("write disc1");
        std::fs::write(&disc2, [0x22u8; SECTOR_BYTES]).expect("write disc2");
        std::fs::write(&m3u, "game-disc1.iso\ngame-disc2.iso\n").expect("write m3u");
        (m3u, disc1, disc2)
    }

    fn read_mounted_sector0_first_byte(state: &mut State) -> u8 {
        use crate::image::SECTOR_BYTES;
        // MSF 00:02:00 (user LBA 0), count 1 sector.
        let drive = state.runner.machine.drive();
        drive
            .submit(&[0x10, 0, 2, 0, 0, 0, 1])
            .expect("submit ReadData");
        state.runner.service_drive().expect("service ReadData");
        let mut buf = vec![0u8; SECTOR_BYTES];
        let drive = state.runner.machine.drive();
        let burst = drive.read_data(&mut buf);
        assert_eq!(burst.bytes, SECTOR_BYTES);
        while drive.read_status().is_some() {}
        buf[0]
    }

    #[test]
    fn nvram_path_resolves_under_saves_dir() {
        let scratch = ScratchDir::new("nvram-path");
        let mut state = State::new(None, None);
        state.saves_dir = scratch.0.clone();
        assert_eq!(state.saves_dir(), scratch.0.as_path());
        assert_eq!(
            state.nvram_path(),
            scratch.0.join("console").join("nvram.bin")
        );
        assert!(default_saves_dir().ends_with("saves"));
    }

    #[test]
    fn each_game_keeps_its_own_battery_store() {
        let scratch = ScratchDir::new("nvram-per-game");
        let mut state = State::new(None, None);
        state.saves_dir = scratch.0.clone();
        state.disc = Some(PathBuf::from("/library/Road Rash (USA).bin"));
        assert_eq!(
            state.nvram_path(),
            scratch.0.join("Road Rash (USA)").join("nvram.bin")
        );
        state.disc = Some(PathBuf::from("/library/Killing Time (USA).bin"));
        assert_eq!(
            state.nvram_path(),
            scratch.0.join("Killing Time (USA)").join("nvram.bin")
        );
        // Characters a host filesystem cannot carry are folded away.
        state.disc = Some(PathBuf::from("/library/Burn:Cycle?.bin"));
        assert_eq!(
            state.nvram_path(),
            scratch.0.join("Burn_Cycle_").join("nvram.bin")
        );
    }

    #[test]
    fn nvram_save_and_restore_maintains_byte_consistency_across_boots() {
        use retro3do_core::memory::Device as MemDevice;

        let scratch = ScratchDir::new("nvram-cycle");
        let mut state = State::new(None, None);
        state.saves_dir = scratch.0.clone();

        // No file yet: restore_nvram returns Ok(false).
        assert!(!state.restore_nvram().expect("missing nvram is ok"));

        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("boot 1");

        // Write a deterministic non-trivial pattern across NVRAM via SlowBus.
        let mut expected = vec![0u8; state.machine().nvram().len()];
        for (i, byte) in expected.iter_mut().enumerate() {
            let val = ((i.wrapping_mul(37) ^ (i >> 5)) & 0xff) as u8;
            *byte = val;
            state.machine_mut().board.chips.slowbus.write(
                MemDevice::Nvram,
                (i as u32) << 2,
                u32::from(val),
            );
        }
        assert_eq!(state.machine().nvram(), expected.as_slice());

        // Periodic 2-second timer: before 2s does not save; at >=2s saves.
        let t0 = state.nvram_last_saved;
        assert!(!state
            .poll_nvram_autosave(t0 + Duration::from_millis(1999))
            .expect("poll before interval"));
        assert!(!state.nvram_path().exists());

        assert!(state
            .poll_nvram_autosave(t0 + NVRAM_SAVE_INTERVAL)
            .expect("poll at 2s interval"));
        assert_eq!(
            std::fs::read(state.nvram_path()).expect("read autosaved nvram"),
            expected
        );
        assert!(!state
            .poll_nvram_autosave(t0 + NVRAM_SAVE_INTERVAL * 2)
            .expect("unchanged battery skips the next write"));

        // Mutate a byte and power off: power_off must persist the latest byte.
        expected[123] = 0xFE;
        state
            .machine_mut()
            .board
            .chips
            .slowbus
            .write(MemDevice::Nvram, 123 << 2, 0xFE);
        state.power_off();
        assert_eq!(
            std::fs::read(state.nvram_path()).expect("read power-off nvram"),
            expected
        );

        // Cold boot a brand-new State against the same saves_dir: NVRAM must
        // be restored byte-for-byte before execution begins.
        let mut rebooted = State::new(None, None);
        rebooted.saves_dir = scratch.0.clone();
        rebooted
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("boot 2");
        assert_eq!(rebooted.machine().nvram(), expected.as_slice());
        assert_eq!(
            rebooted
                .machine()
                .board
                .chips
                .slowbus
                .read(MemDevice::Nvram, 123 << 2),
            0xFE
        );
    }

    #[test]
    fn multi_disc_queue_rotates_through_two_disc_playlist_on_swap_disc() {
        use retro3do_core::memory::Device as MemDevice;

        let scratch = ScratchDir::new("multi-disc");
        let (m3u, disc1, disc2) = make_two_disc_playlist(&scratch.0);
        let playlist = Disc::open(&m3u).expect("open 2-disc m3u");

        let mut state = State::new(None, None);
        state.saves_dir = scratch.0.join("saves");
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, Some(playlist))
            .expect("boot 2-disc playlist");

        let (discs, mounted) = state.disc_queue();
        assert_eq!(discs, &[disc1.clone(), disc2.clone()]);
        assert_eq!(mounted, Some(0));
        assert_eq!(read_mounted_sector0_first_byte(&mut state), 0x11);

        // Mark NVRAM before swapping so we can verify swap_disc persists NVRAM.
        state
            .machine_mut()
            .board
            .chips
            .slowbus
            .write(MemDevice::Nvram, 0, 0xA5);

        // Explicit swap_disc(1) mounts disc 2 and saves NVRAM.
        assert!(state.swap_disc(1).expect("swap to disc 2"));
        assert_eq!(state.disc_queue().1, Some(1));
        assert_eq!(read_mounted_sector0_first_byte(&mut state), 0x22);
        let saved = std::fs::read(state.nvram_path()).expect("nvram saved on disc swap");
        assert_eq!(saved[0], 0xA5);

        // swap_next_disc rotates from disc 2 back to disc 1, then back to disc 2.
        assert!(state.swap_next_disc().expect("rotate to disc 1"));
        assert_eq!(state.disc_queue().1, Some(0));
        assert_eq!(read_mounted_sector0_first_byte(&mut state), 0x11);

        assert!(state.swap_next_disc().expect("rotate to disc 2"));
        assert_eq!(state.disc_queue().1, Some(1));
        assert_eq!(read_mounted_sector0_first_byte(&mut state), 0x22);

        // Out-of-bounds index is a safe no-op.
        assert!(!state.swap_disc(9).expect("oob swap"));
        assert_eq!(state.disc_queue().1, Some(1));
    }

    #[test]
    fn poll_disc_request_auto_swaps_after_tray_open_exceeds_1500ms() {
        let scratch = ScratchDir::new("tray-autoswap");
        let (m3u, _, _) = make_two_disc_playlist(&scratch.0);
        let playlist = Disc::open(&m3u).expect("open 2-disc m3u");

        let mut state = State::new(None, None);
        state.saves_dir = scratch.0.join("saves");
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, Some(playlist))
            .expect("boot 2-disc playlist");
        assert_eq!(state.disc_queue().1, Some(0));

        // Software issues DrawerOpen (0x06) and reads status FIFO.
        state
            .runner
            .machine
            .drive()
            .submit(&[0x06, 0, 0, 0, 0, 0, 0])
            .expect("submit DrawerOpen");
        state.runner.service_drive().expect("service DrawerOpen");
        while state.runner.machine.drive().read_status().is_some() {}
        assert!(state.runner.machine.drive().tray_open());

        let t0 = Instant::now();
        assert!(!state.poll_disc_request_at(t0).expect("t0 poll"));
        assert_eq!(state.tray_opened_at, Some(t0));
        assert_eq!(state.disc_queue().1, Some(0));

        // At exactly 1.5s, still not >1.5s.
        assert!(!state
            .poll_disc_request_at(t0 + TRAY_AUTO_SWAP_DELAY)
            .expect("1500ms poll"));
        assert_eq!(state.disc_queue().1, Some(0));

        // Past 1.5s, auto-swaps to disc 2 and closes tray.
        assert!(state
            .poll_disc_request_at(t0 + TRAY_AUTO_SWAP_DELAY + Duration::from_millis(1))
            .expect("1501ms poll"));
        assert_eq!(state.disc_queue().1, Some(1));
        assert!(!state.runner.machine.drive().tray_open());
        assert_eq!(state.tray_opened_at, None);
        assert_eq!(read_mounted_sector0_first_byte(&mut state), 0x22);

        // If software opens and then closes tray before 1.5s, timer resets and no swap occurs.
        state
            .runner
            .machine
            .drive()
            .submit(&[0x06, 0, 0, 0, 0, 0, 0])
            .expect("submit DrawerOpen 2");
        state.runner.service_drive().expect("service DrawerOpen 2");
        while state.runner.machine.drive().read_status().is_some() {}
        let t1 = t0 + Duration::from_secs(5);
        assert!(!state.poll_disc_request_at(t1).expect("t1 poll"));
        assert!(state.tray_opened_at.is_some());

        state
            .runner
            .machine
            .drive()
            .submit(&[0x07, 0, 0, 0, 0, 0, 0])
            .expect("submit DrawerClose");
        state.runner.service_drive().expect("service DrawerClose");
        while state.runner.machine.drive().read_status().is_some() {}
        assert!(!state.runner.machine.drive().tray_open());
        assert!(!state
            .poll_disc_request_at(t1 + Duration::from_secs(2))
            .expect("closed tray poll"));
        assert_eq!(state.tray_opened_at, None);
        assert_eq!(state.disc_queue().1, Some(1));
    }

    #[test]
    fn disc_swap_strip_renders_only_for_multi_disc_playlists() {
        let scratch = ScratchDir::new("swap-strip");
        let (m3u, disc1, _) = make_two_disc_playlist(&scratch.0);
        let ctx = egui::Context::default();

        // Single-disc playlist: overlay must stay hidden.
        let mut single_state = State::new(None, None);
        single_state.saves_dir = scratch.0.join("saves1");
        single_state
            .power_on_bytes(
                retro3do_core::rom::IMAGE,
                Some(Disc::open(&disc1).expect("open single disc")),
            )
            .expect("boot single disc");
        let mut single_shown = true;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            single_shown = single_state.disc_swap_strip(ui.ctx());
        });
        out.textures_delta.clear();
        assert!(!single_shown);

        // Multi-disc playlist: overlay renders cleanly with visible shapes.
        let mut multi_state = State::new(None, None);
        multi_state.saves_dir = scratch.0.join("saves2");
        multi_state
            .power_on_bytes(
                retro3do_core::rom::IMAGE,
                Some(Disc::open(&m3u).expect("open 2-disc m3u")),
            )
            .expect("boot 2-disc playlist");
        let mut multi_shown = false;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            multi_shown = multi_state.disc_swap_strip(ui.ctx());
        });
        out.textures_delta.clear();
        assert!(multi_shown);
        assert!(
            !out.shapes.is_empty(),
            "disc_swap_strip should emit drawable UI shapes for multi-disc games"
        );
    }

    #[test]
    fn slow_repaint_catches_up_multiple_quanta_to_keep_real_time() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("bundled BIOS powers on");
        let before = state.machine().cycles();
        // Five nominal quanta of deadline debt after one slow repaint.
        let now = Instant::now() + Duration::from_millis(51);
        state
            .catch_up_regular_at(now, || Duration::ZERO, None, false)
            .expect("catch-up advances the machine");
        let advanced = state.machine().cycles() - before;
        assert!(
            advanced >= 5 * QUANTUM_CYCLES,
            "a 51 ms repaint must advance at least five quanta, got {advanced} cycles"
        );
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn late_repaint_delivers_first_field_when_audio_is_buffered() {
        let mut state = State::new(None, SoundAndPads::init());
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .unwrap();
        let boot = state.deadline;
        assert!((0..4000).any(|_| state.step_machine_at(boot).unwrap()));
        let Some(stream) = state.io.as_ref().and_then(|io| io.audio_stream.as_ref()) else {
            return;
        };
        stream.pause().unwrap();
        stream.clear().unwrap();
        stream.put_data_f32(&vec![0.0; 8_820 * 2]).unwrap();
        let now = state.deadline + Duration::from_millis(100);
        let before = state.machine().presentation_frames();
        assert!(state.catch_up_at(now).unwrap());
        assert_eq!(state.machine().presentation_frames(), before + 1);
        assert!(state.deadline < now);
    }

    #[test]
    fn repaint_census_observes_zero_and_multiple_fields_through_running_state() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .unwrap();
        let start = state.deadline;
        let mut early = RepaintSample::new(start, View::Playing, state.machine().cycles(), 0);
        assert!(!state
            .catch_up_regular_at(
                start - Duration::from_millis(1),
                || Duration::ZERO,
                Some(&mut early),
                false,
            )
            .unwrap());
        assert!(!state.poll_frame(&egui::Context::default(), None));
        assert_eq!(
            (early.quanta, early.fields, early.exit),
            (0, 0, CatchUpExit::Deadline)
        );

        assert!((0..4000).any(|_| state.step_machine_at(start).unwrap()));
        let mark = state.machine().presentation_frames();
        let now = state.deadline + Duration::from_millis(100);
        let mut multiple = RepaintSample::new(now, View::Playing, state.machine().cycles(), mark);
        assert!(state
            .catch_up_regular_at(now, || Duration::ZERO, Some(&mut multiple), false)
            .unwrap());
        multiple.drew_latest = state.poll_frame(&egui::Context::default(), None);
        assert!(multiple.drew_latest);
        assert_eq!(multiple.quanta, State::MAX_CATCHUP_QUANTA);
        assert_eq!(multiple.exit, CatchUpExit::QuantumLimit);
        assert_eq!(multiple.mark_after, state.machine().presentation_frames());
        assert_eq!(multiple.fields, multiple.mark_after - mark);
        assert!(multiple.fields > 1);
    }

    #[test]
    fn repaint_census_records_the_gui_playing_path_with_cpu_fallback() {
        let scratch = ScratchDir::new("repaint-census");
        let mut cfg = Config::with_defaults();
        cfg.apply_library(scratch.0.clone());
        let mut app = GuiApp::with_state(cfg, State::new(None, None));
        app.settings_path = scratch.0.join("launcher.conf");
        app.state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .unwrap();
        app.state.view = View::Playing;
        let path = scratch.0.join("repaints.csv");
        app.repaint_census = Some(RepaintCensus::open(&path).unwrap());

        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut repaint = |app: &mut GuiApp| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::ui(app, ui, &mut frame);
            });
            output.textures_delta.clear();
        };
        app.state.deadline = Instant::now() + Duration::from_secs(1);
        repaint(&mut app);
        assert!(!app.state.textures.picture_live);

        assert!((0..4000).any(|_| app.state.step_machine().unwrap()));
        app.state.deadline = Instant::now() - Duration::from_millis(100);
        repaint(&mut app);
        assert!(app.state.textures.fallback_texture.is_some());

        app.state.deadline = Instant::now() + Duration::from_secs(1);
        repaint(&mut app);
        drop(app.repaint_census.take());

        let output = std::fs::read_to_string(path).unwrap();
        let rows: Vec<_> = output
            .lines()
            .skip(1)
            .map(|row| row.split(',').collect::<Vec<_>>())
            .collect();
        assert_eq!(rows.len(), 3);
        // With the worker advancing whole fields, the first repaint already
        // presents a completed field; the rows record the playing path.
        assert_eq!(rows[0][13], "Playing");
        assert!(rows[1][8].parse::<u64>().unwrap() > 0);
        assert_eq!(rows[1][11], rows[1][7]);
        assert_eq!(rows[2][13], "Playing");
    }

    #[test]
    fn late_overclock_repaint_keeps_fields_on_the_worker() {
        for (overclock, frame_generation) in [(1, false), (2, true)] {
            let scratch = ScratchDir::new("overclock-catchup");
            let mut cfg = Config::with_defaults();
            cfg.apply_library(scratch.0.clone());
            cfg.overclock = overclock;
            cfg.frame_generation = frame_generation;
            let mut app = GuiApp::with_state(cfg, State::new(None, None));
            app.state
                .power_on_bytes(retro3do_core::rom::IMAGE, None)
                .unwrap();
            app.state.deadline = Instant::now() - Duration::from_millis(100);
            let start = app.state.machine().cycles();

            let ctx = egui::Context::default();
            let mut frame = eframe::Frame::_new_kittest();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::ui(&mut app, ui, &mut frame);
            });
            output.textures_delta.clear();

            let (advance, _, worker_start, _) = app
                .playing_pipeline
                .as_mut()
                .unwrap()
                .wait(&mut app.state.runner)
                .unwrap();
            assert_eq!(worker_start, start);
            assert!(advance.unwrap().cycles > 0);
            assert_eq!(app.state.machine().overclock(), overclock);
        }
    }

    #[test]
    fn late_repaint_uses_the_host_budget_for_the_active_profile() {
        let fields_completed = |profile, elapsed| {
            let mut state = State::new(None, None);
            state.profile = profile;
            state
                .power_on_bytes(retro3do_core::rom::IMAGE, None)
                .unwrap();
            let boot = state.deadline;
            assert!((0..4000).any(|_| state.step_machine_at(boot).unwrap()));
            let before = state.machine().presentation_frames();
            let now = state.deadline + Duration::from_millis(100);
            let mut sample =
                RepaintSample::new(now, View::Playing, state.machine().cycles(), before);
            assert!(state
                .catch_up_regular_at(now, || elapsed, Some(&mut sample), false)
                .unwrap());
            assert!(state.deadline < now);
            assert_eq!(
                sample.fields,
                state.machine().presentation_frames() - before
            );
            (sample.fields, sample.exit)
        };
        assert!(fields_completed(Profile::Original, FIELD_INTERVAL).0 > 1);
        assert_eq!(
            fields_completed(Profile::Original, ORIGINAL_CATCH_UP_BUDGET),
            (1, CatchUpExit::HostBudget)
        );
        assert_eq!(
            fields_completed(Profile::Optimised, FIELD_INTERVAL),
            (1, CatchUpExit::HostBudget)
        );
    }

    #[test]
    fn sixty_hz_repaint_sustains_real_time_emulation() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("bundled BIOS powers on");
        let start = state.deadline;
        let mut completed = 0usize;
        for repaint in 1..=60 {
            let now = start + Duration::from_millis(repaint * 1000 / 60);
            completed += usize::from(
                state
                    .catch_up_regular_at(now, || Duration::ZERO, None, false)
                    .expect("catch-up advances"),
            );
        }
        let emulated = state.machine().cycles();
        assert!(
            emulated >= 12_000_000,
            "one simulated second at 60 Hz repaints must advance ~12.5M cycles, got {emulated}"
        );
        // The bundled ROM runs from ROM at 35 ticks a fetch, so its first
        // picture comes well after the first second.
        for repaint in 61..=1800 {
            if completed > 0 {
                break;
            }
            let now = start + Duration::from_millis(repaint * 1000 / 60);
            completed += usize::from(
                state
                    .catch_up_regular_at(now, || Duration::ZERO, None, false)
                    .expect("catch-up advances"),
            );
        }
        assert!(completed > 0, "sustained emulation must complete a frame");
    }

    #[test]
    fn faster_mode_runs_a_bounded_burst_every_repaint() {
        let mut state = State::new(None, None);
        state
            .power_on_bytes(retro3do_core::rom::IMAGE, None)
            .expect("bundled BIOS powers on");
        state.speed = Speed::Faster;
        let before = state.machine().cycles();
        state
            .catch_up_at(Instant::now())
            .expect("faster mode advances the machine");
        let advanced = state.machine().cycles() - before;
        assert!(
            advanced >= State::MAX_CATCHUP_QUANTA as u64 * QUANTUM_CYCLES,
            "Faster must run a burst per repaint, got {advanced} cycles"
        );
    }

    #[test]
    fn display_size_4_3_corrects_interlaced_woven_frames() {
        // Woven 320x480 interlaced 3DO frames have 2:1 non-square pixels and
        // must present at 4:3 (640x480), not 2:3 portrait (half-screen width).
        let woven = display_size_4_3(egui::vec2(320.0, 480.0));
        assert!((woven.x - 640.0).abs() < 1e-3);
        assert!((woven.y - 480.0).abs() < 1e-3);

        let progressive = display_size_4_3(egui::vec2(320.0, 240.0));
        assert!((progressive.x - 320.0).abs() < 1e-3);
        assert!((progressive.y - 240.0).abs() < 1e-3);
    }

    #[test]
    fn audio_levels_separate_a_live_mix_from_a_silent_one() {
        //! The whole point of this counter. Before the DSPP's input FIFO
        //! status words were implemented, the machine delivered millions of
        //! samples and every one of them was zero; "samples produced" read
        //! healthy throughout. A silent block and a loud one must not look
        //! the same here.
        assert_eq!(audio_levels(&[]), (0, 0), "nothing drained, nothing to say");

        let silence = [[0.0, 0.0]; 64];
        assert_eq!(
            audio_levels(&silence),
            (0, 0),
            "64 samples of pure silence are still silence"
        );

        // One channel alone is enough to count the frame.
        assert_eq!(audio_levels(&[[0.0, 0.5]]), (1, 500));
        assert_eq!(audio_levels(&[[0.5, 0.0]]), (1, 500));

        // The peak is a magnitude: a trough is as loud as a crest.
        assert_eq!(audio_levels(&[[-0.75, 0.0]]), (1, 750));

        // The loudest frame sets the peak, and every sounding frame counts.
        let mixed = [[0.0, 0.0], [0.1, -0.2], [0.9, 0.0], [0.0, 0.0]];
        assert_eq!(
            audio_levels(&mixed),
            (2, 900),
            "two frames carry signal; the peak is the 0.9"
        );

        // Anything past full scale reads as full scale rather than wrapping
        // the u16 or reporting a figure above 1000.
        assert_eq!(audio_levels(&[[9.0, 0.0]]), (1, 1000));
        assert_eq!(audio_levels(&[[-9.0, 0.0]]), (1, 1000));
    }
}
