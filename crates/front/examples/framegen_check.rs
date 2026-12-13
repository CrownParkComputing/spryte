// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
//!
//! Quality and timing check for frame generation.
//!
//! usage: framegen_check <dir of host-NNNNN.ppm or native-NNNNN.ppm> <png out dir> [examples]
//!
//! Prefers `host-NNNNN.ppm` (the native-resolution field-presented picture that
//! `PlayingPipeline` hands to `FrameGen`, where each file is one instant in time)
//! and falls back to `native-NNNNN.ppm` if no `host-` files exist.
//!
//! For each odd picture whose neighbours differ from it and from each other,
//! the even neighbours on both sides are used to regenerate it, and the result
//! is scored (PSNR against the real picture) next to "repeat previous" and a
//! 50/50 blend. Reports mean PSNR, time per generated field, and saves example
//! triples (previous, generated, next, plus real middle) as PNGs.

use std::path::{Path, PathBuf};
use std::time::Instant;

use retro3do_front::framegen::{blend, interpolate, psnr, Scratch};

/// Read a binary PPM (P6, maxval 255) into pixels and its size.
fn read_ppm(path: &Path) -> Result<(usize, usize, Vec<[u8; 3]>), String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut at = 0;
    let mut fields = Vec::new();
    while fields.len() < 4 {
        while data[at].is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !data[at].is_ascii_whitespace() {
            at += 1;
        }
        fields.push(String::from_utf8_lossy(&data[start..at]).to_string());
    }
    at += 1;
    if fields[0] != "P6" {
        return Err("not P6".into());
    }
    let w: usize = fields[1].parse().map_err(|_| "width")?;
    let h: usize = fields[2].parse().map_err(|_| "height")?;
    let pixels = data[at..at + w * h * 3].as_chunks::<3>().0.to_vec();
    Ok((w, h, pixels))
}

/// Save pixels as a PNG.
fn save_png(path: PathBuf, w: usize, h: usize, pixels: &[[u8; 3]]) -> Result<(), String> {
    image::RgbImage::from_raw(w as u32, h as u32, pixels.as_flattened().to_vec())
        .ok_or("size")?
        .save(path)
        .map_err(|e| e.to_string())
}

/// List sorted capture PPMs in `dir`, preferring `host-NNNNN.ppm` over `native-NNNNN.ppm`.
fn list_captures(dir: &Path) -> Result<(&'static str, Vec<PathBuf>), String> {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    for prefix in ["host-", "native-"] {
        let mut names: Vec<PathBuf> = entries
            .iter()
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".ppm"))
            })
            .cloned()
            .collect();
        if !names.is_empty() {
            names.sort();
            return Ok((prefix, names));
        }
    }
    Err("no host-*.ppm or native-*.ppm found".into())
}

/// Entry point: load captured fields, benchmark and score frame generation, and save example PNGs.
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("need capture dir")?);
    let out = PathBuf::from(args.next().ok_or("need png dir")?);
    let examples: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(6);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let (prefix, names) = list_captures(&dir)?;
    let mut frames = Vec::new();
    let (mut w, mut h) = (0, 0);
    for n in &names {
        let (fw, fh, p) = read_ppm(n)?;
        (w, h) = (fw, fh);
        frames.push(p);
    }
    let distinct = frames.windows(2).filter(|p| p[0] != p[1]).count();
    println!(
        "{} {prefix}*.ppm pictures {w}x{h}, {} of {} consecutive pairs differ",
        frames.len(),
        distinct,
        frames.len().saturating_sub(1)
    );
    let mut scratch = Scratch::default();
    let mut made = Vec::new();
    let mut blended = Vec::new();
    // Warm up scratch buffers once so timing reflects steady-state per-field cost.
    if frames.len() >= 3 {
        interpolate(&frames[0], &frames[2], w, h, &mut scratch, &mut made);
    }
    let (mut sum_gen, mut sum_rep, mut sum_blend) = (0.0, 0.0, 0.0);
    let mut wins = 0;
    let mut count = 0;
    let mut times = Vec::new();
    let mut scored: Vec<(f64, usize)> = Vec::new();
    let mut i = 1;
    while i + 1 < frames.len() {
        let (prev, real, next) = (&frames[i - 1], &frames[i], &frames[i + 1]);
        if prev != real && real != next && prev != next {
            let t = Instant::now();
            let ok = interpolate(prev, next, w, h, &mut scratch, &mut made);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            assert!(ok.is_some());
            blend(prev, next, &mut blended);
            let (g, r, b) = (psnr(&made, real), psnr(prev, real), psnr(&blended, real));
            sum_gen += g;
            sum_rep += r;
            sum_blend += b;
            wins += usize::from(g > r && g > b);
            count += 1;
            scored.push((g - b, i));
        }
        i += 2;
    }
    if count == 0 {
        return Err("no usable triples".into());
    }
    let n = count as f64;
    println!("triples scored: {count}; generated beats both on {wins}");
    println!(
        "mean PSNR dB: generated {:.2}  repeat-previous {:.2}  50/50 blend {:.2}",
        sum_gen / n,
        sum_rep / n,
        sum_blend / n
    );
    times.sort_by(f64::total_cmp);
    println!(
        "time per generated field ms: mean {:.3}  median {:.3}  p95 {:.3}  max {:.3}",
        times.iter().sum::<f64>() / n,
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() - 1]
    );
    // Examples: spread across the gain ranking.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    for k in 0..examples.min(scored.len()) {
        let i = scored[k * scored.len() / examples.min(scored.len())].1;
        let (prev, real, next) = (&frames[i - 1], &frames[i], &frames[i + 1]);
        interpolate(prev, next, w, h, &mut scratch, &mut made);
        for (tag, pixels) in [
            ("1-previous", prev),
            ("2-generated", &made),
            ("3-next", next),
            ("4-real-middle", real),
        ] {
            save_png(out.join(format!("ex{k}-{tag}.png")), w, h, pixels)?;
        }
        blend(prev, next, &mut blended);
        println!(
            "example {k}: pictures {}..{} (real middle {}); generated {:.2} dB, repeat {:.2} dB, blend {:.2} dB",
            i - 1,
            i + 1,
            i,
            psnr(&made, real),
            psnr(prev, real),
            psnr(&blended, real),
        );
    }
    Ok(())
}
