// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: where does the CPU spend its time after the BIOS logo?

#![allow(
    dead_code,
    clippy::manual_is_multiple_of,
    clippy::needless_range_loop,
    clippy::unnecessary_sort_by,
    clippy::explicit_counter_loop
)]
use std::collections::HashMap;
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
    let rom_path = PathBuf::from(args.next().ok_or("usage: pc_probe <rom> <disc>")?);
    let disc_path = PathBuf::from(args.next().ok_or("usage: pc_probe <rom> <disc>")?);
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
    // Run past the logo/startup into the idle loop.
    for _ in 0..5000 {
        runner.advance()?;
    }
    // Present a connected pad with no buttons pressed.
    let report = retro3do_core::pbus::Pad::default().report();
    runner
        .machine
        .board
        .chips
        .madam
        .player_bus
        .load(&[report])
        .expect("pad report");
    runner.machine.set_access_trace(true);
    {
        let c = retro3do_core::clio::CLIO_ADDR;
        let clio = &mut runner.machine.board.chips.clio;
        let mut rd = |off: u32| -> u32 { clio.read(c + off) };
        println!("clio regs: INT0EN={:08x} INT0PEND={:08x} INT1EN={:08x} INT1PEND={:08x} VINT0={:x} VINT1={:x} VCNT={:x} AUDOUT={:x} AUDIN={:x} DSPP_GW={:x} DSPP_PC={:x} DSPP_NR={:x} SEM={:x} DMAREQEN={:x} SETTMR0={:x} SETTMR1={:x} SLACK={:x} ADBIO={:x}",
            rd(0x48), rd(0x40), rd(0x68), rd(0x60), rd(0x08), rd(0x0c), rd(0x34),
            rd(0x24), rd(0x20), rd(0x17fc), rd(0x17f4), rd(0x17f8), rd(0x17d0),
            rd(0x304), rd(0x200), rd(0x208), rd(0x220), rd(0x84));
        println!(
            "vblank lines: {} {}",
            clio.vblank0_line(),
            clio.vblank1_line()
        );
    }
    // Histogram PC over the next chunk of single instructions.
    let mut histogram: HashMap<u32, u64> = HashMap::new();
    let mut hist2: HashMap<&'static str, u64> = HashMap::new();
    let mut clio_read_tally: HashMap<u32, u64> = HashMap::new();
    let vram_start = runner.machine.board.chips.vram().to_vec();
    let mut seen = 0;
    let mut seen_i = 0u64;
    for _ in 0..3_000_000u64 {
        let run = runner.machine.run(1);
        if run.stopped.is_some() {
            println!("stopped: {:?}", run.stopped);
            break;
        }
        let pc = runner.machine.cpu.instruction_address();
        *histogram.entry(pc).or_default() += 1;
        if pc == 0x8 {
            let lr = runner.machine.cpu.register(14);
            let a = (lr.wrapping_sub(4)) as usize;
            if a + 4 <= runner.machine.board.chips.dram.len() {
                let insn = u32::from_le_bytes(
                    runner.machine.board.chips.dram[a..a + 4]
                        .try_into()
                        .unwrap(),
                );
                if insn >> 24 == 0xef {
                    *hist2
                        .entry(
                            Box::leak(format!("swi_{:06x}", insn & 0xff_ffff).into_boxed_str())
                                as &str,
                        )
                        .or_default() += 1;
                    *hist2
                        .entry(
                            Box::leak(format!("swicaller_{:06x}", lr - 4).into_boxed_str()) as &str,
                        )
                        .or_default() += 1;
                }
            }
        }
        if pc == 0x1c {
            let clio = &mut runner.machine.board.chips.clio;
            println!(
                "fiq i={} pend0={:08x} en0={:08x} pend1={:08x} en1={:08x} vcnt={:x}",
                seen_i,
                clio.interrupt_pending(0),
                clio.interrupt_enable(0),
                clio.interrupt_pending(1),
                clio.interrupt_enable(1),
                clio.read(0x0340_0034),
            );
        }
        if seen_i % 200_000 == 0 {
            let clio = &mut runner.machine.board.chips.clio;
            println!(
                "i={} vblank1={} vcnt={:x} pend0={:08x} en0={:08x} pend1={:08x} en1={:08x} dspptick={:x}",
                seen_i,
                clio.vblank1_line(),
                clio.read(0x0340_0000 + 0x34),
                clio.interrupt_pending(0),
                clio.interrupt_enable(0),
                clio.interrupt_pending(1),
                clio.interrupt_enable(1),
                clio.read(0x0340_3FB8),
            );
            let dsp = &runner.machine.board.chips.dsp;
            println!("   dsp pc={:x} nr={:x}", dsp.pc(), dsp.nrc());
            let madam = &runner.machine.board.chips.madam;
            let mut stacks = String::new();
            for i in 0..4 {
                for j in 0..4 {
                    let v = madam.read_register(0x400 + i * 0x10 + j * 4).unwrap_or(0);
                    stacks.push_str(&format!(" {:x}", v));
                }
                stacks.push_str(" |");
            }
            println!(
                "   dmareq={:x} r2d[0..3]:{}",
                clio.read(0x0340_0000 + 0x304),
                stacks
            );
            let mut vstack = String::new();
            for i in 0..8u32 {
                let v = madam.read_register(0x580 + i * 4).unwrap_or(0);
                vstack.push_str(&format!(" {:x}", v));
            }
            println!("   vstack[580..59c]:{}", vstack);
            let mut sport_hits = 0u64;
            let mut madam_hits = 0u64;
            let mut vram_writes = 0u64;
            let mut vram_w_range = String::new();
            let mut lo = u32::MAX;
            let mut hi = 0u32;
            for rec in runner.machine.drain_access_trace() {
                if (0x0320_0000..0x0330_0000).contains(&rec.address) {
                    sport_hits += 1;
                    let page = ((rec.address - 0x0320_0000) >> 11) & 0x3f;
                    *hist2
                        .entry(if rec.write {
                            Box::leak(format!("sportW{:03x}", page).into_boxed_str()) as &str
                        } else {
                            Box::leak(format!("sportR{:03x}", page).into_boxed_str()) as &str
                        })
                        .or_default() += 1;
                } else if (0x0340_0000..0x0341_0000).contains(&rec.address) {
                    if !rec.write {
                        *clio_read_tally.entry(rec.address & 0xffff).or_default() += 1;
                    }
                } else if (0x0330_0000..0x0340_0000).contains(&rec.address) {
                    madam_hits += 1;
                    if rec.write && (0x100..=0x10c).contains(&(rec.address & 0xffff)) {
                        *hist2.entry("cel_command").or_default() += 1;
                    }
                } else if (0x0020_0000..0x0030_0000).contains(&rec.address) && rec.write {
                    vram_writes += 1;
                    lo = lo.min(rec.address);
                    hi = hi.max(rec.address);
                }
            }
            if vram_writes > 0 {
                vram_w_range = format!(" [{:x}-{:x}]", lo, hi);
            }
            println!(
                "   sport hits:{} madam:{} vram-writes:{}{} stopped:{:?}",
                sport_hits,
                madam_hits,
                vram_writes,
                vram_w_range,
                runner.machine.stopped()
            );
            let (cdma, cnext, cstat) = runner.machine.board.chips.cel_state();
            println!(
                "   cel: dma={:x?} next={:x?} status={:x}",
                cdma, cnext, cstat
            );
        }
        seen_i += 1;
        match pc {
            0x29624 => *hist2.entry("ctimerInt").or_default() += 1,
            0x296b4 => *hist2.entry("cMtimerInt").or_default() += 1,
            0x2b7e8 => *hist2.entry("SPORTFirqC").or_default() += 1,
            0x6bfc8 => *hist2.entry("AudioTimerIntHandler").or_default() += 1,
            _ => {}
        }
        if ((0x200..0x400).contains(&pc)
            || (0x20000..0x28000).contains(&pc)
            || (0x28000..0x30000).contains(&pc)
            || pc >= 0x40000)
            && seen < 40
        {
            seen += 1;
            println!("interesting pc={pc:08x} at instr boundary");
        }
        if (pc == 0x2883c || pc == 0x2880c) && seen < 80 {
            seen += 1;
            let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
            let dram = &runner.machine.board.chips.dram;
            let rd = |a: u32| -> u32 {
                let a = a as usize;
                if a + 4 <= dram.len() {
                    u32::from_le_bytes(dram[a..a + 4].try_into().unwrap())
                } else {
                    0xdead_beef
                }
            };
            let r5 = regs[5];
            let r0s = regs[0] as usize;
            let s: Vec<u8> = (0..24).map(|i| *dram.get(r0s + i).unwrap_or(&0)).collect();
            println!(
                "giveup@pc={pc:08x} r0={:08x} r1={:08x} r4={:x} r5={:08x} [r5+8]={:08x} str(r0)={:?}",
                regs[0], regs[1], regs[4], r5, rd(r5 + 8),
                String::from_utf8_lossy(&s)
            );
        }
        if pc == 0x284e8 {
            let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
            let sp = regs[13] as usize;
            let dram = &runner.machine.board.chips.dram;
            let mut stack = Vec::new();
            for i in 0..16 {
                let a = sp + i * 4;
                if a + 4 <= dram.len() {
                    stack.push(u32::from_le_bytes(dram[a..a + 4].try_into().unwrap()));
                }
            }
            println!(
                "burn-loop entry step={} lr={:08x} sp={:08x} regs={:x?} stack={:08x?}",
                runner.machine.cycles(),
                regs[14],
                regs[13],
                regs,
                stack
            );
            break;
        }
        if pc == 0x15338 && seen < 6 {
            seen += 1;
            let regs: Vec<u32> = (0..16).map(|r| runner.machine.cpu.register(r)).collect();
            let r8 = regs[8] as usize;
            let target = if r8 < runner.machine.board.chips.dram.len() {
                u32::from_le_bytes(
                    runner.machine.board.chips.dram[r8 & !3..(r8 & !3) + 4]
                        .try_into()
                        .unwrap(),
                )
            } else {
                0xdead_dead
            };
            let sp = regs[13] as usize;
            let want = u32::from_le_bytes(
                runner.machine.board.chips.dram[sp..sp + 4]
                    .try_into()
                    .unwrap(),
            );
            println!(
                "wait-loop: r8={:08x} [*r8]={:08x} [sp]={:08x} regs={:x?}",
                regs[8], target, want, regs
            );
        }
    }
    for rec in runner.machine.access_trace() {
        println!("trace: {rec:?}");
    }
    // --- Streaming-stall forensics -------------------------------------
    // CLIO DSPP handshake state: the semaphore word, its acknowledge, the
    // audio-frame tick counter and the INT_DSPP interrupt line (INT0 bit
    // 11). Read the tick twice across a short run to see if it advances.
    {
        let (sem, sem_ack, tick_a, pend0, en0) = {
            let clio = &mut runner.machine.board.chips.clio;
            (
                clio.read(0x0340_0000 + 0x17d0),
                clio.read(0x0340_0000 + 0x17d4),
                clio.read(0x0340_3FB8),
                clio.interrupt_pending(0),
                clio.interrupt_enable(0),
            )
        };
        let tick_b = if runner.machine.stopped().is_none() {
            runner.machine.run(200_000);
            runner.machine.board.chips.clio.read(0x0340_3FB8)
        } else {
            tick_a
        };
        println!(
            "dspp handshake: SEMAPHORE(17d0)={:08x} SEMAPHORE_ACK(17d4)={:08x} \
             tick(3fb8)={:x}->{:x} (delta {:x}) INT_DSPP(int0 bit11) pend={} en={} \
             pend0={:08x} en0={:08x}",
            sem,
            sem_ack,
            tick_a,
            tick_b,
            tick_b.wrapping_sub(tick_a),
            (pend0 >> 11) & 1,
            (en0 >> 11) & 1,
            pend0,
            en0,
        );
        println!(
            "clio read tally (CPU polls during the window): {:?}",
            clio_read_tally
        );
        let sem_reads = clio_read_tally.get(&0x17d0).copied().unwrap_or(0);
        let ack_reads = clio_read_tally.get(&0x17d4).copied().unwrap_or(0);
        println!(
            "semaphore polling: cpu read SEMAPHORE {} times, SEMAPHORE_ACK {} times{}",
            sem_reads,
            ack_reads,
            if sem_reads == 0 && ack_reads == 0 {
                " — CPU is NOT polling the DSPP semaphore; if a thread waits on \
                 it, it waits through the kernel, not a spin loop"
            } else {
                ""
            }
        );
    }
    scan_guest_items(&runner.machine.board.chips.dram);

    let mut rows: Vec<_> = histogram.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    println!("cycles={} top PCs:", runner.machine.cycles());
    for (k, v) in hist2.iter() {
        println!("  handler {k}: {v}");
    }
    {
        let drive = runner.machine.drive();
        println!(
            "drive: op={:?} data_pending={} status_pending={} free={}",
            drive.pending_operation(),
            drive.data_pending(),
            drive.status_pending(),
            drive.free_buffer_bytes()
        );
        let vram_end = runner.machine.board.chips.vram();
        let mut changed: Vec<usize> = Vec::new();
        for (i, (a, b)) in vram_start.iter().zip(vram_end.iter()).enumerate() {
            if a != b {
                changed.push(i);
            }
        }
        println!(
            "vram diff: {} bytes changed across window (regions: {:?})",
            changed.len(),
            changed
                .iter()
                .map(|i| i / 0x20000)
                .collect::<std::collections::BTreeSet<_>>()
        );
        std::fs::write("dram_idle2.bin", &runner.machine.board.chips.dram)
            .expect("dram dump");
        std::fs::write(
            "vram_idle2.bin",
            runner.machine.board.chips.vram(),
        )
        .expect("vram dump");
        std::fs::write("vram_idle.bin", vram_end).expect("vram dump");
    }
    for (pc, count) in rows.iter().take(40) {
        println!("  {pc:08x}  {count}");
    }
    println!("irq entry:");
    for a in (0x105e0usize..0x10600).step_by(4) {
        let w = u32::from_le_bytes(
            runner.machine.board.chips.dram[a..a + 4]
                .try_into()
                .unwrap(),
        );
        println!("  {a:08x}: {w:08x}");
    }
    println!("dispatch table:");
    for a in (0x18f20usize..0x18fc0).step_by(4) {
        let w = u32::from_le_bytes(
            runner.machine.board.chips.dram[a..a + 4]
                .try_into()
                .unwrap(),
        );
        println!("  {a:08x}: {w:08x}");
    }
    // Dump instructions around the hot loop (DRAM is host storage).
    let dram = &runner.machine.board.chips.dram;
    let lo = rows.iter().map(|r| r.0).min().unwrap_or(0) & !0xff;
    let hi = rows.iter().map(|r| r.0).max().unwrap_or(0);
    println!("code window {lo:08x}..{hi:08x}:");
    for a in (lo as usize..(hi as usize + 4).min(dram.len())).step_by(4) {
        let w = u32::from_le_bytes(dram[a..a + 4].try_into().unwrap());
        println!("  {:08x}: {:08x}", a, w);
    }
    Ok(())
}

