// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
// Original host code; no earlier emulator implementation read or adapted.

//! Authority: Brief 035, host.thread / host.frame / host.audio, operator clarification.
//! Host scheduling and transport only. Unspecified policies are recorded in
//! spec/ledger.toml. No hardware initialization, sample clock or scanout decoding.

use std::num::NonZeroUsize;
use std::ops::{Deref, DerefMut};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use retro3do_core::audio::mix::Stereo;
use retro3do_core::enhance::present::Frame;
use retro3do_core::enhance::resolution::OutputMode;
use retro3do_core::profile::Profile;

use crate::console::Snapshot;
use crate::shell::{Advance, Disc, Input, Machine, Speed};

// Exactly three owned slots, including slots held by either endpoint.
// Unlike a latest-picture mailbox, ready slots form a lossless FIFO.
pub fn frame_mailbox<T: Default>() -> (FrameWriter<T>, FrameReader<T>) {
    //! Authority: Brief 035, host.frame; operator clarification, sequence/backpressure.
    let (free_tx, free_rx) = mpsc::sync_channel(3);
    let (ready_tx, ready_rx) = mpsc::sync_channel(3);
    let closed = Arc::new(AtomicBool::new(false));
    for _ in 0..3 {
        assert!(free_tx.send(Some(FrameSlot(T::default()))).is_ok());
    }
    (
        FrameWriter {
            free: free_rx,
            ready: ready_tx,
            closed: closed.clone(),
        },
        FrameReader {
            ready: ready_rx,
            free: free_tx,
            closed,
        },
    )
}

/// An acquired slot cannot be duplicated or constructed outside this module.
#[derive(Debug)]
pub struct FrameSlot<T>(T);
impl<T> Deref for FrameSlot<T> {
    type Target = T;
    fn deref(&self) -> &T {
        //! Authority: Brief 035, host.frame, exclusive producer ownership.
        &self.0
    }
}
impl<T> DerefMut for FrameSlot<T> {
    fn deref_mut(&mut self) -> &mut T {
        //! Authority: Brief 035, host.frame, exclusive producer ownership.
        &mut self.0
    }
}

pub struct FrameWriter<T> {
    free: Receiver<Option<FrameSlot<T>>>,
    ready: SyncSender<FrameSlot<T>>,
    closed: Arc<AtomicBool>,
}

impl<T> FrameWriter<T> {
    pub fn acquire(&mut self) -> Option<FrameSlot<T>> {
        //! Authority: Brief 035, host.frame, operator clarification.
        // Full mailbox applies backpressure. Reader closure sends a wake token,
        // including when a displayed lease remains alive during shutdown.
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        self.free.recv().ok().flatten()
    }

    pub fn publish(&mut self, frame: FrameSlot<T>) -> Result<(), FrameSlot<T>> {
        //! Authority: Brief 035, host.frame, no half-written frames.
        // Sending transfers exclusive ownership only after all writes finish.
        self.ready.send(frame).map_err(|error| error.0)
    }
}

pub struct FrameReader<T> {
    ready: Receiver<FrameSlot<T>>,
    free: SyncSender<Option<FrameSlot<T>>>,
    closed: Arc<AtomicBool>,
}

impl<T> FrameReader<T> {
    pub fn receive(&mut self) -> Option<FrameLease<T>> {
        //! Authority: Brief 035, host.frame, operator clarification.
        // Channel disconnect drains every publication before reporting EOF.
        self.ready.recv().ok().map(|frame| FrameLease {
            frame: Some(frame),
            free: self.free.clone(),
        })
    }
}

impl<T> Drop for FrameReader<T> {
    fn drop(&mut self) {
        //! Authority: Brief 035, host.frame, operator clarification, shutdown/backpressure.
        self.closed.store(true, Ordering::Release);
        let _ = self.free.try_send(None);
    }
}

/// Holding a lease prevents producer reuse, even while the reader is shut down.
pub struct FrameLease<T> {
    frame: Option<FrameSlot<T>>,
    free: SyncSender<Option<FrameSlot<T>>>,
}

impl<T> Deref for FrameLease<T> {
    type Target = T;
    fn deref(&self) -> &T {
        //! Authority: Brief 035, host.frame, no half-written frames.
        self.frame.as_ref().unwrap()
    }
}

impl<T> Drop for FrameLease<T> {
    fn drop(&mut self) {
        //! Authority: Brief 035, host.frame, operator clarification, shutdown.
        // Never block destruction: reader shutdown may have added a wake token.
        // During normal operation exactly three slots guarantee room to return.
        let _ = self.free.try_send(Some(self.frame.take().unwrap()));
    }
}

