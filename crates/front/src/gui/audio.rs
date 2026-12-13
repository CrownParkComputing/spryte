// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Desktop host playback fallback for a sustained shortfall in guest PCM.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

type Stereo = [f32; 2];

pub(super) const PCM_HZ: usize = retro3do_core::audio::clock::FZ1_PCM_HZ as usize;
pub(super) const START_RESERVE: usize = PCM_HZ * 75 / 1000;
const ACTIVATE_BELOW: usize = PCM_HZ * 60 / 1000;
const INPUT_TARGET: usize = PCM_HZ * 35 / 1000;
const WINDOW: Duration = Duration::from_millis(100);
const EARLY_WINDOW: Duration = Duration::from_millis(60);

#[derive(Default)]
pub(super) struct HostFallback {
    stretcher: Stretch,
    since: Option<Instant>,
    frames: usize,
    tempo: Option<f64>,
    healthy_windows: u8,
}

impl HostFallback {
    pub(super) fn clear(&mut self) {
        self.stretcher.clear();
        self.since = None;
        self.frames = 0;
        self.tempo = None;
        self.healthy_windows = 0;
    }

    pub(super) fn buffered(&self) -> bool {
        !self.stretcher.is_empty()
    }

    /// The tempo the stretcher is holding, when slowdown has it engaged.
    pub(super) fn tempo(&self) -> Option<f64> {
        self.tempo
    }

    /// Returns true when output should be read from the supplied scratch buffer.
    /// The direct path submits the source slice itself.
    pub(super) fn process(
        &mut self,
        now: Instant,
        source: &[Stereo],
        queued: usize,
        output: &mut Vec<Stereo>,
    ) -> bool {
        output.clear();
        if !source.is_empty() {
            self.observe_source(now, source.len(), queued);
        }

        let Some(tempo) = self.tempo else {
            if !self.buffered() {
                return false;
            }
            self.stretcher.push(source);
            self.stretcher
                .render(1.0, START_RESERVE.saturating_sub(queued), output);
            return true;
        };
        self.stretcher.push(source);
        // Correct for short-term source clock changes that would otherwise
        // accumulate in the input buffer as latency.
        let correction =
            (self.stretcher.buffered() as f64 - INPUT_TARGET as f64) / (PCM_HZ as f64 * 0.2);
        let tempo = (tempo + correction.clamp(-0.08, 0.08)).clamp(MIN_TEMPO, 0.999);
        self.stretcher
            .render(tempo, START_RESERVE.saturating_sub(queued), output);
        true
    }

    fn observe_source(&mut self, now: Instant, delivered: usize, queued: usize) {
        let Some(since) = self.since else {
            self.since = Some(now);
            return;
        };
        self.frames += delivered;
        let elapsed = now.saturating_duration_since(since);
        if elapsed < EARLY_WINDOW {
            return;
        }

        let ratio = self.frames as f64 / (elapsed.as_secs_f64() * PCM_HZ as f64);
        let low_reserve = queued.saturating_add(delivered) < ACTIVATE_BELOW;
        if elapsed < WINDOW && (self.tempo.is_some() || !low_reserve || ratio >= 0.85) {
            return;
        }

        self.frames = 0;
        self.since = Some(now);
        if self.tempo.is_some() {
            if ratio >= 0.975 {
                self.healthy_windows += 1;
            } else {
                self.healthy_windows = 0;
            }
            self.tempo = (self.healthy_windows < 2).then_some(ratio.clamp(MIN_TEMPO, 0.99));
        } else if ratio < 0.94 && low_reserve {
            self.tempo = Some(ratio.max(MIN_TEMPO));
            self.healthy_windows = 0;
        }
    }
}

const HOP: usize = PCM_HZ / 100;
const OVERLAP: usize = PCM_HZ / 200;
const SEARCH: usize = PCM_HZ * 3 / 1000;
const MAX_INPUT: usize = PCM_HZ * 120 / 1000;
const MIN_TEMPO: f64 = 0.45;

#[derive(Default)]
struct Stretch {
    input: VecDeque<Stereo>,
    cursor: f64,
    tail: Option<[Stereo; OVERLAP]>,
}

impl Stretch {
    fn is_empty(&self) -> bool {
        self.input.is_empty() && self.tail.is_none()
    }

    fn buffered(&self) -> usize {
        self.input
            .len()
            .saturating_sub(self.cursor.round() as usize)
    }

    fn clear(&mut self) {
        self.input.clear();
        self.cursor = 0.0;
        self.tail = None;
    }

    fn push(&mut self, frames: &[Stereo]) {
        let frames = &frames[frames.len().saturating_sub(MAX_INPUT)..];
        let discard = (self.input.len() + frames.len()).saturating_sub(MAX_INPUT);
        self.input.drain(..discard);
        self.cursor = (self.cursor - discard as f64).max(0.0);
        self.input.extend(frames.iter().copied());
    }

