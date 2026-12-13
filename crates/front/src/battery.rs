// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Authority: Panasonic FZ-1 Technical Guide (US), section 3-1-4 "Slow Bus
//! (ROM and SAAM Bus)" (printed p.3-3): "SRAM area is assigned in the
//! 03140000 to 031?FFFF range, but only the lower byte (8 bits) of the word
//! (32 bits) is meaningful... SRAM is backed up by Lithium battery. The
//! BA6162F (IC400) controls SRAM battery backup."; Opera Hardware
//! Specification (1993-08-18), section 2.8.2 "NVRAM (SlowBus)" (printed
//! p.31): "Then NVRAM capability is currently implemented as 32Kbytes of
//! battery backed up SAAM."; Brief 015 (host wiring policy).
//!
//! The battery is the one part of this machine a host cannot emulate by
//! running it: it is what the hardware keeps while the power is off. A host
//! file stands in for the lithium cell. Loading it before the first
//! instruction and writing it back when the run ends is the whole contract,
//! and it is what makes two runs of this emulator continuous in the way two
//! sessions on a real console are.
//!
//! The corpus gives the part's address, width, size and battery backing and
//! says nothing whatever about what it holds. This module therefore invents
//! nothing: a file that is not there is a store that has never been written,
//! which is an ordinary state of a machine rather than a host failure, and
//! the bytes written back are the store exactly as the machine left it. The
//! system software in the ROM writes its own filesystem into the store when
//! it runs; see docs/investigations.md for the measurement.

use std::io;
use std::path::{Path, PathBuf};

use retro3do_core::machine::Machine;

/// Load the host's stand-in for the battery into the non-volatile store.
///
/// Returns how many bytes the file supplied. Zero means there was no file,
/// which leaves the store exactly as the machine made it.
///
/// Authority: Technical Guide, section 3-1-4 (printed p.3-3).
pub fn restore(machine: &mut Machine, path: &Path) -> Result<usize, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            machine.restore_nvram(&bytes);
            Ok(bytes.len())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(format!("read NVRAM {}: {error}", path.display())),
    }
}

/// Write the whole non-volatile store back to the host's battery file.
///
/// The image is the store exactly, so the next run reads back what this one
/// left. The file is written beside its destination and renamed into place,
/// so an interrupted write cannot leave a half-written store behind.
///
/// Authority: Opera Hardware Specification, section 2.8.2 (printed p.31);
/// Technical Guide, section 3-1-4 (printed p.3-3).
pub fn persist(machine: &Machine, path: &Path) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create NVRAM directory {}: {error}", parent.display()))?;
    }
    let temporary = temporary_beside(path);
    std::fs::write(&temporary, machine.nvram())
        .map_err(|error| format!("write NVRAM {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("commit NVRAM {}: {error}", path.display()))
}

/// The sibling the image is written to before being renamed into place.
fn temporary_beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    //! Authority: Panasonic FZ-1 Technical Guide (US), section 3-1-4
    //! (printed p.3-3); Opera Hardware Specification (1993-08-18),
    //! section 2.8.2 (printed p.31). The tests assert only what those
    //! passages state: the store is 32 K bytes, it is battery backed, and
    //! nothing here claims anything about what it holds.
    use super::*;
    use retro3do_core::clio::Revision;
    use retro3do_core::memory::{Device, MemoryMap};
    use retro3do_core::profile::Profile;

    /// 0x8000 bytes, from section 2.8.2's "32Kbytes of battery backed up SAAM".
    const STORE_BYTES: usize = 0x8000;

    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "retro3do-battery-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn machine() -> Machine {
        Machine::new(
            Profile::Original,
            Revision::Red,
            0x0102_0000,
            MemoryMap::default(),
        )
    }

    /// The store seen the way the CPU sees it: one byte per 32-bit word on
    /// the slow bus (Technical Guide, section 3-1-4, printed p.3-3).
    fn poke(machine: &mut Machine, byte: usize, value: u8) {
        machine
            .board
            .chips
            .slowbus
            .write(Device::Nvram, (byte * 4) as u32, u32::from(value));
    }

    fn peek(machine: &Machine, byte: usize) -> u32 {
        machine
            .board
            .chips
            .slowbus
            .read(Device::Nvram, (byte * 4) as u32)
    }

    #[test]
    fn a_battery_file_that_is_not_there_is_a_store_that_was_never_written() {
        //! A machine whose store has never been written is an ordinary
        //! machine, not a host failure: the corpus describes a battery-backed
        //! part and says nothing that makes an unwritten one an error.
        let scratch = ScratchDir::new("absent");
        let mut machine = machine();
        let supplied = restore(&mut machine, &scratch.join("nvram.bin"))
            .expect("an absent battery file is not an error");
        assert_eq!(supplied, 0, "no file supplied no bytes");
        assert_eq!(machine.nvram().len(), STORE_BYTES);
        assert!(
            machine.nvram().iter().all(|byte| *byte == 0),
            "the store is left exactly as the machine made it"
        );
    }

    #[test]
    fn the_battery_file_carries_every_byte_of_the_store_to_the_next_machine() {
        //! "SRAM is backed up by Lithium battery" (Technical Guide, section
        //! 3-1-4, printed p.3-3): what one run leaves in the 32 K byte store
        //! is what the next run finds, first cell to last.
        let scratch = ScratchDir::new("round-trip");
        let path = scratch.join("nvram.bin");

        let mut written = machine();
        for (byte, value) in [(0usize, 0x3du8), (1, 0x01), (0x4000, 0xa5), (0x7fff, 0xfe)] {
            poke(&mut written, byte, value);
        }
        persist(&written, &path).expect("the store is written back");
        assert_eq!(
            std::fs::read(&path).unwrap().len(),
            STORE_BYTES,
            "the image is the whole 32 K byte part"
        );

        let mut restored = machine();
        assert_eq!(peek(&restored, 0), 0, "a fresh machine has its own store");
        let supplied = restore(&mut restored, &path).expect("the battery file loads");
        assert_eq!(supplied, STORE_BYTES);
        for (byte, value) in [(0usize, 0x3du32), (1, 0x01), (0x4000, 0xa5), (0x7fff, 0xfe)] {
            assert_eq!(
                peek(&restored, byte),
                value,
                "byte {byte:#x} came back through the bus"
            );
        }
        assert_eq!(peek(&restored, 2), 0, "and an untouched cell is untouched");
    }

    #[test]
    fn a_store_that_cannot_be_written_is_reported_rather_than_lost() {
        //! Only an absent file is ordinary. Any other I/O failure is a host
        //! failure and is reported, so a run never believes it saved.
        let scratch = ScratchDir::new("unwritable");
        let path = scratch.join("nvram.bin");
        std::fs::create_dir(&path).unwrap();
        let machine = machine();
        let error = persist(&machine, &path).expect_err("a directory is not a battery file");
        assert!(
            error.contains("NVRAM"),
            "the failure names the store: {error}"
        );

        let mut machine = machine;
        let error = restore(&mut machine, &path).expect_err("a directory is not a battery file");
        assert!(
            error.contains("read NVRAM"),
            "the failure names the read: {error}"
        );
    }
}
