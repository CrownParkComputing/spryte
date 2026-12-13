// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: where the DSPP program spends its time, and whether it ever
//! reaches the audio output latches.
//! Usage: dsp_probe <rom> <disc> [advances]

use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom = PathBuf::from(args.next().ok_or("usage: dsp_probe <rom> <disc> [adv]")?);
    let disc = PathBuf::from(args.next().ok_or("usage: dsp_probe <rom> <disc> [adv]")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(3000);

    let image = std::fs::read(&rom).map_err(|e| e.to_string())?;
    let disc = Disc::open(&disc).map_err(|e| e.to_string())?;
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
        activity: Default::default(),
        instructions: 0,
        frames: 0,
        read_data_remaining: None,
    };
    runner.machine.cpu.configuration.big_endian = true;
    runner.machine.enable_picture();
    runner.boot(&image, disc, Profile::Original)?;

    let mut seen: BTreeMap<u16, u64> = BTreeMap::new();
    for _ in 0..limit {
        runner.advance()?;
        // One sample of the DSPP program counter per quantum.
        *seen.entry(runner.machine.board.chips.dsp.pc()).or_default() += 1;
    }
    let stats = runner.machine.statistics();
    println!(
        "dsp: instructions={} dma_in={} ch_reads={} (non-zero {}) audio_writes={} (non-zero {})",
        stats.dsp.instructions,
        stats.dsp.dma_words_in,
        stats.dsp.channel_reads,
        stats.dsp.channel_reads_nonzero,
        stats.dsp.audio_writes,
        stats.dsp.audio_writes_nonzero
    );
    print!("DMA words per input FIFO:");
    for ch in 0..13 {
        let n = runner.machine.board.chips.dsp.dma_words_for(ch);
        if n > 0 {
            print!(" ch{ch}={n}");
        }
    }
    println!();
    println!("distinct sampled PCs: {}", seen.len());
    let mut top: Vec<_> = seen.into_iter().collect();
    top.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (pc, count) in top.iter().take(14) {
        println!("  pc={pc:#06x} {count}");
    }
    // What is actually loaded: does the running program mention the audio
    // output latches at all? If it never does, the title has not started
    // audio; if it does, execution is not reaching the write.
    let mut words = Vec::new();
    for index in 0..1024 {
        match runner.machine.board.chips.dsp.program_word(index) {
            Some(word) => words.push(word),
            None => break,
        }
    }
    let used = words.iter().rposition(|w| *w != 0).map_or(0, |i| i + 1);
    let mentions: Vec<usize> = (0..used)
        .filter(|i| {
            let w = words[*i];
            // The EO write forms carry the target in the low ten bits.
            (w & 0x03ff) == 0x3fe || (w & 0x03ff) == 0x3ff
        })
        .collect();
    println!("program words in use: {used}");
    println!("words naming an audio latch: {mentions:?}");
    print!("program[0x00..0x40]:");
    for (i, w) in words.iter().take(0x40).enumerate() {
        if i % 8 == 0 {
            print!("\n  {i:#06x}:");
        }
        print!(" {w:04x}");
    }
    println!();
    let mut reads: Vec<(u16, u32)> = (0u16..0x100)
        .map(|a| (a, runner.machine.board.chips.dsp.eti_read_count(a)))
        .filter(|(_, n)| *n > 0)
        .collect();
    reads.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("addresses the program reads below 0x100: {}", reads.len());
    for (addr, count) in reads.iter() {
        let word = runner.machine.board.chips.dsp.eti_word(*addr);
        println!("  {addr:#05x} read {count:>9}  value {word:#06x}");
    }
    print!("iram[0x00..0x18]:");
    for i in 0..0x18 {
        if i % 8 == 0 {
            print!("\n  {:#05x}:", 0x100 + i);
        }
        print!(" {:04x}", runner.machine.board.chips.dsp.iram_word(i));
    }
    println!();
    println!(
        "audio latches: left={:#06x} right={:#06x}",
        runner.machine.board.chips.dsp.read_eo(0x3fe),
        runner.machine.board.chips.dsp.read_eo(0x3ff)
    );
    Ok(())
}