    /// Append at most `requested` output frames and return how many were appended.
    /// Pass 1.0 for raw output. A slowdown grain needs 15 ms of input and emits
    /// 10 ms of output, so the scheduler should start while the sink has reserve.
    fn render(&mut self, tempo: f64, requested: usize, output: &mut Vec<Stereo>) -> usize {
        let start = output.len();
        if tempo >= 1.0 {
            if let Some(tail) = self.tail.as_ref() {
                let Some(candidate) = self.aligned_start(OVERLAP) else {
                    return 0;
                };
                if requested < OVERLAP {
                    return 0;
                }
                Self::blend(tail, self.input.iter().skip(candidate), output);
                self.input.drain(..candidate + OVERLAP);
                self.tail = None;
                self.cursor = 0.0;
            }
            let remaining = requested - (output.len() - start);
            output.extend(self.input.drain(..remaining.min(self.input.len())));
        } else {
            let steps = requested / HOP;
            for _ in 0..steps {
                let Some(candidate) = self.aligned_start(HOP + OVERLAP) else {
                    break;
                };
                if let Some(tail) = self.tail.as_ref() {
                    Self::blend(tail, self.input.iter().skip(candidate), output);
                    output.extend(self.input.range(candidate + OVERLAP..candidate + HOP));
                } else {
                    output.extend(self.input.range(candidate..candidate + HOP));
                }
                self.tail = Some(std::array::from_fn(|index| {
                    self.input[candidate + HOP + index]
                }));
                // Keep the underlying tempo independent of alignment offsets.
                self.cursor += HOP as f64 * tempo.clamp(MIN_TEMPO, 1.0);
                let discard = (self.cursor.round() as usize).saturating_sub(SEARCH);
                self.input.drain(..discard);
                self.cursor -= discard as f64;
            }
        }
        output.len() - start
    }

    fn aligned_start(&self, required: usize) -> Option<usize> {
        let last = self.input.len().checked_sub(required)?;
        let nominal = self.cursor.round() as usize;
        let Some(tail) = self.tail.as_ref() else {
            return (nominal <= last).then_some(nominal);
        };
        let min = nominal.saturating_sub(SEARCH);
        if last < nominal {
            return None;
        }
        let max = last.min(nominal + SEARCH);

        let mut best = nominal;
        let mut best_score = self.score(nominal, nominal, tail);
        for candidate in (min..=max).step_by(4) {
            let score = self.score(candidate, nominal, tail);
            if score > best_score {
                best = candidate;
                best_score = score;
            }
        }
        for candidate in best.saturating_sub(3).max(min)..=(best + 3).min(max) {
            let score = self.score(candidate, nominal, tail);
            if score > best_score {
                best = candidate;
                best_score = score;
            }
        }
        Some(best)
    }

    fn score(&self, candidate: usize, nominal: usize, tail: &[Stereo; OVERLAP]) -> f32 {
        let mut dot = 0.0;
        let mut cost = 0.0;
        for index in (0..OVERLAP).step_by(4) {
            let [left, right] = self.input[candidate + index];
            let [old_left, old_right] = tail[index];
            dot += left * old_left + right * old_right;
            cost += left * left + right * right;
        }
        dot / (cost + 1.0e-9).sqrt() - candidate.abs_diff(nominal) as f32 * 1.0e-6
    }

