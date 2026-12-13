// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Diagnostic: list the root directory entries of a 3DO disc image.
//! Usage: disc_list <chd|iso|cue|bin>
use retro3do_core::disc::Disc;
use retro3do_front::image::Image;

fn walk(entry: &retro3do_core::disc::Entry, depth: usize, prefix: &str) {
    if let Some(children) = &entry.children {
        for child in children {
            let name = String::from_utf8_lossy(&child.name);
            println!(
                "{:indent$}{prefix}{name}  len={} blocks={} dir={}",
                "",
                child.byte_len,
                child.blocks,
                child.children.is_some(),
                indent = depth * 2
            );
            if depth < 1 {
                walk(child, depth + 1, &format!("{name}/"));
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: disc_list <image>")?;
    let image = Image::with_memory_limit(&path, 0)?;
    let disc = Disc::load(image)?;
    println!(
        "volume: {:?} {:?} blocks={}",
        disc.volume().format,
        String::from_utf8_lossy(&disc.volume().identifier),
        disc.volume().blocks
    );
    walk(disc.root(), 0, "");
    Ok(())
}
