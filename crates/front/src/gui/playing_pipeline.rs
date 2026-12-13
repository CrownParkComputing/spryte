// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use retro3do_core::profile::Profile;

use crate::gui::config::Overdrive;
use crate::shell::{Advance, Machine, Runner};

/// One completed field's picture, copied out of the machine so the display
/// can show it while the worker already holds the machine for the next.
#[derive(Clone)]
pub(crate) struct FieldCopy {
    pub mark: u64,
    pub mode: retro3do_core::enhance::resolution::OutputMode,
    pub height: usize,
    pub pixels: Vec<[u8; 3]>,
    pub repeats_rows: bool,
}

pub(super) struct Completed {
    pub fields: Vec<FieldCopy>,
    pub runner: Runner,
    pub report: Result<Advance, String>,
    pub mark_before: u64,
    pub cycles_before: u64,
    pub worked: Duration,
}

/// A single outstanding guest quantum overlaps desktop presentation. The
/// main thread takes back the live runner before handling the next UI event.
pub(super) struct PlayingPipeline {
    send: Option<SyncSender<(Runner, u32, Option<egui::Context>)>>,
    harvested: Vec<FieldCopy>,
    receive: Receiver<Completed>,
    thread: Option<JoinHandle<()>>,
    spare: Option<Runner>,
}

impl PlayingPipeline {
    /// The worker is the standard playing pipeline: one guest quantum runs
    /// overlapped with desktop presentation instead of serialising behind it.
    pub(super) fn spawn_always() -> Option<Self> {
        Self::spawn()
    }

    fn spawn() -> Option<Self> {
        let (send, receive) = mpsc::sync_channel::<(Runner, u32, Option<egui::Context>)>(1);
        let (return_runner, receive_result) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("retro3do-playing".into())
            .spawn(move || {
                while let Ok((mut runner, want, repaint)) = receive.recv() {
                    let began = Instant::now();
                    let mark_before = runner.machine.presentation_frames();
                    let cycles_before = runner.machine.cycles();
                    // One field, not one quantum: a 10 ms quantum is only
                    // sixty percent of a field, so overlapping a single one
                    // still serialised half the machine's work behind the
                    // present. Bounded at three quanta (30 guest ms): the
                    // field boundary is never further away than that.
                    let mut fields = Vec::new();
                    let report = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let mut total = crate::shell::Advance {
                            cycles: 0,
                            frame_complete: false,
                        };
                        // `want` fields per batch: the display is fed from
                        // the copies, so the worker can bank a field ahead
                        // instead of waiting on a repaint between each.
                        let mut done = 0;
                        for _ in 0..3 * want {
                            let step = runner.advance()?;
                            total.cycles += step.cycles;
                            total.frame_complete |= step.frame_complete;
                            if step.frame_complete {
                                let repeats_rows =
                                    runner.machine.presentation_repeats_native_rows();
                                let mark = runner.machine.presentation_frames();
                                if let Some(frame) = runner.machine.presentation_picture() {
                                    fields.push(FieldCopy {
                                        mark,
                                        mode: frame.mode,
                                        height: frame.height,
                                        pixels: frame.pixels.to_vec(),
                                        repeats_rows,
                                    });
                                }
                                done += 1;
                                if done == want {
                                    break;
                                }
                            }
                        }
                        Ok(total)
                    }))
                    .unwrap_or_else(|_| Err("playing worker failed".into()));
                    let worked = began.elapsed();
                    if return_runner
                        .send(Completed {
                            fields,
                            runner,
                            report,
                            mark_before,
                            cycles_before,
                            worked,
                        })
                        .is_err()
                    {
                        return;
                    }
                    if let Some(ctx) = repaint {
                        ctx.request_repaint();
                    }
                }
            })
            .ok()?;
        Some(Self {
            send: Some(send),
            receive: receive_result,
            thread: Some(thread),
            spare: Some(Runner::new(Profile::Original)),
            harvested: Vec::new(),
        })
    }

    /// The pictures of the fields the last harvested batch completed.
    pub(super) fn take_fields(&mut self) -> Vec<FieldCopy> {
        std::mem::take(&mut self.harvested)
    }

    /// Hand the machine to the worker for `fields` whole fields.
    #[cfg(test)]
    pub(super) fn start(&mut self, runner: &mut Runner) {
        self.start_fields(runner, 1, None);
    }

    pub(super) fn start_fields(
        &mut self,
        runner: &mut Runner,
        fields: u32,
        repaint: Option<egui::Context>,
    ) {
        let Some(spare) = self.spare.take() else {
            return;
        };
        let Some(send) = &self.send else {
            self.spare = Some(spare);
            return;
        };
        if let Err(error) = send.send((std::mem::replace(runner, spare), fields.max(1), repaint)) {
            self.spare = Some(std::mem::replace(runner, error.0 .0));
        }
    }

    /// A batch is outstanding: the worker holds the live machine, so the
    /// runner visible to the UI is the inert spare and must not be stepped.
    pub(super) fn is_busy(&self) -> bool {
        self.spare.is_none()
    }

    pub(super) fn wait(
        &mut self,
        runner: &mut Runner,
    ) -> Option<(Result<Advance, String>, u64, u64, Duration)> {
        if self.spare.is_some() {
            return None;
        }
        let completed = self.receive.recv().ok()?;
        self.spare = Some(std::mem::replace(runner, completed.runner));
        self.harvested.extend(completed.fields);
        Some((
            completed.report,
            completed.mark_before,
            completed.cycles_before,
            completed.worked,
        ))
    }
}