    fn blend<'a>(
        tail: &[Stereo; OVERLAP],
        incoming: impl Iterator<Item = &'a Stereo>,
        output: &mut Vec<Stereo>,
    ) {
        for (index, (&[old_left, old_right], &[left, right])) in
            tail.iter().zip(incoming).enumerate()
        {
            let mix = index as f32 / (OVERLAP - 1) as f32;
            output.push([
                old_left + (left - old_left) * mix,
                old_right + (right - old_right) * mix,
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launches_raw_enters_fallback_and_recovers_on_uneven_clock() {
        for rate in [0.50, 0.78] {
            simulate_playback(rate);
        }
    }

    fn simulate_playback(slow_rate: f64) {
        let mut host = HostFallback::default();
        let origin = Instant::now();
        let signal: Vec<_> = (0..PCM_HZ * 11)
            .map(|n| {
                let p = n as f64 * std::f64::consts::TAU / PCM_HZ as f64;
                let left = (p * 233.0).sin() * 0.5 + (p * 1201.0).sin() * 0.1;
                [left as f32, left as f32 * -0.5]
            })
            .collect();
        let mut output = signal[..START_RESERVE].to_vec();
        let mut scratch = Vec::new();
        let mut consumed = 0;
        let mut source_position = output.len() as f64;
        let mut arrived = output.len();
        let mut activated = false;
        let delivery_ticks = [2, 3, 1, 3, 2, 1];
        let mut delivery = 0;
        let mut next_delivery = 2;
        for tick in 0..1000 {
            let rate = if (200..700).contains(&tick) {
                slow_rate
            } else {
                1.0
            };
            source_position += (PCM_HZ / 100) as f64 * rate;
            let arriving = if tick == next_delivery {
                delivery = (delivery + 1) % delivery_ticks.len();
                next_delivery += delivery_ticks[delivery];
                source_position.round() as usize
            } else {
                arrived
            };
            let source = &signal[arrived..arriving];
            let processed = host.process(
                origin + Duration::from_millis(tick * 10),
                source,
                output.len() - consumed,
                &mut scratch,
            );
            output.extend_from_slice(if processed { &scratch } else { source });
            arrived = arriving;
            activated |= host.tempo.is_some();
            assert!(
                output.len() - consumed >= PCM_HZ / 100,
                "underrun at tick {tick}, arrived {arrived}, buffer {}, queue {}, tempo {:?} ",
                host.stretcher.buffered(),
                output.len() - consumed,
                host.tempo
            );
            consumed += PCM_HZ / 100;
        }
        assert!(activated);
        assert!(output[..PCM_HZ * 2] == signal[..PCM_HZ * 2]);
        assert!(host.tempo.is_none());
        let pending = host.stretcher.buffered();
        assert!(pending < START_RESERVE, "excess latency after recovery");
        let submitted = arrived - pending;
        assert!(output[output.len() - 2048..] == signal[submitted - 2048..submitted]);
        assert!(output
            .iter()
            .all(|frame| (frame[1] + 0.5 * frame[0]).abs() < 1e-6));
        let worst = output
            .windows(2)
            .map(|pair| (pair[0][0] - pair[1][0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst < 0.052, "worst transient {worst}");
        host.clear();
        assert!(host.stretcher.is_empty());
    }
}
#[cfg(test)]
mod stretch_tests {
    use super::*;

    fn tone(n: usize) -> Stereo {
        let left = (n as f32 * (std::f32::consts::TAU * 440.0 / 44_100.0)).sin() * 0.8;
        [left, -0.5 * left]
    }

    #[test]
    fn passthrough_and_reset() {
        let mut stretch = Stretch::default();
        let signal: Vec<_> = (0..2_000).map(tone).collect();
        let mut output = Vec::new();
        stretch.push(&signal);
        assert_eq!(stretch.render(1.0, 200, &mut output), 200);
        assert_eq!(output, signal[..200]);
        stretch.render(0.78, HOP, &mut output);
        stretch.clear();
        output.clear();
        stretch.push(&signal[..200]);
        assert_eq!(stretch.render(1.0, 200, &mut output), 200);
        assert_eq!(output, signal[..200]);
    }

    #[test]
    fn bursty_slow_feeding_and_recovery_keep_pitch_phase_and_continuity() {
        let signal: Vec<_> = (0..44_100 * 10).map(tone).collect();
        let mut stretch = Stretch::default();
        let mut output = signal[..2205].to_vec(); // 50 ms already queued in SDL.
        let mut written = output.len();
        let mut heard = 0;
        let mut frames = Vec::new();
        for tick in 0..600 {
            let speed = if tick < 350 { 0.78 } else { 1.0 };
            // Irregular delivery every 10-30 ms, with no clock mismatch.
            let source_target = if tick < 350 {
                2205 + ((tick + 1) as f64 * HOP as f64 * 0.78) as usize
            } else {
                2205 + (350.0 * HOP as f64 * 0.78) as usize + (tick - 349) * HOP
            };
            if tick % 3 == 2 || tick == 350 {
                stretch.push(&signal[written..source_target]);
                written = source_target;
            }
            let queued = output.len() - heard;
            let needed = (HOP * 5).saturating_sub(queued);
            frames.clear();
            stretch.render(speed, needed, &mut frames);
            output.extend_from_slice(&frames);
            assert!(output.len() - heard >= HOP, "underrun at tick {tick}");
            heard += HOP;
        }
        let crossings = output[..heard]
            .windows(2)
            .filter(|pair| pair[0][0] <= 0.0 && pair[1][0] > 0.0)
            .count();
        assert!((crossings as f64 / 6.0 - 440.0).abs() < 2.0);
        assert!(output
            .iter()
            .all(|frame| (frame[1] + 0.5 * frame[0]).abs() < 1e-6));
        let max_step = output
            .windows(2)
            .map(|pair| (pair[0][0] - pair[1][0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_step < 0.065, "step: {max_step}");
        // Recovery returns complete raw source frames exactly, aside from its first overlap.
        let end = &output[output.len() - 512..];
        assert!(signal.windows(end.len()).any(|window| window == end));
    }
}
