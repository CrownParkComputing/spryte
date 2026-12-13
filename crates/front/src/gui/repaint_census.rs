// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::time::{Duration, Instant};

use super::app::View;

/// Exit selected by the regular-speed catch-up loop, in branch priority order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CatchUpExit {
    Deadline,
    FieldReady,
    AudioReserve,
    HostBudget,
    QuantumLimit,
    MachineError,
}

impl CatchUpExit {
    fn label(self) -> &'static str {
        match self {
            Self::Deadline => "deadline",
            Self::FieldReady => "field_ready",
            Self::AudioReserve => "audio_reserve",
            Self::HostBudget => "host_budget",
            Self::QuantumLimit => "quantum_limit",
            Self::MachineError => "machine_error",
        }
    }
}

pub(super) struct RepaintSample {
    pub started: Instant,
    pub view: View,
    pub guest_before: u64,
    pub guest_after: u64,
    pub mark_before: u64,
    pub mark_after: u64,
    pub fields: u64,
    pub mark_reset: bool,
    pub quanta: usize,
    pub exit: CatchUpExit,
    pub catch_up: Duration,
    pub drew_latest: bool,
}

impl RepaintSample {
    pub fn new(started: Instant, view: View, cycles: u64, mark: u64) -> Self {
        Self {
            started,
            view,
            guest_before: cycles,
            guest_after: cycles,
            mark_before: mark,
            mark_after: mark,
            fields: 0,
            mark_reset: false,
            quanta: 0,
            exit: CatchUpExit::Deadline,
            catch_up: Duration::ZERO,
            drew_latest: false,
        }
    }

    /// The publication counter restarts on guest reset. Count any publications
    /// in the new epoch without subtracting the old epoch's total.
    pub fn observe_publication(&mut self, mark: u64) {
        if let Some(delta) = mark.checked_sub(self.mark_after) {
            self.fields += delta;
        } else {
            self.fields += mark;
            self.mark_reset = true;
        }
        self.mark_after = mark;
    }
}

pub(super) struct RepaintCensus {
    output: BufWriter<File>,
    opened: Instant,
    last_flush: Instant,
    sequence: u64,
    last_guest: u64,
    last_mark: u64,
    last_presented: Option<u64>,
}

impl RepaintCensus {
    /// Opt in with a new CSV path. The default GUI opens no census file.
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("RETRO3DO_REPAINT_CENSUS")?;
        match Self::open(path) {
            Ok(census) => Some(census),
            Err(error) => {
                eprintln!("Could not create repaint census: {error}");
                None
            }
        }
    }

    pub fn open(path: impl AsRef<std::path::Path>) -> io::Result<Self> {
        let mut output =
            BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
        writeln!(
            output,
            "repaint,started_us,elapsed_us,catch_up_us,guest_cycles_before,guest_cycles_after,mark_before,mark_after,fields_completed,publication_reset,quanta,presented_latest_field,exit,view,queued_audio_bytes"
        )?;
        output.flush()?;
        let opened = Instant::now();
        Ok(Self {
            output,
            opened,
            last_flush: opened,
            sequence: 0,
            last_guest: 0,
            last_mark: 0,
            last_presented: None,
        })
    }

    pub fn write(
        &mut self,
        sample: RepaintSample,
        queued_audio_bytes: Option<usize>,
    ) -> io::Result<()> {
        let reset = sample.mark_reset
            || sample.guest_before < self.last_guest
            || sample.mark_before < self.last_mark;
        if reset {
            self.last_presented = None;
        }
        let mut presented = None;
        if sample.drew_latest
            && sample.mark_after != 0
            && self.last_presented != Some(sample.mark_after)
        {
            presented = Some(sample.mark_after);
            self.last_presented = presented;
        }
        self.sequence += 1;
        self.last_guest = sample.guest_after;
        self.last_mark = sample.mark_after;
        let ended = Instant::now();
        write!(
            self.output,
            "{},{},{},{},{},{},{},{},{},{},{},",
            self.sequence,
            sample
                .started
                .saturating_duration_since(self.opened)
                .as_micros(),
            ended.saturating_duration_since(sample.started).as_micros(),
            sample.catch_up.as_micros(),
            sample.guest_before,
            sample.guest_after,
            sample.mark_before,
            sample.mark_after,
            sample.fields,
            u8::from(reset),
            sample.quanta,
        )?;
        if let Some(mark) = presented {
            write!(self.output, "{mark}")?;
        }
        write!(self.output, ",{},{:?},", sample.exit.label(), sample.view)?;
        if let Some(bytes) = queued_audio_bytes {
            write!(self.output, "{bytes}")?;
        }
        self.output.write_all(b"\n")?;
        // Preserve the timed portion of external replays even if the harness
        // terminates the GUI after the last guest-cycle milestone.
        if ended.duration_since(self.last_flush) >= Duration::from_secs(1) {
            self.output.flush()?;
            self.last_flush = ended;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn repaint_census_counts_latest_draw_once_and_reuses_mark_after_reset() {
        let path = std::env::temp_dir().join(format!(
            "retro3do-repaint-census-{}.csv",
            std::process::id()
        ));
        let mut census = RepaintCensus::open(&path).unwrap();
        let started = Instant::now();

        let mut sample = RepaintSample::new(started, View::Playing, 100, 4);
        sample.observe_publication(6);
        sample.observe_publication(7);
        sample.guest_after = 130;
        sample.quanta = 4;
        sample.exit = CatchUpExit::HostBudget;
        sample.drew_latest = true;
        census.write(sample, Some(0)).unwrap();

        let mut sample = RepaintSample::new(started, View::Playing, 130, 7);
        sample.drew_latest = true;
        census.write(sample, None).unwrap();

        let mut sample = RepaintSample::new(started, View::Playing, 130, 7);
        sample.observe_publication(8);
        census.write(sample, None).unwrap();

        let mut sample = RepaintSample::new(started, View::Playing, 130, 8);
        sample.observe_publication(0);
        sample.observe_publication(7);
        sample.drew_latest = true;
        census.write(sample, Some(42)).unwrap();
        drop(census);

        let output = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        let rows: Vec<_> = output
            .lines()
            .skip(1)
            .map(|row| row.split(',').collect::<Vec<_>>())
            .collect();
        assert_eq!(
            &rows[0][8..],
            ["3", "0", "4", "7", "host_budget", "Playing", "0"]
        );
        assert_eq!(
            &rows[1][8..],
            ["0", "0", "0", "", "deadline", "Playing", ""]
        );
        assert_eq!(
            &rows[2][8..],
            ["1", "0", "0", "", "deadline", "Playing", ""]
        );
        assert_eq!(
            &rows[3][8..],
            ["7", "1", "0", "7", "deadline", "Playing", "42"]
        );
    }
}