struct AudioSlot([AtomicU64; 2]);
struct AudioRing {
    slots: Vec<AudioSlot>,
    read: AtomicUsize,
    write: AtomicUsize,
}

// Single producer and single consumer; neither endpoint can be cloned.
// Full: reject the newest sample, returning it unchanged. Empty: return None.
// Atomic sample bits avoid unsafe storage and preserve stereo pairs exactly.
pub fn audio_ring(capacity: NonZeroUsize) -> Result<(AudioWriter, AudioReader), String> {
    //! Authority: Brief 035, host.audio, operator clarification, overflow/underrun.
    let length = capacity
        .get()
        .checked_add(1)
        .ok_or("audio ring capacity overflow")?;
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(length)
        .map_err(|error| format!("allocate audio ring: {error}"))?;
    slots.extend((0..length).map(|_| AudioSlot([AtomicU64::new(0), AtomicU64::new(0)])));
    let ring = Arc::new(AudioRing {
        slots,
        read: AtomicUsize::new(0),
        write: AtomicUsize::new(0),
    });
    Ok((AudioWriter(ring.clone()), AudioReader(ring)))
}

pub struct AudioWriter(Arc<AudioRing>);
pub struct AudioReader(Arc<AudioRing>);

impl AudioWriter {
    pub fn push(&mut self, sample: Stereo) -> Result<(), Stereo> {
        //! Authority: Brief 035, host.audio, lock-free handover.
        let write = self.0.write.load(Ordering::Relaxed);
        let next = (write + 1) % self.0.slots.len();
        if next == self.0.read.load(Ordering::Acquire) {
            return Err(sample);
        }
        for (target, value) in self.0.slots[write].0.iter().zip(sample) {
            target.store(value.to_bits(), Ordering::Relaxed);
        }
        self.0.write.store(next, Ordering::Release);
        Ok(())
    }
}

impl AudioReader {
    pub fn pop(&mut self) -> Option<Stereo> {
        //! Authority: Brief 035, host.audio, lock-free handover.
        let read = self.0.read.load(Ordering::Relaxed);
        if read == self.0.write.load(Ordering::Acquire) {
            return None;
        }
        let sample = std::array::from_fn(|i| {
            f64::from_bits(self.0.slots[read].0[i].load(Ordering::Relaxed))
        });
        self.0
            .read
            .store((read + 1) % self.0.slots.len(), Ordering::Release);
        Some(sample)
    }
}

pub(crate) trait Clock: Send {
    fn now(&self) -> Duration;
    fn wait(&mut self, duration: Duration);
}

pub(crate) struct WallClock(Instant);
impl Default for WallClock {
    fn default() -> Self {
        //! Authority: Brief 035, host.thread, The pacing policy.
        Self(Instant::now())
    }
}
impl Clock for WallClock {
    fn now(&self) -> Duration {
        //! Authority: Brief 035, host.thread, The pacing policy.
        self.0.elapsed()
    }
    fn wait(&mut self, duration: Duration) {
        //! Authority: Brief 035, host.thread, The pacing policy.
        thread::sleep(duration);
    }
}

