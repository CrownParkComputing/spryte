// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Per-chip debug window: live counters, totals, per-second rates, reset.
//!
//! Everything shown here is host instrumentation. Reading it never feeds
//! the machine, so the window cannot change emulated behaviour or timing;
//! the equality proof lives in `shell`'s tests.

use std::time::Instant;

use eframe::egui;
use retro3do_core::counters::Statistics;

use crate::gui::app::TEXT_DIM;

/// Host-side instrumentation the core cannot own: samples pushed towards
/// the audio device and frame uploads towards the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// Stereo frames drained from the machine and accepted by the stream.
    pub audio_samples: u64,
    /// Of those, how many were not silence. A machine that is producing
    /// samples but no sound reads as a large `audio_samples` beside a
    /// `audio_nonzero` of zero, which is exactly what an unimplemented
    /// input-FIFO status word looked like.
    pub audio_nonzero: u64,
    /// The loudest sample seen since the counters were last reset, in
    /// thousandths of full scale. Cleared by Reset, not subtracted.
    pub audio_peak: u16,
    /// Stereo frames the machine produced but the stream did not accept.
    pub audio_rejected: u64,
    /// Machine pictures uploaded to a presentation texture.
    pub frames_uploaded: u64,
    /// Completed machine pictures never uploaded (conversion/scaler refusal).
    pub frames_refused: u64,
}

impl Host {
    fn since(&self, baseline: &Host) -> Host {
        Host {
            audio_samples: self.audio_samples.saturating_sub(baseline.audio_samples),
            audio_nonzero: self.audio_nonzero.saturating_sub(baseline.audio_nonzero),
            // A peak is not a tally: the loudest sample since the reset is
            // the figure wanted, so it passes through rather than
            // subtracting.
            audio_peak: self.audio_peak,
            audio_rejected: self.audio_rejected.saturating_sub(baseline.audio_rejected),
            frames_uploaded: self
                .frames_uploaded
                .saturating_sub(baseline.frames_uploaded),
            frames_refused: self.frames_refused.saturating_sub(baseline.frames_refused),
        }
    }
}

/// Per-second rates, recomputed once per repaint while the window is open.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rates {
    pub instructions: f64,
    pub cycles: f64,
    pub cels: f64,
    pub pixels: f64,
    pub timer_ticks: f64,
    pub interrupts: f64,
    pub xbus: f64,
    pub dsp_instructions: f64,
    pub audio_samples: f64,
    pub frames: f64,
    pub drive_bytes: f64,
}

/// Debug window state. `open` starts false: the window is opt-in from the
/// View menu or F10, and all formatting work happens only while it is open.
#[derive(Default)]
pub struct DebugWindow {
    pub open: bool,
    /// Host counters, incremented whether or not the window is open.
    pub host: Host,
    baseline: Statistics,
    host_baseline: Host,
    last: Option<(Instant, Statistics, Host)>,
    rates: Rates,
    /// Machine frame count at the last counted upload, so repainting the
    /// same frame is not counted as a new presentation.
    pub frame_mark: u64,
}

impl DebugWindow {
    /// Zero the visible totals: later counts are shown relative to now.
    /// The machine's own counters keep running; only this baseline moves.
    pub fn reset(&mut self, statistics: Statistics) {
        self.baseline = statistics;
        self.host_baseline = self.host;
        // The peak is a high-water mark, so Reset has to lower the mark
        // itself; moving the baseline would leave the old peak standing.
        self.host.audio_peak = 0;
    }

    fn refresh_rates(&mut self, statistics: Statistics) {
        let now = Instant::now();
        if let Some((then, prev, prev_host)) = self.last.replace((now, statistics, self.host)) {
            let seconds = now.duration_since(then).as_secs_f64();
            if seconds > 0.0 {
                let rate = |after: u64, before: u64| after.saturating_sub(before) as f64 / seconds;
                self.rates = Rates {
                    instructions: rate(statistics.cpu.instructions, prev.cpu.instructions),
                    cycles: rate(statistics.cycles, prev.cycles),
                    cels: rate(statistics.madam.cels, prev.madam.cels),
                    pixels: rate(statistics.madam.pixels, prev.madam.pixels),
                    timer_ticks: rate(statistics.clio.timer_ticks, prev.clio.timer_ticks),
                    interrupts: rate(
                        statistics.clio.interrupts_raised,
                        prev.clio.interrupts_raised,
                    ),
                    xbus: rate(statistics.xbus.transactions, prev.xbus.transactions),
                    dsp_instructions: rate(statistics.dsp.instructions, prev.dsp.instructions),
                    audio_samples: rate(self.host.audio_samples, prev_host.audio_samples),
                    frames: rate(self.host.frames_uploaded, prev_host.frames_uploaded),
                    drive_bytes: rate(statistics.drive.bytes, prev.drive.bytes),
                };
            }
        }
    }

