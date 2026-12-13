// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Headless per-chip counter demonstration for the debug window work:
//! boot a BIOS+disc through the same `shell::Runner` the GUI uses, advance
//! a fixed number of quanta, and print the machine statistics as they move.
//! Host instrumentation output only; no machine behaviour is added.

use std::num::{NonZeroU64, NonZeroUsize};

use retro3do_core::{
    clio::Revision, machine::Machine as CoreMachine, memory::MemoryMap, pbus::Pad,
    profile::Profile, xbus::Device,
};
use retro3do_front::console::Activity;
use retro3do_front::shell::{Disc, Machine as _, Runner};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let rom = args
        .next()
        .ok_or("usage: counters_probe <rom> <disc> [quanta]")?;
    let disc = args
        .next()
        .ok_or("usage: counters_probe <rom> <disc> [quanta]")?;
    let quanta: u64 = args.next().as_deref().unwrap_or("600").parse()?;

    let mut runner = Runner {
        machine: CoreMachine::new(
            Profile::Original,
            Revision::Red,
            0x0102_0000,
            MemoryMap::default(),
        ),
        cycles_per_advance: NonZeroU64::new(125_000).unwrap(),
        pad: Pad::default(),
        media: Device::new(NonZeroUsize::new(1).unwrap(), NonZeroUsize::new(1).unwrap()),
        disc: None,
        activity: Activity::default(),
        instructions: 0,
        frames: 0,
        read_data_remaining: None,
    };
    runner.machine.cpu.configuration.big_endian = true;
    runner.machine.enable_picture();
    // Attribution is off in an ordinary run: it decodes the address a second
    // time for every store. This probe is what reads the counts, so it asks.
    runner.machine.set_vram_attribution(true);
    let rom_bytes = std::fs::read(&rom)?;
    runner.boot(&rom_bytes, Disc::open(&disc)?, Profile::Original)?;

    let mut audio_samples = Vec::new();
    let mut total_audio: u64 = 0;
    let mut nonzero_audio: u64 = 0;
    let mut peak_audio: f64 = 0.0;
    for quantum in 1..=quanta {
        match runner.advance() {
            Ok(_) => {}
            Err(error) => {
                println!("stopped at quantum {quantum}: {error}");
                break;
            }
        }
        audio_samples.clear();
        runner.drain_audio(&mut audio_samples);
        total_audio += audio_samples.len() as u64;
        for &[l, r] in &audio_samples {
            if l != 0.0 || r != 0.0 {
                nonzero_audio += 1;
                peak_audio = peak_audio.max(l.abs()).max(r.abs());
            }
        }
        if quantum % 100 == 0 || quantum == quanta {
            let s = runner.machine.statistics();
            let audout = runner.machine.board.chips.clio.audio_out();
            let gw = runner.machine.board.chips.clio.read(0x0340_17FC);
            let dmareq = runner.machine.board.chips.clio.read(0x0340_0304);
            let reload = runner.machine.board.chips.dsp.reload_readback();
            let pc = runner.machine.board.chips.dsp.pc();
            let eo_nz: Vec<(u16, u16)> = (0x300..=0x3ffu16)
                .filter_map(|a| {
                    let v = runner.machine.board.chips.dsp.read_eo(a);
                    (v != 0).then_some((a, v))
                })
                .collect();
            let dma_nz: Vec<(usize, u16)> = (0..13usize)
                .filter_map(|c| {
                    let v = runner
                        .machine
                        .board
                        .chips
                        .dsp
                        .channel(c)
                        .dma_word()
                        .unwrap_or(0);
                    (v != 0).then_some((c, v))
                })
                .take(6)
                .collect();
            let cpu_w: Vec<(usize, u16)> = (0..13usize)
                .filter_map(|c| {
                    runner
                        .machine
                        .board
                        .chips
                        .dsp
                        .channel(c)
                        .cpu_word()
                        .map(|v| (c, v))
                })
                .take(6)
                .collect();
            println!(
                "quantum {quantum}: cpu.ins={} cycles={} madam[cmds={} idle={} cels={} pixels={} \
                 refusals(missing_registers={} invalid_height={} arithmetic_overflow={} \
                 parallel_engines={} munkee_only={} missing_cel={} cel_limit={} other={} total={})] \
                 aborts[total={} cliot={} baddec={} oor={} user={}] sport[xfer={} flash={} colour={} cbr={} refused={}] clio[timer_ticks={} irq+={} irq-={} xbus={} xdenied={} xsel={} xpoll={} pollbits={:#04x} dmareq={dmareq:#x}] \
                 dsp[ins={} dma_in={} audio_w={} pc={pc:#x} gw={gw:#x} audout={audout:#010x} reload={reload:?} eo_nz={eo_nz:x?} dma_nz={dma_nz:x?} cpu_w={cpu_w:x?}] \
                 audio[total={total_audio} nz={nonzero_audio} peak={peak_audio:.4}] \
                 drive[reads={} bytes={} errors={} refused={}] frames={}",
                s.cpu.instructions,
                s.cycles,
                s.madam.commands,
                s.madam.commands_idle,
                s.madam.cels,
                s.madam.pixels,
                s.madam.refusals.missing_registers,
                s.madam.refusals.invalid_height,
                s.madam.refusals.arithmetic_overflow,
                s.madam.refusals.parallel_engines,
                s.madam.refusals.munkee_only,
                s.madam.refusals.missing_cel,
                s.madam.refusals.cel_limit,
                s.madam.refusals.other,
                s.madam.refusals.total(),
                s.aborts.total(),
                s.aborts.cliot,
                s.aborts.bad_decode,
                s.aborts.out_of_range,
                s.aborts.user_access,
                s.sport.transfers,
                s.sport.flash_writes,
                s.sport.colour_loads,
                s.sport.cbr,
                s.sport.refused,
                s.clio.timer_ticks,
                s.clio.interrupts_raised,
                s.clio.interrupts_cleared,
                s.xbus.transactions,
                s.xbus.denied,
                s.xbus.selections,
                s.xbus.poll_writes,
                s.xbus.poll_bits_seen,
                s.dsp.instructions,
                s.dsp.dma_words_in,
                s.dsp.audio_writes,
                s.drive.reads,
                s.drive.bytes,
                s.drive.errors,
                s.drive.refused_commands,
                s.frames,
            );
        }
    }
    let madam = &runner.machine.board.chips.madam;
    let mut hist: Vec<(usize, u32)> = (0..0x400)
        .map(|i| (i * 4, madam.write_hist[i]))
        .filter(|(_, n)| *n > 0)
        .collect();
    hist.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("MADAM registers written: {}", hist.len());
    for (offset, count) in hist.iter().take(20) {
        println!("  {offset:#06x} {count}");
    }

    let mut writers: Vec<(usize, u64)> = (0..0x2000)
        .map(|i| (i << 8, runner.machine.vram_writer_count(i)))
        .filter(|(_, n)| *n > 0)
        .collect();
    writers.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let total: u64 = writers.iter().map(|(_, n)| n).sum();
    println!(
        "VRAM writes from the CPU: {total} across {} code pages",
        writers.len()
    );
    for (pc, count) in writers.iter().take(10) {
        println!("  pc~{pc:#09x} {count}");
    }

    Ok(())
}