impl PlayingPipeline {
    /// Non-blocking harvest: a repaint must never stall behind a batch that
    /// is still running — presenting the previous field once is invisible,
    /// blocking the UI thread behind emulation is the 40 fps pattern.
    pub(super) fn try_wait(
        &mut self,
        runner: &mut Runner,
    ) -> Option<(Result<Advance, String>, u64, u64, Duration)> {
        if self.spare.is_some() {
            return None;
        }
        let completed = self.receive.try_recv().ok()?;
        self.spare = Some(std::mem::replace(runner, completed.runner));
        self.harvested.extend(completed.fields);
        Some((
            completed.report,
            completed.mark_before,
            completed.cycles_before,
            completed.worked,
        ))
    }
}

impl Drop for PlayingPipeline {
    fn drop(&mut self) {
        self.send.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Pace queued pictures independently of worker batch boundaries and UI repaint rate.
#[derive(Default)]
pub(super) struct OverdrivePacer {
    pub target: Overdrive,
    next: Option<Instant>,
}

impl OverdrivePacer {
    // NTSC scan-out alternates 262 and 263 lines, with 1,560 ticks per
    // line at 24,545,400 Hz. Match its mean so the queue does not drift.
    const FIELD: Duration = Duration::from_nanos(16_683_370);
    const REPAINT_LEAD: Duration = Duration::from_millis(2);

    pub(super) fn ready(&mut self, now: Instant, queued: usize) -> bool {
        let interval = match self.target {
            Overdrive::Off => return true,
            Overdrive::Fps30 => Self::FIELD * 2,
            Overdrive::Fps60 => Self::FIELD,
        };
        if queued == 0 || (self.next.is_none() && queued < 2) {
            return false;
        }
        let due = self.next.unwrap_or(now);
        if now + Self::REPAINT_LEAD < due {
            return false;
        }
        // Keep the clock phase across repaint jitter. Rebase after a long
        // stall so the display does not burst through missed slots.
        self.next = Some(if now.saturating_duration_since(due) >= interval {
            now + interval
        } else {
            due + interval
        });
        true
    }

    pub(super) fn repaint_delay(&self, now: Instant) -> Option<Duration> {
        self.next
            .map(|due| due.saturating_duration_since(now + Self::REPAINT_LEAD))
    }
}

/// Hold fields for look-ahead and fill repeated scans between game pictures.
///
/// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
#[derive(Default)]
pub(crate) struct FrameGen {
    held: std::collections::VecDeque<FieldCopy>,
    /// How many consecutive fields have shown the held picture.
    run: usize,
    scratch: crate::framegen::Scratch,
}

/// Largest picture generated, in pixels: native 320x240 with room for a
/// little more; scaled-up internal pictures pass through untouched.
const MAX_GENERATED_PIXELS: usize = 512 * 480;

impl FrameGen {
    pub(crate) const OVERDRIVE_LOOKAHEAD: usize = 5;

    /// Take the next field of the stream; pushes the fields now ready to
    /// show (the previous one, possibly interpolated) onto `out`.
    pub(crate) fn push(
        &mut self,
        field: FieldCopy,
        out: &mut std::collections::VecDeque<FieldCopy>,
    ) {
        self.push_buffered(field, 1, out);
    }

    pub(crate) fn push_buffered(
        &mut self,
        field: FieldCopy,
        lookahead: usize,
        out: &mut std::collections::VecDeque<FieldCopy>,
    ) {
        let mut repeats = false;
        if let Some(mut held) = self.held.pop_back() {
            let consecutive = held.mark.wrapping_add(1) == field.mark
                && held.mode == field.mode
                && held.height == field.height
                && held.repeats_rows == field.repeats_rows;
            repeats = consecutive && held.pixels == field.pixels;
            if consecutive
                && !repeats
                && (2..=lookahead + 1).contains(&self.run)
                && held.height > 0
                && held.pixels.len() == field.pixels.len()
                && field.pixels.len() <= MAX_GENERATED_PIXELS
                && held.pixels.len().is_multiple_of(held.height)
            {
                let width = held.pixels.len() / held.height;
                // Reject cuts before replacing any of the repeated pictures.
                if let Some(motion) = crate::framegen::prepare_motion(
                    &held.pixels,
                    &field.pixels,
                    width,
                    held.height,
                    &mut self.scratch,
                )
                .filter(|motion| motion.quality.mean_zero_sad <= crate::framegen::CUT_MEAN_SAD)
                {
                    let first_repeat = self.held.len() - (self.run - 2);
                    for (index, repeat) in self.held.range_mut(first_repeat..).enumerate() {
                        let weight = (((index + 1) * 256 + self.run / 2) / self.run) as i32;
                        motion.render(
                            &held.pixels,
                            &field.pixels,
                            weight,
                            &self.scratch,
                            &mut repeat.pixels,
                        );
                    }
                    let mut made = Vec::new();
                    let weight = (((self.run - 1) * 256 + self.run / 2) / self.run) as i32;
                    motion.render(
                        &held.pixels,
                        &field.pixels,
                        weight,
                        &self.scratch,
                        &mut made,
                    );
                    held.pixels = made;
                }
            }
            self.held.push_back(held);
        }
        self.run = if repeats {
            self.run.saturating_add(1)
        } else {
            1
        };
        self.held.push_back(field);
        if self.held.len() > lookahead {
            out.extend(self.held.pop_front());
        }
    }

    /// True while a field is held back awaiting one picture of look-ahead.
    pub(crate) fn is_holding(&self) -> bool {
        !self.held.is_empty()
    }

    pub(crate) fn held_fields(&self) -> usize {
        self.held.len()
    }

    /// Release the held field unchanged (frame generation turned off, or the
    /// machine stopped) and forget the cadence, so the next stream starts its
    /// count of repeated pictures from scratch.
    pub(crate) fn flush(&mut self, out: &mut std::collections::VecDeque<FieldCopy>) {
        out.append(&mut self.held);
        self.run = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overdrive_paces_a_batched_queue_at_both_rates() {
        let now = Instant::now();
        for (target, period) in [
            (Overdrive::Fps30, OverdrivePacer::FIELD * 2),
            (Overdrive::Fps60, OverdrivePacer::FIELD),
        ] {
            let mut pacer = OverdrivePacer { target, next: None };
            assert!(!pacer.ready(now, 1));
            assert!(pacer.ready(now, 3));
            assert!(!pacer.ready(now + period / 2, 2));
            assert!(pacer.ready(now + period + Duration::from_millis(1), 2));
            assert!(pacer.ready(now + period * 2, 1));
            assert!(!pacer.ready(now + period * 3, 0));
            assert!(pacer.ready(now + period * 5, 3));
            assert!(!pacer.ready(now + period * 5, 2));
            assert!(pacer.ready(now + period * 6, 2));
        }
    }

    /// Construct a tiny uniform test field with mark `mark` and grey `value`.
    fn field(mark: u64, value: u8) -> FieldCopy {
        FieldCopy {
            mark,
            mode: retro3do_core::enhance::resolution::OutputMode {
                width: 16,
                vdl_480res: false,
                vdl_640sc: false,
            },
            height: 8,
            pixels: vec![[value; 3]; 16 * 8],
            repeats_rows: false,
        }
    }

    /// A 30 fps stream A A B B C C comes out one field late, with the second
    /// scan of A and B replaced by in-betweens and everything else intact.
    ///
    /// The pictures differ by a motion-sized step, not by a cut: a pair the
    /// scene-cut guard reads as two different scenes is passed through.
    #[test]
    fn frame_generation_delays_one_field_and_fills_second_scans() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        for (mark, value) in [(1, 0), (2, 0), (3, 20), (4, 20), (5, 40), (6, 40)] {
            fg.push(field(mark, value), &mut out);
        }
        assert!(fg.is_holding());
        let shown: Vec<(u64, u8)> = out.iter().map(|f| (f.mark, f.pixels[0][0])).collect();
        assert_eq!(shown, vec![(1, 0), (2, 10), (3, 20), (4, 30), (5, 40)]);
        fg.flush(&mut out);
        assert!(!fg.is_holding());
        assert_eq!(out.len(), 6);
    }

    /// A field carrying `pixels`, `height` rows tall and mark `mark`, with
    /// every row identical so it is read as a doubled pair.
    fn doubled_field(mark: u64, pixels: &[[u8; 3]], width: usize) -> FieldCopy {
        let mut rows = Vec::with_capacity(pixels.len() * 2);
        for row in pixels.chunks_exact(width) {
            rows.extend_from_slice(row);
            rows.extend_from_slice(row);
        }
        FieldCopy {
            mark,
            mode: retro3do_core::enhance::resolution::OutputMode {
                width: width as u16,
                vdl_480res: false,
                vdl_640sc: false,
            },
            height: pixels.len() * 2 / width,
            pixels: rows,
            repeats_rows: false,
        }
    }

    /// A textured 32x16 picture with one bright square at column `at`.
    ///
    /// The square is small on purpose: frame generation judges a pair by the
    /// mean luma difference over the whole picture, and a large moving object
    /// would push a mere motion past the scene-cut threshold.
    fn scene(at: usize) -> Vec<[u8; 3]> {
        let (w, h) = (32, 16);
        let mut p = vec![[0u8; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 7 + y * 13) % 40) as u8;
                p[y * w + x] = [v, v, v];
            }
        }
        for y in 6..10 {
            for x in at..at + 4 {
                p[y * w + x] = [250, 120, 30];
            }
        }
        p
    }