    /// Draw the window when open. Called once per repaint; all formatting
    /// is inside the open check, so a closed window costs one branch.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        statistics: Statistics,
        program_counter: u32,
        stopped: Option<String>,
    ) {
        if !self.open {
            return;
        }
        self.refresh_rates(statistics);
        let stats = statistics.since(&self.baseline);
        let host = self.host.since(&self.host_baseline);
        let rates = self.rates;
        let mut open = self.open;
        egui::Window::new("Debug")
            .open(&mut open)
            .default_width(420.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    section(ui, "ARM60 — CPU");
                    row(
                        ui,
                        "instructions",
                        stats.cpu.instructions,
                        rates.instructions,
                    );
                    row(ui, "cycles", stats.cycles, rates.cycles);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("PC").color(TEXT_DIM));
                        ui.label(format!("{program_counter:#010x}"));
                        ui.separator();
                        ui.label(egui::RichText::new("state").color(TEXT_DIM));
                        ui.label(stopped.as_deref().unwrap_or("running"));
                    });

                    section(ui, "MADAM — cel engine");
                    row(ui, "cels processed", stats.madam.cels, rates.cels);
                    row(ui, "pixels rasterised", stats.madam.pixels, rates.pixels);
                    let r = &stats.madam.refusals;
                    ui.label(
                        egui::RichText::new(format!("refusals: {} total", r.total()))
                            .color(TEXT_DIM),
                    );
                    refusal(ui, "PairedSource/other pipeline", r.other);
                    refusal(ui, "MissingRegisters", r.missing_registers);
                    refusal(ui, "ArithmeticOverflow", r.arithmetic_overflow);
                    refusal(ui, "ParallelEngines", r.parallel_engines);
                    refusal(ui, "MunkeeOnly", r.munkee_only);
                    refusal(ui, "InvalidHeight", r.invalid_height);
                    refusal(ui, "MissingCel", r.missing_cel);
                    refusal(ui, "CelLimit", r.cel_limit);

                    section(ui, "CLIO — system controller");
                    row(ui, "timer ticks", stats.clio.timer_ticks, rates.timer_ticks);
                    row(
                        ui,
                        "interrupts raised",
                        stats.clio.interrupts_raised,
                        rates.interrupts,
                    );
                    plain(ui, "interrupts cleared", stats.clio.interrupts_cleared);
                    row(ui, "XBUS transactions", stats.xbus.transactions, rates.xbus);
                    plain(ui, "XBUS device selections", stats.xbus.selections);
                    // A title that cannot get a reply out of the drive polls the
                    // expansion window instead of reading: a transaction count far
                    // above the selection count is that stall, visible as it happens.
                    plain(ui, "XBUS denied (no responder)", stats.xbus.denied);
                    plain(
                        ui,
                        "XBUS cycles per selection",
                        stats
                            .xbus
                            .transactions
                            .checked_div(stats.xbus.selections.max(1))
                            .unwrap_or(0),
                    );

                    section(ui, "DSP — audio");
                    row(
                        ui,
                        "dspp instructions",
                        stats.dsp.instructions,
                        rates.dsp_instructions,
                    );
                    row(
                        ui,
                        "samples produced",
                        host.audio_samples,
                        rates.audio_samples,
                    );
                    plain(ui, "samples not silence", host.audio_nonzero);
                    plain(ui, "loudest sample /1000", u64::from(host.audio_peak));
                    plain(ui, "samples rejected", host.audio_rejected);

                    section(ui, "Disc / drive");
                    plain(ui, "medium reads", stats.drive.reads);
                    row(ui, "bytes read", stats.drive.bytes, rates.drive_bytes);
                    plain(ui, "read errors", stats.drive.errors);

                    section(ui, "Frames");
                    row(ui, "presented", host.frames_uploaded, rates.frames);
                    plain(ui, "machine-completed", stats.frames);
                    plain(ui, "refused (no upload)", host.frames_refused);

                    ui.add_space(8.0);
                    if ui.button("Reset counters").clicked() {
                        self.reset(statistics);
                    }
                });
            });
        self.open = open;
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title).strong());
    ui.separator();
}

