// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: dump every 2048-byte user-data sector the front-end reader
//! produces for a disc image, so it can be compared byte-for-byte with a
//! reference extraction of the same container.
//!
//! Usage: sector_dump <image> <out.bin>

use std::io::Write;

use retro3do_front::image::Image;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: sector_dump <image> <out.bin>")?;
    let out = args.next().ok_or("usage: sector_dump <image> <out.bin>")?;
    let mut image = Image::open(path)?;
    let sectors = image.sector_count();
    let mut file = std::fs::File::create(out)?;
    let mut buffer = [0u8; 2048];
    for lba in 0..sectors {
        image.read_sector(lba, &mut buffer)?;
        file.write_all(&buffer)?;
    }
    file.flush()?;
    println!("wrote {sectors} sectors");
    Ok(())
}
