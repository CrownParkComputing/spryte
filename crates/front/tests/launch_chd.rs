// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Opera Hardware Specification (1993-08-18), section 6.1.2;
//! ISO/IEC 9660:1988, clauses 7-9; Brief 029, front.image; core::launch,
//! host test seam; chd 0.4.0, writer API.
//!
//! C4 end-to-end proof: a `.chd` container mounts through `Image::open`,
//! its root-level "LaunchMe" entry resolves through `core::disc::Disc`,
//! and that entry's own first instruction executes through `Machine::boot`.
//! Synthetic container only; no CPU, drive or filesystem hardware is
//! exercised beyond what core::launch already claims.

use retro3do_core::{
    clio::Revision, launch, machine::Machine, memory::MemoryMap, profile::Profile,
};
use retro3do_front::image::Image;

use chd::header::CodecType;
use chd::metadata::KnownMetadata;
use chd::write::{ChdWriteOptions, ChdWriter};
use std::io::Write;

const FRAME_BYTES: usize = 2448;
const SECTOR_BYTES: usize = 2048;

fn both32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    data[offset + 4..offset + 8].copy_from_slice(&value.to_be_bytes());
}

fn both16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    data[offset + 2..offset + 4].copy_from_slice(&value.to_be_bytes());
}

/// ISO/IEC 9660:1988, clause 9.1: one directory record for `name`.
fn record(name: &[u8], block: u32, bytes: u32, dir: bool) -> Vec<u8> {
    let mut data = vec![0; 33 + name.len() + usize::from(name.len().is_multiple_of(2))];
    data[0] = data.len() as u8;
    both32(&mut data, 2, block);
    both32(&mut data, 10, bytes);
    data[25] = if dir { 2 } else { 0 };
    both16(&mut data, 28, 1);
    data[32] = name.len() as u8;
    data[33..33 + name.len()].copy_from_slice(name);
    data
}

/// A minimal standalone ISO/IEC 9660 image, as in core::launch's own fixture:
/// the volume descriptor set starts at sector 16 with the primary volume
/// descriptor, the terminator follows at sector 17, the root directory is at
/// LBA 19 holding a "LaunchMe" file record, with its bytes at LBA 20.
fn launch_me_iso(code: &[u8]) -> Vec<u8> {
    let mut image = vec![0u8; 24 * SECTOR_BYTES];
    let root = record(&[0], 19, 2048, true);
    {
        let pvd = &mut image[16 * SECTOR_BYTES..17 * SECTOR_BYTES];
        pvd[0] = 1;
        pvd[1..7].copy_from_slice(b"CD001\x01");
        pvd[40..72].copy_from_slice(b"LAUNCH ME CHD TEST              ");
        both32(pvd, 80, 24);
        both16(pvd, 120, 1);
        both16(pvd, 124, 1);
        both16(pvd, 128, 2048);
        pvd[156..156 + root.len()].copy_from_slice(&root);
        pvd[881] = 1;
    }
    {
        let term = &mut image[17 * SECTOR_BYTES..18 * SECTOR_BYTES];
        term[0] = 255;
        term[1..7].copy_from_slice(b"CD001\x01");
    }
    let entries = [
        root,
        record(&[1], 19, 2048, true),
        record(b"LaunchMe", 20, code.len() as u32, false),
    ];
    image[20 * SECTOR_BYTES..20 * SECTOR_BYTES + code.len()].copy_from_slice(code);
    let dir = &mut image[19 * SECTOR_BYTES..20 * SECTOR_BYTES];
    let mut offset = 0;
    for entry in entries {
        dir[offset..offset + entry.len()].copy_from_slice(&entry);
        offset += entry.len();
    }
    image
}

/// Writes `sectors` as a single-track `MODE1` CD-ROM CHD: chdman's un-raw
/// data-only layout, 2048 sector bytes per 2448-byte frame, no sync/header.
fn write_mode1_chd(path: &std::path::Path, sectors: &[u8]) {
    let frames = sectors.len() / SECTOR_BYTES;
    let options = ChdWriteOptions::new((frames * FRAME_BYTES) as u32, FRAME_BYTES as u32)
        .compression(&[CodecType::HuffV5]);
    let mut writer = ChdWriter::new(std::fs::File::create(path).unwrap(), options).unwrap();
    writer
        .add_metadata(
            KnownMetadata::CdRomTrack2,
            format!(
                "TRACK:1 TYPE:MODE1 SUBTYPE:NONE FRAMES:{frames} PREGAP:0 PGTYPE:MODE1 PGSUB:NONE POSTGAP:0\0"
            )
            .as_bytes(),
            false,
        )
        .unwrap();
    let mut data = vec![0u8; frames * FRAME_BYTES];
    for (index, sector) in sectors.as_chunks::<SECTOR_BYTES>().0.iter().enumerate() {
        data[index * FRAME_BYTES..][..SECTOR_BYTES].copy_from_slice(sector);
    }
    writer.write_all(&data).unwrap();
    writer.finish().unwrap();
}

#[test]
fn a_chd_mounts_and_its_launch_me_entry_executes() {
    // ARM MOV R0, R0 (0xe1a00000), big-endian: a harmless, recognisable
    // first instruction so a successful single step is unambiguous.
    let code = 0xe1a0_0000u32.to_be_bytes();
    let dir = std::env::temp_dir().join(format!("retro3do-launch-chd-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("launch_me.chd");
    write_mode1_chd(&path, &launch_me_iso(&code));

    let image = Image::open(&path).unwrap();
    let mut machine = Machine::new(
        Profile::Original,
        Revision::Green,
        0x0102_0000,
        MemoryMap::default(),
    );
    machine.cpu.configuration.big_endian = true;
    let run = launch::boot_launch_me(&mut machine, image).unwrap();
    assert_eq!(run.instructions, 1);
    assert_eq!(run.stopped, None);

    std::fs::remove_dir_all(&dir).unwrap();
}
