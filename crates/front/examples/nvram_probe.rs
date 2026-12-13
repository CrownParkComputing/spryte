// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: what the battery-backed NVRAM holds after a run, and every
//! NVRAM bus access the machine makes while getting there.
//!
//! Usage: nvram_probe <rom> <disc> [advances] [log-from-quantum] [log-limit]
//!
//! `<disc>` of `-` is an empty drawer: the ROM runs with nothing mounted,
//! which is how the machine's own startup software comes to write its
//! filesystem into the store.
//!
//! Host experiment hooks, all optional:
//!   RETRO3DO_NVRAM_SEED=XX        fill the store with one byte value first
//!   RETRO3DO_NVRAM_SEED_FILE=PATH load an image into the store first
//!   RETRO3DO_NVRAM_OUT=PATH       write the store out when the run ends
//!
//! The access log is this emulator's own bus decode, recorded by
//! `Machine::set_access_trace`: cycle, direction, device offset, value and
//! the bus outcome. It is a measurement of this core, not of hardware.

use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::{Device as BusDevice, MemoryMap, Outcome};
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

fn outcome_label(outcome: Outcome) -> String {
    match outcome {
        Outcome::Delivered { .. } => "delivered".to_string(),
        Outcome::Aborted(abort) => format!("ABORT:{}", abort.name()),
        Outcome::Unmapped => "unmapped".to_string(),
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom = PathBuf::from(args.next().ok_or("usage: nvram_probe <rom> <disc> [adv]")?);
    let disc = PathBuf::from(args.next().ok_or("usage: nvram_probe <rom> <disc> [adv]")?);
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2000);
    let log_from: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(u64::MAX);
    let log_limit: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(400);

    let image = std::fs::read(&rom).map_err(|e| e.to_string())?;
    // "-" means an empty drawer: the machine runs with no disc mounted, so
    // the ROM's own startup software is the only thing executing.
    let empty_drawer = disc.as_os_str() == "-";
    let disc = if empty_drawer {
        None
    } else {
        Some(Disc::open(&disc).map_err(|e| e.to_string())?)
    };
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
    runner.machine.set_access_trace(true);
    match disc {
        Some(disc) => runner.boot(&image, disc, Profile::Original)?,
        None => {
            runner.machine.set_profile(Profile::Original);
            runner.machine.boot(&image)?;
        }
    }
    // Host experiment hook: start the battery-backed store from something
    // other than a blank part. RETRO3DO_NVRAM_SEED=XX fills it with one byte
    // value; RETRO3DO_NVRAM_SEED_FILE=PATH loads an image.
    if let Some(text) = std::env::var_os("RETRO3DO_NVRAM_SEED") {
        let text = text.to_string_lossy().to_string();
        let byte = u8::from_str_radix(text.trim_start_matches("0x"), 16)
            .map_err(|e| format!("RETRO3DO_NVRAM_SEED: {e}"))?;
        runner.machine.restore_nvram(&vec![byte; 0x8000]);
        println!("seeded NVRAM with {byte:#04x}");
    }
    if let Some(path) = std::env::var_os("RETRO3DO_NVRAM_SEED_FILE") {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        runner.machine.restore_nvram(&bytes);
        println!(
            "seeded NVRAM from {} ({} bytes)",
            PathBuf::from(&path).display(),
            bytes.len()
        );
    }

    let mut peak = 0usize;
    let mut peak_at = 0u64;
    // Per-quantum NVRAM traffic, and how each access ended.
    let mut by_quantum: Vec<(u64, u64, u64)> = Vec::new();
    let mut outcomes: BTreeMap<String, u64> = BTreeMap::new();
    let mut logged: Vec<String> = Vec::new();
    let mut offsets_read: BTreeMap<u32, u64> = BTreeMap::new();
    let mut offsets_written: BTreeMap<u32, u64> = BTreeMap::new();
    let mut values_read: BTreeMap<u32, u64> = BTreeMap::new();

    for quantum in 0..limit {
        runner.advance()?;
        let mut reads = 0u64;
        let mut writes = 0u64;
        for record in runner.machine.drain_access_trace() {
            if record.device != BusDevice::Nvram {
                continue;
            }
            let label = format!(
                "{}{}",
                if record.write { "W" } else { "R" },
                outcome_label(record.outcome)
            );
            *outcomes.entry(label).or_default() += 1;
            if record.write {
                writes += 1;
                *offsets_written.entry(record.offset).or_default() += 1;
            } else {
                reads += 1;
                *offsets_read.entry(record.offset).or_default() += 1;
                *values_read.entry(record.value).or_default() += 1;
            }
            if quantum >= log_from && logged.len() < log_limit {
                logged.push(format!(
                    "q{quantum} c{} {} addr {:#010x} off {:#07x} w{:?} val {:#04x} {}",
                    record.cycle,
                    if record.write { "W" } else { "R" },
                    record.address,
                    record.offset,
                    record.width,
                    record.value,
                    outcome_label(record.outcome),
                ));
            }
        }
        if reads != 0 || writes != 0 {
            by_quantum.push((quantum, reads, writes));
        }
        if quantum < 8 {
            let n = runner.machine.nvram().iter().filter(|b| **b != 0).count();
            let first: Vec<String> = runner
                .machine
                .nvram()
                .iter()
                .take(8)
                .map(|b| format!("{b:02x}"))
                .collect();
            println!(
                "after quantum {quantum}: {n} non-zero bytes, first 8 = {}",
                first.join(" ")
            );
        }
        if quantum % 50 == 0 {
            let n = runner.machine.nvram().iter().filter(|b| **b != 0).count();
            if n > peak {
                peak = n;
                peak_at = quantum;
            }
        }
    }

    if let Some(path) = std::env::var_os("RETRO3DO_NVRAM_OUT") {
        std::fs::write(&path, runner.machine.nvram()).map_err(|e| e.to_string())?;
        println!("wrote NVRAM image to {}", PathBuf::from(&path).display());
    }
    println!("NVRAM peak non-zero during the run: {peak} bytes, at quantum {peak_at}");
    let (reads, writes, landed, bits, max) = runner.machine.board.chips.slowbus.nvram_traffic();
    println!(
        "NVRAM: {reads} reads, {writes} writes, {landed} landed, value bits {bits:#010x}, highest offset {max:#x}"
    );
    println!("bus outcomes: {outcomes:?}");
    println!(
        "distinct offsets: {} read, {} written; distinct values read: {}",
        offsets_read.len(),
        offsets_written.len(),
        values_read.len()
    );
    println!(
        "offset extents: read {:#x}..={:#x}, written {:#x}..={:#x}",
        offsets_read.keys().next().copied().unwrap_or(0),
        offsets_read.keys().next_back().copied().unwrap_or(0),
        offsets_written.keys().next().copied().unwrap_or(0),
        offsets_written.keys().next_back().copied().unwrap_or(0),
    );
    let mut values: Vec<_> = values_read.iter().collect();
    values.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
    print!("values read (top 12):");
    for (value, count) in values.into_iter().take(12) {
        print!(" {value:#04x}x{count}");
    }
    println!();
    print!("quanta with NVRAM traffic (first 40, quantum:R/W):");
    for (quantum, reads, writes) in by_quantum.iter().take(40) {
        print!(" {quantum}:{reads}/{writes}");
    }
    if by_quantum.len() > 40 {
        print!(" ... {} quanta in total", by_quantum.len());
    }
    println!();
    let nvram = runner.machine.nvram();
    let nonzero = nvram.iter().filter(|b| **b != 0).count();
    println!("NVRAM: {} bytes, {nonzero} non-zero", nvram.len());
    print!("first 64 bytes:");
    for (i, b) in nvram.iter().take(64).enumerate() {
        if i % 16 == 0 {
            print!("\n  {i:04x}:");
        }
        print!(" {b:02x}");
    }
    println!();
    if !logged.is_empty() {
        println!(
            "--- NVRAM accesses from quantum {log_from} ({} shown) ---",
            logged.len()
        );
        for line in logged {
            println!("{line}");
        }
    }
    Ok(())
}