struct Pacer {
    clock: Box<dyn Clock>,
    deadline: Duration,
    speed: Speed,
    powered: bool,
}
impl Pacer {
    fn select(&mut self, speed: Speed, powered: bool) {
        //! Authority: Brief 035, The pacing policy; Brief 030, The two speeds.
        // No corpus scheduler: cumulative deadlines, rebased only on changes.
        if speed != self.speed || powered != self.powered {
            self.deadline = self.clock.now();
        }
        self.speed = speed;
        self.powered = powered;
    }
    fn finish(&mut self, cycles: u64) -> Result<(), String> {
        //! Authority: Opera Hardware Specification (1993-08-18), sections 2.2 / 2.2.1;
        //! Brief 035, The pacing policy.
        if self.speed == Speed::Regular && self.powered {
            let elapsed = Duration::from_secs(cycles / 12_500_000)
                + Duration::from_nanos(cycles % 12_500_000 * 80);
            self.deadline = self
                .deadline
                .checked_add(elapsed)
                .ok_or("host pacing overflow")?;
            while self.clock.now() < self.deadline {
                self.clock
                    .wait(self.deadline.saturating_sub(self.clock.now()));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Update {
    pub report: Option<Advance>,
    pub mode: Option<OutputMode>,
    pub height: usize,
    pub pixels: Vec<[u8; 3]>,
    pub snapshot: Snapshot,
    pub rejected_audio: usize,
    pub error: Option<String>,
}
impl Update {
    pub fn frame(&self) -> Option<Frame<'_>> {
        //! Authority: Brief 035, host.frame, complete frame handover.
        self.mode.map(|mode| Frame {
            mode,
            height: self.height,
            pixels: &self.pixels,
        })
    }
}

enum Command {
    Tick {
        input: Input,
        speed: Speed,
        powered: bool,
    },
    Presented,
    Stop(Profile),
}

pub(crate) struct Worker {
    commands: SyncSender<Command>,
    frames: FrameReader<Update>,
    paced: Receiver<Result<(), String>>,
    pub audio: AudioReader,
    pub profile: Profile,
}
impl Worker {
    pub fn tick(
        &mut self,
        input: Input,
        speed: Speed,
        powered: bool,
    ) -> Result<FrameLease<Update>, String> {
        //! Authority: Brief 035, host.thread / host.frame, operator clarification.
        self.profile = input.profile;
        self.commands
            .send(Command::Tick {
                input,
                speed,
                powered,
            })
            .map_err(|_| "emulator worker disconnected")?;
        self.frames
            .receive()
            .ok_or_else(|| "emulator worker disconnected".into())
    }
    pub fn presented(&mut self) -> Result<(), String> {
        //! Authority: Brief 035, The pacing policy; Brief 030, What you must write.
        // Presentation counts toward the deadline, as in front.speed. Demand
        // controls work: quitting/capture limits never execute a speculative tick.
        self.commands
            .send(Command::Presented)
            .map_err(|_| "emulator worker disconnected")?;
        self.paced
            .recv()
            .map_err(|_| "emulator worker disconnected")?
    }
}

pub(crate) type Boot<'a> = (&'a [u8], Disc, Profile);

pub(crate) fn with_worker(
    machine: &mut (impl Machine + Send),
    boot: Option<Boot<'_>>,
    profile: Profile,
    speed: Speed,
    clock: Box<dyn Clock>,
    run: impl FnOnce(&mut Worker) -> Result<(), String>,
) -> (Result<(), String>, Snapshot) {
    //! Authority: Brief 035, host.thread, operator clarification; Brief 034, The renderer.
    let (writer, frames) = frame_mailbox();
    // Corpus has no host latency budget. Choose 4096 stereo samples; reject
    // excess explicitly. This is no DAC FIFO size or sample-rate assertion.
    let (audio_writer, audio) = match audio_ring(NonZeroUsize::new(4096).unwrap()) {
        Ok(ring) => ring,
        Err(error) => return (Err(error), Snapshot::default()),
    };
    let (commands, requests) = mpsc::sync_channel(1);
    let (paced_tx, paced) = mpsc::sync_channel(1);
    let (started_tx, started) = mpsc::sync_channel(1);
    thread::scope(|scope| {
        let task = thread::Builder::new()
            .name("retro3do-machine".into())
            .spawn_scoped(scope, move || {
                let mut profile = profile;
                let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
                    if let Some((rom, disc, selected)) = boot {
                        machine.boot(rom, disc, selected)?;
                    }
                    let _ = started_tx.send(());
                    worker_loop(
                        machine,
                        requests,
                        writer,
                        audio_writer,
                        paced_tx,
                        Pacer {
                            deadline: clock.now(),
                            clock,
                            speed,
                            powered: true,
                        },
                        &mut profile,
                    )
                }));
                let result = outcome.unwrap_or_else(|_| Err("emulator worker panicked".into()));
                // Neutral cleanup stays on the owner thread on every exit, including
                // display errors, disconnected transport and machine panic.
                let release = machine.set_input(Input {
                    pad: Default::default(),
                    profile,
                    disc: None,
                });
                let snapshot = Snapshot {
                    running: false,
                    ..machine.console_snapshot()
                };
                (result.and(release), snapshot)
            });
        let task = match task {
            Ok(task) => task,
            Err(error) => {
                return (
                    Err(format!("start emulator worker: {error}")),
                    Snapshot::default(),
                )
            }
        };
        let mut worker = Worker {
            commands,
            frames,
            paced,
            audio,
            profile,
        };
        let result = if started.recv().is_ok() {
            run(&mut worker)
        } else {
            Ok(())
        };
        // Preserve the latest selected profile even if opening its media failed
        // before a tick. Then disconnect before join to wake transport waits.
        let _ = worker.commands.send(Command::Stop(worker.profile));
        drop(worker);
        let (stopped, snapshot) = task.join().unwrap_or_else(|_| {
            (
                Err("emulator worker panicked during cleanup".into()),
                Snapshot::default(),
            )
        });
        let result = match (result, stopped) {
            (Err(error), Err(worker_error)) if error == "emulator worker disconnected" => {
                Err(worker_error)
            }
            (result, stopped) => result.and(stopped),
        };
        (result, snapshot)
    })
}

