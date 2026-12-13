// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: ISO/IEC 9660:1988, by name per disc.rs; Brief 029, front.image.
//!
//! Host diagnostic: print the first bytes of a title's root-level "LaunchMe"
//! entry, so a mounted image's boot code can be inspected without running it.
//! The disc is a read-only input and its bytes are not interpreted beyond the
//! filesystem's own byte-exact resolution.

use retro3do_core::disc::Disc;
use retro3do_front::image::Image;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: hexdump_launchme PATH [NAME]")?;
    let name = args.next().unwrap_or_else(|| "LaunchMe".to_string());
    let image = Image::open(path)?;
    let mut disc = Disc::load(image)?;
    let mut bytes = Vec::new();
    disc.copy_file(&[name.as_bytes()], &mut bytes)?;
    let n = bytes.len().min(512);
    for (i, chunk) in bytes[..n].chunks(16).enumerate() {
        let mut hex = String::new();
        let mut ascii = String::new();
        for &b in chunk {
            hex.push_str(&format!("{b:02x} "));
            ascii.push(if (0x20..0x7f).contains(&b) {
                b as char
            } else {
                '.'
            });
        }
        println!("{i:04x}: {hex:<48} {ascii}");
    }
    // Also print the first 16 words as big-endian u32.
    println!("\nfirst 16 words (big-endian):");
    for w in bytes[..64].chunks(4) {
        print!("{:08x} ", u32::from_be_bytes(w.try_into().unwrap()));
    }
    println!();
    Ok(())
}