    /// A picture unrelated to `scene`: a different tone and a different square.
    fn other_scene() -> Vec<[u8; 3]> {
        let (w, h) = (32, 16);
        let mut p = vec![[0u8; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let v = (200 + (x * 5 + y * 3) % 40) as u8;
                p[y * w + x] = [v, v, v];
            }
        }
        for y in 2..14 {
            for x in 2..10 {
                p[y * w + x] = [10, 200, 90];
            }
        }
        p
    }

    /// A hard cut inside a doubled pair is shown as the field the game drew:
    /// an in-between between two different scenes is a double exposure.
    #[test]
    fn frame_generation_passes_a_cut_through_uninterpolated() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        let second = doubled_field(2, &scene(10), 32);
        fg.push(doubled_field(1, &scene(10), 32), &mut out);
        fg.push(second.clone(), &mut out);
        fg.push(doubled_field(3, &other_scene(), 32), &mut out);
        fg.flush(&mut out);
        let marks: Vec<u64> = out.iter().map(|f| f.mark).collect();
        assert_eq!(marks, vec![1, 2, 3]);
        assert_eq!(
            out[1].pixels, second.pixels,
            "a cut is shown as the game drew it, not as a blend"
        );
    }

    /// The same pair with motion instead of a cut is filled: the guard lets it
    /// through and the second scan is replaced by a picture of its own.
    ///
    /// The quality of that picture is `framegen.rs`'s own business and is
    /// measured against real captures by `framegen_check`; what is checked here
    /// is only that a motion-sized step is not mistaken for a cut.
    #[test]
    fn frame_generation_interpolates_motion_inside_a_pair() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        let first = doubled_field(1, &scene(10), 32);
        let second = doubled_field(2, &scene(10), 32);
        fg.push(first.clone(), &mut out);
        fg.push(second.clone(), &mut out);
        fg.push(doubled_field(3, &scene(18), 32), &mut out);
        fg.flush(&mut out);
        let marks: Vec<u64> = out.iter().map(|f| f.mark).collect();
        assert_eq!(marks, vec![1, 2, 3]);
        assert_ne!(
            out[1].pixels, first.pixels,
            "a motion-sized step is not passed through"
        );
        assert_ne!(out[1].pixels, second.pixels);
    }

    /// A picture larger than the largest one generated is passed through
    /// however good the cadence looks.
    #[test]
    fn frame_generation_leaves_too_large_a_picture_alone() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        let oversized = |mark: u64, value: u8| FieldCopy {
            mark,
            mode: retro3do_core::enhance::resolution::OutputMode {
                width: 512,
                vdl_480res: false,
                vdl_640sc: false,
            },
            // 482 rows of 512 pixels: past the limit, in whole rows.
            height: 482,
            pixels: vec![[value; 3]; 512 * 482],
            repeats_rows: false,
        };
        let first = oversized(1, 9);
        let mut other = oversized(2, 9);
        other.pixels[0] = [0, 0, 0];
        fg.push(first.clone(), &mut out);
        fg.push(oversized(2, 9), &mut out);
        fg.push(other.clone(), &mut out);
        fg.flush(&mut out);
        assert_eq!(out.len(), 3);
        // The second scan is the one that would have been replaced, and the
        // size guard left it exactly as the game drew it.
        assert_eq!(out[1].pixels, first.pixels);
        assert_eq!(out[2].pixels, other.pixels);
    }

    /// Fields that do not fit each other are passed through rather than
    /// interpolated, however good the cadence looks.
    #[test]
    fn frame_generation_leaves_mismatched_fields_alone() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        let first = doubled_field(1, &scene(10), 32);
        fg.push(first.clone(), &mut out);
        fg.push(doubled_field(2, &scene(10), 32), &mut out);
        // The next field holds the same number of pixels at half the width,
        // so its rows do not line up with the held one.
        fg.push(doubled_field(3, &scene(18), 16), &mut out);
        fg.flush(&mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1].pixels, first.pixels);
        assert!(!fg.is_holding());
    }

    /// Frame generation turned off mid-pair releases the held field exactly as
    /// the game drew it, and the next stream starts its count from scratch.
    #[test]
    fn frame_generation_releases_the_held_field_when_turned_off_mid_pair() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        let first = doubled_field(1, &scene(10), 32);
        let second = doubled_field(2, &scene(10), 32);
        fg.push(first.clone(), &mut out);
        fg.push(second.clone(), &mut out);
        assert!(fg.is_holding());
        fg.flush(&mut out);
        assert!(!fg.is_holding());
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0].pixels, first.pixels,
            "the held field is released unchanged"
        );
        assert_eq!(out[1].pixels, second.pixels);
        // The cadence restarted: a pair of the next stream is filled again.
        fg.push(doubled_field(4, &scene(10), 32), &mut out);
        fg.push(doubled_field(5, &scene(10), 32), &mut out);
        fg.push(doubled_field(6, &scene(18), 32), &mut out);
        fg.flush(&mut out);
        assert_eq!(out.len(), 5);
        assert_ne!(out[3].pixels, second.pixels, "the new stream interpolates");
    }

    /// A picture that comes back on its own is not a doubled pair: nothing is
    /// invented between fields the game drew separately.
    #[test]
    fn frame_generation_leaves_an_isolated_repeat_alone() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        for (mark, value) in [(1, 0), (2, 100), (3, 0), (4, 100)] {
            fg.push(field(mark, value), &mut out);
        }
        fg.flush(&mut out);
        let shown: Vec<u8> = out.iter().map(|f| f.pixels[0][0]).collect();
        assert_eq!(shown, vec![0, 100, 0, 100]);
    }

    /// A picture held for three fields is not a 30 fps pair: left alone.
    #[test]
    fn frame_generation_leaves_other_cadences_alone() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        for (mark, value) in [(1, 0), (2, 0), (3, 0), (4, 100)] {
            fg.push(field(mark, value), &mut out);
        }
        let shown: Vec<u8> = out.iter().map(|f| f.pixels[0][0]).collect();
        assert_eq!(shown, vec![0, 0, 0]);
    }

    #[test]
    fn overdrive_frame_generation_fills_each_repeat_of_a_six_field_hold() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        for mark in 1..=7 {
            fg.push_buffered(
                field(mark, if mark < 7 { 0 } else { 48 }),
                FrameGen::OVERDRIVE_LOOKAHEAD,
                &mut out,
            );
        }
        assert_eq!(out.len(), 2);
        fg.flush(&mut out);
        let shown: Vec<_> = out.iter().map(|f| (f.mark, f.pixels[0][0])).collect();
        assert_eq!(
            shown,
            vec![(1, 0), (2, 8), (3, 16), (4, 24), (5, 32), (6, 40), (7, 48)]
        );
    }

    #[test]
    fn frame_generation_restarts_after_a_missing_field() {
        let mut fg = FrameGen::default();
        let mut out = std::collections::VecDeque::new();
        for (mark, value) in [(1, 0), (2, 0), (4, 20), (5, 20), (6, 40)] {
            fg.push(field(mark, value), &mut out);
        }
        let shown: Vec<u8> = out.iter().map(|f| f.pixels[0][0]).collect();
        assert_eq!(shown, vec![0, 0, 20, 30]);
    }

    use retro3do_core::pbus::{ControlPad, Report, Stick};

    #[test]
    fn bounded_handoff_preserves_cpu_pictures_and_audio_across_reordered_host_calls() {
        let boot = || {
            let mut runner = Runner::new(Profile::Original);
            runner.machine.load_rom(retro3do_core::rom::IMAGE).unwrap();
            runner.machine.reset();
            runner
        };
        let mut direct = boot();
        let mut threaded = boot();
        let mut pipeline = PlayingPipeline::spawn().unwrap();
        let mut publications = 0;
        let mut audio_count = 0;
        let mut left_audio = Vec::new();
        let mut right_audio = Vec::new();
        // Long enough for the bundled ROM, run from ROM at 35 ticks a
        // fetch, to publish more than one picture.
        for tick in 0..3000 {
            let pad = ControlPad {
                a: tick % 8 < 4,
                stick: if tick % 32 < 16 {
                    Stick::Left
                } else {
                    Stick::Right
                },
                ..Default::default()
            };
            let reports = [pad.report(), Report::no_device()];
            direct.machine.load_pad_reports(&reports).unwrap();
            threaded.machine.load_pad_reports(&reports).unwrap();
            let cycles_before = threaded.machine.cycles();
            pipeline.start(&mut threaded);
            pipeline.start(&mut threaded);
            // The worker now advances a whole field (up to three quanta,
            // breaking at the frame boundary); the direct comparison does
            // the same so the two machines stay cycle-identical.
            let mut expected = crate::shell::Advance {
                cycles: 0,
                frame_complete: false,
            };
            for _ in 0..3 {
                let step = direct.advance().unwrap();
                expected.cycles += step.cycles;
                expected.frame_complete |= step.frame_complete;
                if step.frame_complete {
                    break;
                }
            }
            let (actual, _, transferred_at, _) = pipeline.wait(&mut threaded).unwrap();
            assert_eq!(actual.unwrap(), expected);
            assert_eq!(transferred_at, cycles_before);
            assert_eq!(threaded.machine.cycles(), direct.machine.cycles());
            assert_eq!(
                threaded.machine.program_counter(),
                direct.machine.program_counter()
            );
            assert!(pipeline.wait(&mut threaded).is_none());
            if expected.frame_complete {
                for (a, b) in [
                    (direct.machine.picture(), threaded.machine.picture()),
                    (
                        direct.machine.presentation_picture(),
                        threaded.machine.presentation_picture(),
                    ),
                ] {
                    match (a, b) {
                        (Some(a), Some(b)) => {
                            assert_eq!((a.mode, a.height), (b.mode, b.height));
                            assert_eq!(a.pixels, b.pixels);
                        }
                        (None, None) => (),
                        _ => panic!("field availability changed"),
                    }
                }
                publications += 1;
            }
            left_audio.clear();
            right_audio.clear();
            direct.drain_audio(&mut left_audio);
            threaded.drain_audio(&mut right_audio);
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&left_audio),
                bytemuck::cast_slice::<_, u8>(&right_audio)
            );
            audio_count += left_audio.len();
        }
        assert!(publications > 1);
        assert!(audio_count > 0);
    }
}
