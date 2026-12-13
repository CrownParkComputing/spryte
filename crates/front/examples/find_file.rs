// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: search a disc image's whole tree for named files and print
//! each hit with its block layout.
//!
//! Usage: find_file <image> <name>

use retro3do_core::disc::Disc;
use retro3do_front::image::Image;

fn walk(entry: &retro3do_core::disc::Entry, name: &str, path: &str, depth: usize) {
    let Some(children) = &entry.children else {
        return;
    };
    for child in children {
        let child_name = String::from_utf8_lossy(&child.name).to_string();
        let full = format!("{path}/{child_name}");
        if child_name.eq_ignore_ascii_case(name) {
            println!(
                "{full}: byte_len={} blocks={} copies={:?}",
                child.byte_len, child.blocks, child.copies
            );
        }
        if depth > 0 {
            walk(child, name, &full, depth - 1);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: find_file <image> <name>")?;
    let name = args.next().ok_or("usage: find_file <image> <name>")?;
    let image = Image::with_memory_limit(&path, 0)?;
    let disc = Disc::load(image)?;
    walk(disc.root(), &name, "", 6);
    Ok(())
}
