// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: print the block numbers a disc's filesystem assigns to a
//! named root-level file, so a guest's read pattern can be compared with the
//! layout the image actually holds.
//!
//! Usage: file_blocks <image> <name>

use retro3do_core::disc::Disc;
use retro3do_front::image::Image;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: file_blocks <image> <name>")?;
    let name = args.next().ok_or("usage: file_blocks <image> <name>")?;
    let image = Image::with_memory_limit(&path, 0)?;
    let disc = Disc::load(image)?;
    let root = disc.root();
    for child in root.children.iter().flatten() {
        if child.name.eq_ignore_ascii_case(name.as_bytes()) {
            println!(
                "{}: byte_len={} blocks={} copies={:?}",
                String::from_utf8_lossy(&child.name),
                child.byte_len,
                child.blocks,
                child.copies
            );
            let mut blocks: Vec<u32> = Vec::new();
            for &start in &child.copies {
                for i in 0..child.blocks {
                    blocks.push(start + i);
                }
            }
            println!("  first 32 blocks: {:?}", &blocks[..blocks.len().min(32)]);
            println!("  block range: {}..{}", blocks[0], blocks[blocks.len() - 1]);
        }
    }
    Ok(())
}
