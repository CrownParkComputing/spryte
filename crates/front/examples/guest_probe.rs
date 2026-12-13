// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: what a title's own code is doing when the picture is wrong.
//! A title that draws with the CPU leaves no cel-engine trace, so the only
//! way to tell "the display is lying" from "the guest wrote rubbish" is to
//! read the guest's own loop. Nothing emulated reads any of this.
//!
//! Usage: guest_probe <rom> <disc> <advances> <mode> ...
//!
//!   hot   <steps>                     program counter bucketed to 64 bytes,
//!                                     hottest first: finds the working loop
//!   dump  <hex-base> <words>          guest words at an address, through the
//!                                     ordinary bus
//!   dram  <out>                       the whole DRAM array, to diff or search
//!   loop  <hex-lo> <hex-hi> <steps> <print>
//!                                     every instruction in a program-counter
//!                                     window, with the whole register file
//!   mem   <hex-lo> <hex-hi> <steps> <print>
//!                                     the same, but only load/store
//!                                     instructions: a loop's memory traffic
//!   watch <hex-dram> <len> <steps> <print>
//!                                     which instruction writes a DRAM window,
//!                                     or that nothing does
//!   trap  <hex-pc> <steps>            the instructions leading up to the first
//!                                     execution of an address; give
//!                                     <hex-lo>-<hex-hi> for a range
//!   cover <hex-lo> <hex-hi> <steps>   which 64-byte buckets of a program-counter
//!                                     region ever execute, with counts and the
//!                                     first and last instruction index
//!   swi   <steps> <print>             every supervisor call by number, counted,
//!                                     and the last <print> in order, with the
//!                                     caller that made them
//!   writes <advances> <print>         which 256-byte page of code writes VRAM,
//!                                     how often, and the last advance it did
//!   watchadv <hex-dram> <len> <advances> <print>
//!                                     write changes to a DRAM window sampled
//!                                     once per ordinary advance
//!
//! `watch`, `trap`, `cover` and `swi` step through the host runner one
//! instruction at a time. The drive is still serviced, but after every
//! instruction rather than at the ordinary advance, and that alone can change
//! what the guest does. `writes` and `watchadv` keep the ordinary advance and
//! are the ones to trust when the answer has to be a machine behaviour.
//! `hot`, `loop` and `mem` drive the machine directly and are for short
//! windows only.

use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::{Device as CoreDevice, Machine as CoreMachine};
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

