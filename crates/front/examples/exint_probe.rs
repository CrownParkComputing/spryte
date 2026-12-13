// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: watch the expansion-bus interrupt condition (INT0 bit 2,
//! EXINT) against the CD endpoint's poll byte while a title runs.
//! Usage: exint_probe <rom> <disc> [advances] [every]
//! Headless; writes nothing into the repository.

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
    let rom_path = PathBuf::from(
        args.next()
            .ok_or("usage: exint_probe <rom> <disc> [adv] [every]")?,
    );
    let disc_path = PathBuf::from(
        args.next()
            .ok_or("usage: exint_probe <rom> <disc> [adv] [every]")?,
    );
    let limit: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(6000);
    let every: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(500);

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

    for i in 0..limit {
        runner.advance()?;
        if i % every != 0 {
            continue;
        }
        let c = retro3do_core::clio::CLIO_ADDR;
        let (pend, en) = {
            let clio = &mut runner.machine.board.chips.clio;
            (clio.read(c + 0x40), clio.read(c + 0x48))
        };
        let dev = runner.machine.board.chips.clio.xbus().device0();
        let poll = dev.host_poll();
        let pending = dev.pending();
        let (status, data) = {
            let d = dev.drive_ref();
            (d.status_pending(), d.data_pending())
        };
        // D0-D2 are the per-FIFO interrupt enables; D4-D6 the matching valids.
        let enables = poll & 0x07;
        let valids = (poll >> 4) & 0x07;
        let request = enables & valids;
        println!(
            "adv={i:<6} poll={poll:02x} en={enables:03b} valid={valids:03b} req={request:03b} \
             exint_level={} INT0PEND.b2={} INT0EN.b2={} armed={} drive[op={pending:?} status={status} data={data}]",
            request != 0,
            (pend >> 2) & 1,
            (en >> 2) & 1,
            ((pend & en) >> 2) & 1,
        );
    }
    Ok(())
}