// --- Guest OS structure scan (Portfolio kernel layout) ---------------------
//
// ItemNode (nodes.h, 0x24 bytes):
//   0x00 n_Next 0x04 n_Prev 0x08 n_SubsysType/n_Type/n_Priority/n_Flags
//   0x0C n_Size 0x10 n_Name 0x14 ver/rev/folio/item flags 0x18 n_Item
//   0x1C n_Owner 0x20 n_ReservedP
// Task (task.h, EXTERNAL_RELEASE offsets):
//   0x24 t_ThreadTask 0x30 t_WaitBits 0x34 t_SigBits 0x38 t_AllocatedSigs
//   0x3C t_StackBase 0x40 t_StackSize 0xA4 t_WaitItem 0xCC t_NumTaskLaunch
//   0xD0 t_Flags 0xD4 t_TasksLinkNode
// n_Flags state bits: TASK_READY=1 TASK_WAITING=2 TASK_RUNNING=4 TASK_SUPER=8

const NODE_ITEMVALID: u8 = 0x10;
const KERNELNODE: u8 = 1;
const TASKNODE: u8 = 5;
const SEMA4NODE: u8 = 7;
const MESSAGENODE: u8 = 9;
const MSGPORTNODE: u8 = 10;
const IOREQNODE: u8 = 14;