fn row(ui: &mut egui::Ui, label: &str, total: u64, per_second: f64) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(TEXT_DIM));
        ui.label(format!("{total}"));
        ui.label(egui::RichText::new(format!("{per_second:.0}/s")).color(TEXT_DIM));
    });
}

fn plain(ui: &mut egui::Ui, label: &str, total: u64) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(TEXT_DIM));
        ui.label(format!("{total}"));
    });
}

fn refusal(ui: &mut egui::Ui, label: &str, count: u64) {
    if count == 0 {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("  {label}")).color(TEXT_DIM));
        ui.label(
            egui::RichText::new(format!("{count}")).color(egui::Color32::from_rgb(230, 120, 90)),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Collect every string the window actually painted, so a row that is
    /// claimed in the UI can be checked rather than assumed.
    fn painted_text(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
                egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes
            .iter()
            .for_each(|clipped| walk(&clipped.shape, &mut out));
        out
    }

    #[test]
    fn debug_window_reports_the_expansion_bus_stall_signature() {
        //! A title that cannot get a reply out of the drive polls the expansion
        //! window instead of reading it. The ratio of bus cycles to device
        //! selections is what distinguishes that from ordinary traffic, so the
        //! window must show both counts and the ratio.
        let mut window = DebugWindow {
            open: true,
            ..Default::default()
        };
        // The numbers Need for Speed actually produced while stalled.
        let stats = Statistics {
            xbus: retro3do_core::counters::Xbus {
                transactions: 937_797,
                selections: 5_475,
                denied: 2,
                ..Default::default()
            },
            ..Default::default()
        };

        // The first pass builds the font atlas and the window's layout; the
        // text galleys that carry the labels appear from the pass after it.
        let ctx = egui::Context::default();
        let mut text = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                window.show(ui.ctx(), stats, 0x0300_0000, None);
            });
            text = painted_text(&out.shapes);
            out.textures_delta.clear();
        }

        for label in [
            "XBUS transactions",
            "XBUS device selections",
            "XBUS denied (no responder)",
            "XBUS cycles per selection",
        ] {
            assert!(
                text.iter().any(|line| line == label),
                "debug window must show {label:?}; it painted {text:?}"
            );
        }
        assert!(
            text.iter().any(|line| line == "171"),
            "937797 cycles over 5475 selections reads as 171 per selection"
        );
        assert!(
            text.iter().any(|line| line == "5475"),
            "the selection count itself is shown"
        );
    }

    #[test]
    fn debug_window_starts_closed_renders_when_open_and_resets_baseline() {
        let mut window = DebugWindow::default();
        assert!(!window.open);

        let mut stats = Statistics::default();
        stats.cpu.instructions = 1000;
        stats.cycles = 2500;
        stats.madam.cels = 12;
        stats.madam.pixels = 4096;
        stats.clio.timer_ticks = 30;
        stats.clio.interrupts_raised = 5;
        stats.dsp.instructions = 200;
        stats.drive.reads = 4;
        stats.drive.bytes = 8192;
        stats.frames = 2;
        window.host.audio_samples = 735;
        window.host.frames_uploaded = 2;

        // Closed window draws nothing.
        let ctx = egui::Context::default();
        let mut closed = ctx.run_ui(egui::RawInput::default(), |ui| {
            window.show(ui.ctx(), stats, 0x0300_0000, None);
        });
        assert!(closed.shapes.is_empty());
        closed.textures_delta.clear();

        // Open window draws per-chip sections.
        window.open = true;
        let mut opened = ctx.run_ui(egui::RawInput::default(), |ui| {
            window.show(ui.ctx(), stats, 0x0300_0000, None);
        });
        assert!(!opened.shapes.is_empty());
        opened.textures_delta.clear();

        // Reset zeroes visible totals relative to baseline without altering stats.
        window.reset(stats);
        assert_eq!(stats.since(&window.baseline).cpu.instructions, 0);
        assert_eq!(window.host.since(&window.host_baseline).audio_samples, 0);
        stats.cpu.instructions += 42;
        assert_eq!(stats.since(&window.baseline).cpu.instructions, 42);
    }
}