fn worker_loop(
    machine: &mut impl Machine,
    commands: Receiver<Command>,
    mut frames: FrameWriter<Update>,
    mut audio: AudioWriter,
    paced: SyncSender<Result<(), String>>,
    mut pacer: Pacer,
    profile: &mut Profile,
) -> Result<(), String> {
    //! Authority: Brief 035, host.thread / host.frame / host.audio, operator clarification.
    let mut cycles = 0;
    let mut samples = Vec::new();
    while let Ok(command) = commands.recv() {
        match command {
            Command::Tick {
                input,
                speed,
                powered,
            } => {
                *profile = input.profile;
                pacer.select(speed, powered);
                let Some(mut slot) = frames.acquire() else {
                    break;
                };
                slot.report = None;
                slot.mode = None;
                slot.pixels.clear();
                slot.rejected_audio = 0;
                slot.error = None;
                let result = (|| -> Result<(), String> {
                    machine.set_input(input)?;
                    if powered {
                        let report = machine.advance()?;
                        cycles = report.cycles;
                        slot.report = Some(report);
                        if report.frame_complete {
                            if let Some(frame) = machine.frame() {
                                slot.mode = Some(frame.mode);
                                slot.height = frame.height;
                                slot.pixels.extend_from_slice(frame.pixels);
                            }
                        }
                        samples.clear();
                        machine.drain_audio(&mut samples);
                        for sample in samples.drain(..) {
                            if audio.push(sample).is_err() {
                                slot.rejected_audio += 1;
                            }
                        }
                    } else {
                        cycles = 0;
                    }
                    Ok(())
                })();
                slot.snapshot = machine.console_snapshot();
                slot.snapshot.running &= powered;
                slot.error = result.err();
                let failed = slot.error.is_some();
                if frames.publish(slot).is_err() || failed {
                    break;
                }
            }
            Command::Stop(selected) => {
                *profile = selected;
                break;
            }
            Command::Presented => {
                let result = pacer.finish(cycles);
                let failed = result.is_err();
                if paced.send(result).is_err() || failed {
                    break;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! Authority: Brief 035, host.thread / host.frame / host.audio, operator clarification.
    //! Synthetic endpoints only; no CPU, device execution or hardware fixtures.
    use super::*;
    use retro3do_core::pbus::Pad;
    use std::sync::Mutex;

    #[test]
    fn complete_frames_keep_order_through_backpressure_and_shutdown() {
        //! Authority: Brief 035, host.frame, no half-written frames; operator clarification.
        let (mut writer, mut reader) = frame_mailbox::<Vec<u64>>();
        let producer = thread::spawn(move || {
            for sequence in 0..10_000 {
                let mut slot = writer.acquire().unwrap();
                slot.resize(128, 0);
                for chunk in slot.chunks_mut(16) {
                    chunk.fill(sequence);
                    thread::yield_now();
                }
                writer.publish(slot).unwrap();
            }
        });
        for sequence in 0..10_000 {
            let frame = reader.receive().unwrap();
            thread::yield_now();
            assert_eq!(frame.as_slice(), &[sequence; 128]);
        }
        assert!(reader.receive().is_none()); // Drain before producer disconnect.
        producer.join().unwrap();

        let (mut writer, mut reader) = frame_mailbox::<Vec<u64>>();
        for i in 0..3 {
            let mut slot = writer.acquire().unwrap();
            slot.push(i);
            writer.publish(slot).unwrap();
        }
        let held = reader.receive().unwrap();
        let (waiting_tx, waiting_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let blocked = thread::spawn(move || {
            waiting_tx.send(()).unwrap();
            done_tx.send(writer.acquire().is_none()).unwrap();
        });
        waiting_rx.recv().unwrap();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        drop(reader); // Must wake producer even while the frontend holds a slot.
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(2)), Ok(true));
        blocked.join().unwrap();
        assert_eq!(held.as_slice(), &[0]);
        drop(held);

        // A failed producer leaves its completed publications consumable once.
        let (mut writer, mut reader) = frame_mailbox::<Vec<u64>>();
        let failed = thread::spawn(move || {
            let mut slot = writer.acquire().unwrap();
            slot.push(17);
            writer.publish(slot).unwrap();
            let mut unfinished = writer.acquire().unwrap();
            unfinished.extend([99; 16]); // Failure before publication stays private.
            Err::<(), _>("synthetic producer error")
        });
        assert_eq!(reader.receive().unwrap().as_slice(), &[17]);
        assert!(reader.receive().is_none());
        assert_eq!(failed.join().unwrap(), Err("synthetic producer error"));
    }

    #[test]
    fn audio_keeps_stereo_order_and_explicit_full_empty_policy() {
        //! Authority: Brief 035, host.audio, lock-free ring; operator clarification.
        let (mut writer, mut reader) = audio_ring(NonZeroUsize::new(2).unwrap()).unwrap();
        assert_eq!(reader.pop(), None); // Underrun never synthesizes silence.
        for _ in 0..20 {
            writer.push([1.0, -1.0]).unwrap();
            writer.push([2.0, -2.0]).unwrap();
            assert_eq!(writer.push([3.0, -3.0]), Err([3.0, -3.0]));
            assert_eq!(reader.pop(), Some([1.0, -1.0]));
            writer.push([4.0, -4.0]).unwrap();
            assert_eq!(reader.pop(), Some([2.0, -2.0]));
            assert_eq!(reader.pop(), Some([4.0, -4.0]));
            assert_eq!(reader.pop(), None);
        }
        // Capacity one and bit preservation, including negative zero/NaN.
        let (mut writer, mut reader) = audio_ring(NonZeroUsize::new(1).unwrap()).unwrap();
        let bits = [(-0.0f64).to_bits(), 0x7ff8_0000_0000_1234];
        writer.push(bits.map(f64::from_bits)).unwrap();
        drop(writer);
        assert_eq!(reader.pop().unwrap().map(f64::to_bits), bits);
        assert_eq!(reader.pop(), None);
        assert!(audio_ring(NonZeroUsize::new(usize::MAX).unwrap()).is_err());

        let (mut writer, mut reader) = audio_ring(NonZeroUsize::new(7).unwrap()).unwrap();
        let producer = thread::spawn(move || {
            for n in 0..100_000 {
                let sample = [f64::from(n), -f64::from(n)];
                // Retry is test policy, never built into the nonblocking ring.
                while writer.push(sample).is_err() {
                    thread::yield_now();
                }
            }
        });
        for n in 0..100_000 {
            let sample = loop {
                if let Some(sample) = reader.pop() {
                    break sample;
                }
                thread::yield_now();
            };
            assert_eq!(sample, [f64::from(n), -f64::from(n)]);
        }
        producer.join().unwrap();
        assert_eq!(reader.pop(), None);
    }

    #[derive(Default)]
    struct FakeClock {
        elapsed: Duration,
        waits: Arc<Mutex<Vec<Duration>>>,
    }
    impl Clock for FakeClock {
        fn now(&self) -> Duration {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            self.elapsed
        }
        fn wait(&mut self, duration: Duration) {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            self.waits.lock().unwrap().push(duration);
            self.elapsed += duration;
        }
    }

    #[derive(Default)]
    struct Synthetic {
        tick: u32,
        pixels: Vec<[u8; 3]>,
        owner: Option<thread::ThreadId>,
        inputs: Vec<(Pad, Profile)>,
        panic: bool,
        overflow: bool,
    }
    impl Synthetic {
        fn owner(&mut self) {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            let id = thread::current().id();
            assert_eq!(*self.owner.get_or_insert(id), id);
        }
    }
    impl Machine for Synthetic {
        fn boot(&mut self, _: &[u8], _: Disc, _: Profile) -> Result<(), String> {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            self.owner();
            Ok(())
        }
        fn set_input(&mut self, input: Input) -> Result<(), String> {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            self.owner();
            self.inputs.push((input.pad, input.profile));
            Ok(())
        }
        fn advance(&mut self) -> Result<Advance, String> {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            self.owner();
            if self.panic {
                panic!("synthetic worker panic");
            }
            if self.tick == 100 {
                return Err("synthetic machine stopped".into());
            }
            self.tick += 1;
            self.pixels = vec![[self.tick as u8; 3]; 32];
            Ok(Advance {
                cycles: u64::from(self.tick),
                frame_complete: true,
            })
        }
        fn frame(&self) -> Option<Frame<'_>> {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            Some(Frame {
                mode: OutputMode {
                    width: 32,
                    vdl_480res: false,
                    vdl_640sc: false,
                },
                height: 1,
                pixels: &self.pixels,
            })
        }
        fn drain_audio(&mut self, samples: &mut Vec<Stereo>) {
            //! Authority: Brief 035, host.thread / host.audio, synthetic adapter contract.
            samples.extend(std::iter::repeat_n(
                [f64::from(self.tick), -f64::from(self.tick)],
                if self.overflow { 4097 } else { 1 },
            ));
        }
    }

    #[test]
    fn worker_preserves_cycles_frames_and_errors_at_both_speeds() {
        //! Authority: Brief 035, host.thread, The pacing policy / operator clarification.
        let main = thread::current().id();
        for profile in [Profile::Original, Profile::Optimised] {
            let mut observations = Vec::new();
            for speed in [Speed::Regular, Speed::Faster] {
                let mut machine = Synthetic::default();
                let clock = FakeClock::default();
                let waits = clock.waits.clone();
                let mut reports = Vec::new();
                let (result, snapshot) = with_worker(
                    &mut machine,
                    None,
                    profile,
                    speed,
                    Box::new(clock),
                    |worker| {
                        let mut displayed = None;
                        for n in 1..=101 {
                            let update = worker.tick(
                                Input {
                                    pad: Pad::default(),
                                    profile,
                                    disc: None,
                                },
                                speed,
                                true,
                            )?;
                            if let Some(error) = &update.error {
                                return Err(error.clone());
                            }
                            assert_eq!(update.frame().unwrap().pixels, &[[n as u8; 3]; 32]);
                            if let Some(previous) = &displayed {
                                let previous: &FrameLease<Update> = previous;
                                assert_eq!(previous.pixels[0], [(n - 1) as u8; 3]);
                            }
                            assert_eq!(worker.audio.pop(), Some([f64::from(n), -f64::from(n)]));
                            assert_eq!(worker.audio.pop(), None);
                            reports.push(update.report.unwrap());
                            displayed = Some(update);
                            worker.presented()?;
                        }
                        unreachable!()
                    },
                );
                assert_eq!(result, Err("synthetic machine stopped".into()));
                assert!(!snapshot.running);
                assert_ne!(machine.owner.unwrap(), main);
                assert_eq!(machine.tick, 100);
                assert_eq!(machine.inputs.len(), 102); // Error tick and neutral cleanup.
                assert_eq!(machine.inputs.last(), Some(&(Pad::default(), profile)));
                let waits = waits.lock().unwrap();
                if speed == Speed::Regular {
                    assert_eq!(
                        waits.iter().copied().sum::<Duration>(),
                        Duration::from_nanos(5050 * 80)
                    );
                } else {
                    assert!(waits.is_empty());
                }
                observations.push(reports);
            }
            assert_eq!(observations[0], observations[1]);
        }
    }

    #[test]
    fn worker_joins_on_frontend_failure_panic_and_audio_overflow() {
        //! Authority: Brief 035, host.thread / host.audio, operator clarification, shutdown/errors.
        for panic in [false, true] {
            let mut machine = Synthetic {
                panic,
                overflow: true,
                ..Synthetic::default()
            };
            let (result, _) = with_worker(
                &mut machine,
                None,
                Profile::Original,
                Speed::Faster,
                Box::<FakeClock>::default(),
                |worker| {
                    let update = worker.tick(
                        Input {
                            pad: Pad {
                                fire_1: true,
                                ..Pad::default()
                            },
                            profile: Profile::Optimised,
                            disc: None,
                        },
                        Speed::Faster,
                        true,
                    )?;
                    assert_eq!(update.rejected_audio, 1);
                    for _ in 0..4096 {
                        assert_eq!(worker.audio.pop(), Some([1.0, -1.0]));
                    }
                    assert_eq!(worker.audio.pop(), None);
                    // Exit holding a complete frame, before acknowledging presentation.
                    Err("synthetic display failed".into())
                },
            );
            assert!(result.is_err());
            assert_eq!(
                result,
                Err(if panic {
                    "emulator worker panicked"
                } else {
                    "synthetic display failed"
                }
                .into())
            );
            assert_eq!(
                machine.inputs.last(),
                Some(&(Pad::default(), Profile::Optimised))
            );
        }
    }
}