fn rd32(dram: &[u8], addr: u32, be: bool) -> u32 {
    let a = addr as usize;
    if a + 4 > dram.len() {
        return 0;
    }
    let b: [u8; 4] = dram[a..a + 4].try_into().unwrap();
    if be {
        u32::from_be_bytes(b)
    } else {
        u32::from_le_bytes(b)
    }
}

fn valid_name(dram: &[u8], ptr: u32) -> Option<String> {
    if ptr == 0 || ptr as usize >= dram.len() {
        return None;
    }
    let a = ptr as usize;
    let mut s = Vec::new();
    for i in 0..48 {
        let c = *dram.get(a + i)?;
        if c == 0 {
            break;
        }
        if !(0x20..0x7f).contains(&c) {
            return None;
        }
        s.push(c);
    }
    if s.len() < 2 {
        return None;
    }
    Some(String::from_utf8_lossy(&s).into_owned())
}

struct Item {
    addr: u32,
    be: bool,
    subsys: u8,
    ntype: u8,
    pri: u8,
    flags: u8,
    size: u32,
    name: String,
    item: u32,
    owner: u32,
}

fn scan_items(dram: &[u8]) -> Vec<Item> {
    let mut out = Vec::new();
    let len = dram.len();
    let mut off = 0usize;
    while off + 0x24 <= len {
        // Cheap byte-level pre-filter: subsys/type sane, ITEMVALID set.
        let subsys = dram[off + 8];
        let ntype = dram[off + 9];
        let pri = dram[off + 10];
        let flags = dram[off + 11];
        let plausible =
            (1..=15).contains(&subsys) && (1..=20).contains(&ntype) && flags & NODE_ITEMVALID != 0;
        if plausible {
            for be in [false, true] {
                let size = rd32(dram, off as u32 + 0x0c, be);
                if !(0x24..=0x800).contains(&size) || size % 4 != 0 {
                    continue;
                }
                let name_ptr = rd32(dram, off as u32 + 0x10, be);
                let item = rd32(dram, off as u32 + 0x18, be);
                if item == 0 {
                    continue;
                }
                let name = if name_ptr != 0 {
                    match valid_name(dram, name_ptr) {
                        Some(n) => n,
                        None => continue,
                    }
                } else {
                    String::new()
                };
                // The link pointers of a live item point into DRAM or are 0.
                let next = rd32(dram, off as u32, be);
                if next != 0 && next as usize >= len {
                    continue;
                }
                out.push(Item {
                    addr: off as u32,
                    be,
                    subsys,
                    ntype,
                    pri,
                    flags,
                    size,
                    name,
                    item,
                    owner: rd32(dram, off as u32 + 0x1c, be),
                });
                break;
            }
        }
        off += 4;
    }
    out
}