fn hex(value: Option<String>) -> u32 {
    u32::from_str_radix(value.unwrap_or_default().trim_start_matches("0x"), 16).unwrap_or(0)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom_path = PathBuf::from(args.next().ok_or("usage: guest_probe <rom> <disc> ...")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage: guest_probe <rom> <disc> ...")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1500);
    let mode = args.next().unwrap_or_else(|| "hot".into());
    let rom = std::fs::read(&rom_path).map_err(|e| e.to_string())?;
    let disc = Disc::open(&disc_path).map_err(|e| e.to_string())?;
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
    runner.boot(&rom, disc, Profile::Original)?;
    for _ in 0..limit {
        runner.advance()?;
    }

    match mode.as_str() {
        "dump" => {
            let base = hex(args.next());
            let words: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(64);
            for i in 0..words {
                let address = base + i * 4;
                let bytes: [u8; 4] = runner.machine.read(address, 4).try_into().unwrap();
                println!("{address:08x}: {:08x}", u32::from_be_bytes(bytes));
            }
        }
        "dram" => {
            let out = args.next().ok_or("usage: ... dram <out>")?;
            let dram = &runner.machine.board.chips.dram;
            std::fs::write(&out, dram).map_err(|e| e.to_string())?;
            println!("wrote {} bytes of DRAM to {out}", dram.len());
        }
        "trap" => {
            // Step one instruction at a time *through the runner*, so the
            // host keeps servicing the drive exactly as a normal run does.
            let spec = args.next().unwrap_or_default();
            let (lo, hi) = match spec.split_once('-') {
                Some((a, b)) => (
                    u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap_or(0),
                    u32::from_str_radix(b.trim_start_matches("0x"), 16).unwrap_or(0),
                ),
                None => {
                    let a = hex(Some(spec));
                    (a, a.wrapping_add(4))
                }
            };
            let steps: u64 = args
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(40_000_000);
            runner.cycles_per_advance = NonZeroU64::new(1).unwrap();
            let mut ring = std::collections::VecDeque::with_capacity(400);
            for _ in 0..steps {
                let pc = runner.machine.cpu.instruction_address();
                if (lo..hi).contains(&pc) {
                    println!("reached {pc:#010x}; the preceding instructions were:");
                    for (p, w) in &ring {
                        println!("  {p:08x}: {w:08x}");
                    }
                    for r in 0..15 {
                        print!(" r{r}={:08x}", runner.machine.cpu.register(r));
                    }
                    println!();
                    return Ok(());
                }
                let bytes: [u8; 4] = runner.machine.read(pc, 4).try_into().unwrap();
                if ring.len() == 400 {
                    ring.pop_front();
                }
                ring.push_back((pc, u32::from_be_bytes(bytes)));
                runner.advance()?;
            }
            println!("{lo:#x}..{hi:#x} was never reached in {steps} instructions");
        }
        "watchadv" => {
            let base = hex(args.next()) as usize;
            let len = args
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(64);
            let advances: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1400);
            let print: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(5);
            let mut before = runner.machine.board.chips.dram[base..base + len].to_vec();
            let mut shown = 0;
            let mut lasts = 0;
            for i in 0..advances {
                runner.advance()?;
                let now = &runner.machine.board.chips.dram[base..base + len];
                if now != before.as_slice() {
                    lasts = i;
                    if shown < print {
                        shown += 1;
                        println!(
                            "advance {i}: {base:#x} changed to {:02x?}",
                            &now[..len.min(16)]
                        );
                    }
                    before = now.to_vec();
                }
            }
            if lasts == 0 && shown == 0 {
                println!(
                    "nothing wrote {base:#x}..{:#x} in {advances} advances",
                    base + len
                );
            } else {
                println!("last change to {base:#x} at advance {lasts}");
            }
        }
        "writes" => {
            // VRAM write attribution by writing page, sampled once per ordinary
            // advance: the counters live in the write path, not in the sampler.
            let advances: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1400);
            let print: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(20);
            runner.machine.set_vram_attribution(true);
            let mut prev = vec![0u64; 8192];
            let mut total = vec![0u64; 8192];
            let mut last = vec![0u64; 8192];
            for i in 0..advances {
                runner.advance()?;
                for page in 0..8192 {
                    let n = runner.machine.vram_writer_count(page);
                    if n != prev[page] {
                        prev[page] = n;
                        total[page] = n;
                        last[page] = i;
                    }
                }
            }
            let mut rows: Vec<_> = (0..8192).filter(|p| total[*p] > 0).collect();
            rows.sort_by_key(|p| std::cmp::Reverse(total[*p]));
            println!("VRAM writers over {advances} advances:");
            for page in rows.iter().take(print) {
                println!(
                    "  page {page:04x} (pc {:#x}) writes={} last_advance={}",
                    page << 8,
                    total[*page],
                    last[*page]
                );
            }
            let newest = rows.iter().map(|p| last[*p]).max().unwrap_or(0);
            println!("last VRAM write by any page: advance {newest}");
        }
        "swi" => {
            // The SWI vector at 0x08 branches to 0x11868; the number is the
            // immediate of the instruction the return address points past.
            let steps: u64 = args
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(4_000_000);
            let print: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(25);
            runner.cycles_per_advance = NonZeroU64::new(1).unwrap();
            let mut counts: BTreeMap<u32, u64> = BTreeMap::new();
            let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::new();
            for _ in 0..steps {
                let pc = runner.machine.cpu.instruction_address();
                if pc == 0x11868 {
                    let lr = runner.machine.cpu.register(14);
                    let call = lr.wrapping_sub(4);
                    let bytes: [u8; 4] = runner.machine.read(call, 4).try_into().unwrap();
                    let number = u32::from_be_bytes(bytes) & 0x00ff_ffff;
                    *counts.entry(number).or_default() += 1;
                    if tail.len() == print {
                        tail.pop_front();
                    }
                    tail.push_back(format!(
                        "  {call:08x}: svc #{number:#08x} r0={:08x} r1={:08x} r2={:08x}",
                        runner.machine.cpu.register(0),
                        runner.machine.cpu.register(1),
                        runner.machine.cpu.register(2)
                    ));
                }
                runner.advance()?;
            }
            println!("supervisor calls in {steps} steps:");
            let mut rows: Vec<_> = counts.into_iter().collect();
            rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            for (number, n) in rows {
                println!("  svc #{number:#08x} x{n}");
            }
            println!("last calls, in order:");
            for line in tail {
                println!("{line}");
            }
        }
        "cover" => {
            // Step through the runner so the drive and every other device keep
            // being serviced exactly as in a normal run.
            let lo = hex(args.next());
            let hi = hex(args.next());
            let steps: u64 = args
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(20_000_000);
            runner.cycles_per_advance = NonZeroU64::new(1).unwrap();
            let mut hits: BTreeMap<u32, (u64, u64)> = BTreeMap::new();
            for _ in 0..steps {
                let pc = runner.machine.cpu.instruction_address();
                if (lo..hi).contains(&pc) {
                    let at = runner.instructions;
                    let entry = hits.entry(pc & !63).or_insert((at, at));
                    entry.1 = at;
                }
                runner.advance()?;
            }
            if hits.is_empty() {
                println!(
                    "nothing in {lo:#x}..{hi:#x} executed in {steps} instructions (advance {})",
                    runner.frames
                );
            } else {
                println!(
                    "{lo:#x}..{hi:#x} executed in {steps} steps; {} buckets, by first instruction index:",
                    hits.len()
                );
                let mut rows: Vec<_> = hits.into_iter().collect();
                rows.sort_by_key(|(_, (first, _))| *first);
                for (bucket, (first, last)) in rows {
                    println!("  {bucket:#010x} first={first} last={last}");
                }
            }
        }
        "watch" => {
            let base = hex(args.next()) as usize;
            let len = args
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(64);
            let steps: u64 = args
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(4_000_000);
            let print: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(40);
            runner.cycles_per_advance = NonZeroU64::new(1).unwrap();
            let mut before = runner.machine.board.chips.dram[base..base + len].to_vec();
            let mut shown = 0;
            for _ in 0..steps {
                let pc = runner.machine.cpu.instruction_address();
                runner.advance()?;
                let now = runner.machine.board.chips.dram[base..base + len].to_vec();
                if now != before {
                    let bytes: [u8; 4] = runner.machine.read(pc, 4).try_into().unwrap();
                    println!(
                        "{pc:08x}: {:08x} wrote {:02x?} over {:02x?}",
                        u32::from_be_bytes(bytes),
                        &now[..len.min(16)],
                        &before[..len.min(16)]
                    );
                    before = now;
                    shown += 1;
                    if shown >= print {
                        break;
                    }
                }
            }
            if shown == 0 {
                println!(
                    "nothing wrote {base:#x}..{:#x} in {steps} steps",
                    base + len
                );
            }
        }
        "loop" | "mem" => {
            let only_memory = mode == "mem";
            let lo = hex(args.next());
            let hi = hex(args.next());
            let steps: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(200_000);
            let print: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(400);
            runner.machine.set_access_trace(true);
            let mut shown = 0;
            for _ in 0..steps {
                let pc = runner.machine.cpu.instruction_address();
                let mut inside = (lo..hi).contains(&pc);
                let word = if inside {
                    let bytes: [u8; 4] = runner.machine.read(pc, 4).try_into().unwrap();
                    u32::from_be_bytes(bytes)
                } else {
                    0
                };
                if only_memory && word & 0x0c00_0000 == 0 {
                    inside = false;
                }
                let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
                let _ = runner.machine.drain_access_trace().count();
                if let Some(stop) = runner.machine.run(1).stopped {
                    println!("stopped at {pc:08x}: {stop:?}");
                    break;
                }
                let records: Vec<_> = runner.machine.drain_access_trace().collect();
                if inside && shown < print {
                    shown += 1;
                    print!("{pc:08x}: {word:08x}");
                    for r in records.iter().filter(|r| r.address != pc) {
                        print!(
                            " [{}{:08x}={:08x} {:?}]",
                            if r.write { "W" } else { "R" },
                            r.address,
                            r.value,
                            r.width
                        );
                    }
                    for (r, value) in regs.iter().enumerate().take(15) {
                        print!(" r{r}={value:08x}");
                    }
                    println!();
                }
                if shown >= print {
                    break;
                }
            }
        }
        _ => {
            let steps: u64 = args
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(2_000_000);
            let mut buckets: BTreeMap<u32, u64> = BTreeMap::new();
            for _ in 0..steps {
                let pc = runner.machine.cpu.instruction_address();
                *buckets.entry(pc & !63).or_default() += 1;
                if runner.machine.run(1).stopped.is_some() {
                    break;
                }
            }
            let mut hot: Vec<_> = buckets.iter().map(|(a, n)| (*n, *a)).collect();
            hot.sort_unstable();
            hot.reverse();
            println!("hottest program-counter buckets ({steps} steps):");
            for (n, a) in hot.iter().take(40) {
                println!("  {a:#010x} {n}");
            }
        }
    }
    Ok(())
}