fn list_first(dram: &[u8], list_addr: u32, be: bool) -> (u32, u32) {
    // List: embedded Node (0x14 bytes) then anchor: flink at +0x14.
    (
        rd32(dram, list_addr + 0x14, be),
        rd32(dram, list_addr + 0x18, be),
    )
}

fn scan_guest_items(dram: &[u8]) {
    let items = scan_items(dram);
    println!(
        "guest item scan: {} candidate ItemNodes found in {} bytes of DRAM",
        items.len(),
        dram.len()
    );
    if items.is_empty() {
        println!("  (no items recognised — endianness or layout mismatch?)");
        return;
    }
    let be = items[0].be;
    println!(
        "  guest word endianness as stored: {}",
        if be { "big" } else { "little" }
    );

    let subsys_name = |s: u8| -> &'static str {
        match s {
            1 => "kernel",
            2 => "graphics",
            3 => "file",
            4 => "audio",
            5 => "math",
            7 => "jetstream",
            8 => "av",
            9 => "intl",
            _ => "?",
        }
    };

    // --- Tasks ------------------------------------------------------------
    println!("\n== Tasks (kernel TASKNODE) ==");
    let mut tasks: Vec<&Item> = items
        .iter()
        .filter(|i| i.subsys == KERNELNODE && i.ntype == TASKNODE)
        .collect();
    tasks.sort_by_key(|i| i.item);
    for t in &tasks {
        let a = t.addr;
        let wait_bits = rd32(dram, a + 0x30, be);
        let sig_bits = rd32(dram, a + 0x34, be);
        let alloc = rd32(dram, a + 0x38, be);
        let thread_of = rd32(dram, a + 0x24, be);
        let wait_item = rd32(dram, a + 0xa4, be);
        let state = if t.flags & 4 != 0 {
            "RUNNING"
        } else if t.flags & 2 != 0 {
            "WAITING"
        } else if t.flags & 1 != 0 {
            "READY"
        } else {
            "?"
        };
        let streaming = {
            let n = t.name.to_lowercase();
            n.contains("stream") || n.contains("audio") || n.contains("ds") || n.contains("sound")
        };
        println!(
            "  {:08x} item={:08x} pri={:3} {:7} waitbits={:08x} sigbits={:08x} alloc={:08x} waititem={:08x}{} {}{}",
            a,
            t.item,
            t.pri,
            state,
            wait_bits,
            sig_bits,
            alloc,
            wait_item,
            if thread_of != 0 { " thread" } else { "" },
            t.name,
            if streaming { "   <== streaming-related" } else { "" },
        );
    }

    // --- Semaphores -------------------------------------------------------
    println!("\n== Semaphores (kernel SEMA4NODE) ==");
    for s in items
        .iter()
        .filter(|i| i.subsys == KERNELNODE && i.ntype == SEMA4NODE)
    {
        let a = s.addr;
        let owner = rd32(dram, a + 0x28, be);
        let nest = rd32(dram, a + 0x2c, be);
        let (flink, _blink) = list_first(dram, a + 0x30, be);
        // Empty list: flink points back inside the list anchor itself.
        let empty = flink >= a + 0x30 && flink < a + 0x30 + 0x20;
        println!(
            "  {:08x} item={:08x} owner={:08x} nest={} waiters={} {}",
            a,
            s.item,
            owner,
            nest,
            if empty { "none" } else { "YES" },
            s.name,
        );
    }

    // --- MsgPorts and queued messages -------------------------------------
    println!("\n== MsgPorts (kernel MSGPORTNODE) ==");
    for p in items
        .iter()
        .filter(|i| i.subsys == KERNELNODE && i.ntype == MSGPORTNODE)
    {
        let a = p.addr;
        let signal = rd32(dram, a + 0x24, be);
        let list = a + 0x28;
        let (mut node, _) = list_first(dram, list, be);
        let mut count = 0u32;
        let mut first_names = Vec::new();
        while count < 64
            && node != 0
            && (node as usize) < dram.len()
            && !(node >= list && node < list + 0x20)
        {
            // node is the ItemNode of a Message queued here.
            let mp = rd32(dram, node + 0x34, be);
            let nm_ptr = rd32(dram, node + 0x10, be);
            let nm = valid_name(dram, nm_ptr).unwrap_or_default();
            if count < 4 {
                first_names.push(format!("{:08x}/{}", mp, nm));
            }
            count += 1;
            let nxt = rd32(dram, node, be);
            if nxt == node {
                break;
            }
            node = nxt;
        }
        println!(
            "  {:08x} item={:08x} signal={:08x} queued={} {} {}",
            a,
            p.item,
            signal,
            count,
            p.name,
            first_names.join(" "),
        );
    }

    // --- IOReqs -----------------------------------------------------------
    println!("\n== IOReqs (kernel IOREQNODE) ==");
    for r in items
        .iter()
        .filter(|i| i.subsys == KERNELNODE && i.ntype == IOREQNODE)
    {
        let a = r.addr;
        let dev = rd32(dram, a + 0x2c, be);
        let io_flags = rd32(dram, a + 0x58, be);
        let err = rd32(dram, a + 0x5c, be) as i32;
        let actual = rd32(dram, a + 0x54, be);
        let cmd = dram.get((a + 0x34) as usize).copied().unwrap_or(0);
        println!(
            "  {:08x} item={:08x} cmd={} dev={:08x} actual={} flags={:x}{} err={} {}",
            a,
            r.item,
            cmd,
            dev,
            actual,
            io_flags,
            if io_flags & 8 != 0 { " IO_WAITING" } else { "" },
            err,
            r.name,
        );
    }

    // --- Non-kernel streaming/audio items ---------------------------------
    println!("\n== Streaming/audio folio items (jetstream/av/audio subsystems) ==");
    for i in items.iter().filter(|i| matches!(i.subsys, 4 | 7 | 8)) {
        println!(
            "  {:08x} item={:08x} subsys={} type={} pri={} {}",
            i.addr,
            i.item,
            subsys_name(i.subsys),
            i.ntype,
            i.pri,
            i.name,
        );
    }

    // --- Blocked-task analysis --------------------------------------------
    println!("\n== Blocked task analysis ==");
    let by_item: HashMap<u32, &Item> = items.iter().map(|i| (i.item, i)).collect();
    let mut any = false;
    for t in &tasks {
        let waiting = t.flags & 2 != 0;
        let wait_item = rd32(dram, t.addr + 0xa4, be);
        let wait_bits = rd32(dram, t.addr + 0x30, be);
        if !waiting && wait_item == 0 {
            continue;
        }
        any = true;
        let resolution = match by_item.get(&wait_item) {
            Some(it) => format!(
                "{} '{}' (subsys {} type {} @ {:08x})",
                match (it.subsys, it.ntype) {
                    (KERNELNODE, SEMA4NODE) => "semaphore",
                    (KERNELNODE, MSGPORTNODE) => "msgport",
                    (KERNELNODE, MESSAGENODE) => "message",
                    (KERNELNODE, IOREQNODE) => "ioreq",
                    (KERNELNODE, TASKNODE) => "task",
                    _ => "item",
                },
                it.name,
                subsys_name(it.subsys),
                it.ntype,
                it.addr
            ),
            None if wait_item != 0 => format!("unrecognised item {:08x}", wait_item),
            None => "signal-only wait (no item)".to_string(),
        };
        println!(
            "  task '{}' pri={} waitbits={:08x} waits on: {}",
            t.name, t.pri, wait_bits, resolution
        );
    }
    if !any {
        println!("  no tasks in WAITING state found");
    }

    // --- Verdict: can the DataStream threads even exist yet? -------------
    println!("\n== Streaming-stall verdict ==");
    let streaming_tasks: Vec<&&Item> = tasks
        .iter()
        .filter(|t| {
            let n = t.name.to_lowercase();
            n.contains("stream") || n.contains("audio") || n.contains("ds") || n.contains("sound")
        })
        .collect();
    let av_items = items
        .iter()
        .filter(|i| matches!(i.subsys, 4 | 7 | 8))
        .count();
    if !streaming_tasks.is_empty() {
        println!(
            "  {} streaming-related task(s) exist:",
            streaming_tasks.len()
        );
        for t in &streaming_tasks {
            let wait_item = rd32(dram, t.addr + 0xa4, be);
            let wait_bits = rd32(dram, t.addr + 0x30, be);
            println!(
                "    '{}' state-flags={:x} waitbits={:08x} waititem={:08x}",
                t.name, t.flags, wait_bits, wait_item
            );
        }
    } else if av_items > 0 {
        println!(
            "  no streaming tasks, but {} audio/av/jetstream folio items exist —              streaming threads died or never spawned",
            av_items
        );
    } else {
        println!(
            "  NO DataStream/audio streaming threads exist in DRAM, and no audio/av/jetstream              folio items either."
        );
        println!(
            "  Only {} tasks total ({}), all kernel-internal: the boot stalls BEFORE the              streaming subsystem is created.",
            tasks.len(),
            tasks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")
        );
        println!(
            "  => the blocking condition is upstream of any wait item: check the drive/ISO              read path (drive op state) and why the kernel never launches the app shell."
        );
    }
}
