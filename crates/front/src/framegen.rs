// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
//!
//! Frame generation: a motion-compensated in-between picture for the second
//! field of a pair the game scanned twice. It reads two finished RGB pictures
//! and writes a third; it never touches the emulated machine.
//!
//! Method: two-level hierarchical bilateral block matching with full-integer
//! displacements. At half resolution (8x8 blocks = 16x16 full-res) a coarse
//! motion field is found and median-filtered; each full-resolution 8x8 block
//! then refines around its coarse predictor and neighbours, testing both even
//! and odd integer displacements `(vx, vy)` between `prev` and `next`. After a
//! 3x3 median pass, each block verifies its vector against zero motion and
//! falls back to `(0, 0)` (a plain 50/50 blend) where matching is poor or
//! gains nothing.

/// Edge of a matching block, in pixels.
const BLOCK: usize = 8;
/// Largest half-resolution displacement component searched (doubles at full res).
const COARSE_RANGE: i32 = 12;
/// Largest full-resolution displacement component allowed between `prev` and `next`.
const FINE_RANGE: i32 = 24;
/// Mean luma difference per pixel above which a match is not trusted.
const MAX_MEAN_SAD: u32 = 28;

/// Mean luma difference per pixel above which two pictures are a cut rather
/// than a motion.
///
/// `MAX_MEAN_SAD` is the level at which a single block's match stops being
/// trusted; twice it is the level at which a whole picture has stopped being
/// the same picture, so no in-between between them can be trusted either.
pub const CUT_MEAN_SAD: u32 = 2 * MAX_MEAN_SAD;

/// Reusable working memory so generating a field allocates nothing after warm-up.
///
/// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
#[derive(Default)]
pub struct Scratch {
    prev_luma: Vec<u8>,
    next_luma: Vec<u8>,
    prev_half: Vec<u8>,
    next_half: Vec<u8>,
    coarse_raw: Vec<(i8, i8)>,
    coarse_med: Vec<(i8, i8)>,
    fine_raw: Vec<(i8, i8)>,
    fine_med: Vec<(i8, i8)>,
    zero_sads: Vec<u32>,
}

/// What the match said about a pair of pictures, so the caller can decide
/// whether an in-between between them is worth showing.
///
/// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Match {
    /// Mean luma difference per pixel between the two pictures at zero
    /// motion: small where the motion follows one scene, large across a cut.
    pub mean_zero_sad: u32,
}

/// True if every pair of rows `(2k, 2k + 1)` of `pixels` is identical.
fn rows_doubled(pixels: &[[u8; 3]], width: usize) -> bool {
    pixels
        .chunks_exact(2 * width)
        .all(|pair| pair[..width] == pair[width..])
}

/// Extract luma `(r + 2g + b) / 4` for every `row_step`-th row into `out`.
fn luma_into(pixels: &[[u8; 3]], width: usize, height: usize, row_step: usize, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(width * height);
    let stride = width * row_step;
    for y in 0..height {
        let row = &pixels[y * stride..y * stride + width];
        out.extend(row.iter().map(|p| {
            ((u16::from(p[0]) + (u16::from(p[1]) << 1) + u16::from(p[2]) + 2) >> 2) as u8
        }));
    }
}

/// 2x2 box downsample of a luma plane into `out`.
fn downsample_2x(src: &[u8], width: usize, height: usize, out: &mut Vec<u8>) {
    let hw = width / 2;
    let hh = height / 2;
    out.clear();
    out.reserve(hw * hh);
    for y in 0..hh {
        let r0 = &src[(2 * y) * width..(2 * y) * width + hw * 2];
        let r1 = &src[(2 * y + 1) * width..(2 * y + 1) * width + hw * 2];
        for x in 0..hw {
            let s = u16::from(r0[2 * x])
                + u16::from(r0[2 * x + 1])
                + u16::from(r1[2 * x])
                + u16::from(r1[2 * x + 1])
                + 2;
            out.push((s >> 2) as u8);
        }
    }
}

/// Split full displacement `v` into `(d0, d1)` with `d0 + d1 == v`,
/// `d0 = floor(v / 2)`, `d1 = ceil(v / 2)`.
#[inline]
const fn split_half(v: i32) -> (i32, i32) {
    let d0 = v >> 1;
    (d0, v - d0)
}

/// True if both displaced blocks for full displacement `v = (vx, vy)` lie inside `dims = (width, height)`.
#[inline]
const fn usable_vector(
    pos: (usize, usize),
    size: (usize, usize),
    dims: (usize, usize),
    v: (i32, i32),
    range: i32,
) -> bool {
    let (x, y) = pos;
    let (bw, bh) = size;
    let (width, height) = dims;
    let (vx, vy) = v;
    if vx.abs() > range || vy.abs() > range {
        return false;
    }
    let (dx0, dx1) = split_half(vx);
    let (dy0, dy1) = split_half(vy);
    let px = x as i32 - dx0;
    let nx = x as i32 + dx1;
    let py = y as i32 - dy0;
    let ny = y as i32 + dy1;
    px >= 0
        && nx >= 0
        && py >= 0
        && ny >= 0
        && px + bw as i32 <= width as i32
        && nx + bw as i32 <= width as i32
        && py + bh as i32 <= height as i32
        && ny + bh as i32 <= height as i32
}

/// Mean of two source rows of a luma plane into `out`.
///
/// `synthesize_row` blends the two rows a vertical displacement straddles, so
/// the match cost has to blend the same two or it scores a vector against a
/// picture the synthesiser never shows. Where the displacement is even the
/// two rows are the same one and the mean is that row unchanged.
#[inline]
fn blend_row(src: &[u8], width: usize, y0: usize, y1: usize, x: usize, bw: usize, out: &mut [u8]) {
    let a = &src[y0 * width + x..y0 * width + x + bw];
    let b = &src[y1 * width + x..y1 * width + x + bw];
    for i in 0..bw {
        out[i] = ((u16::from(a[i]) + u16::from(b[i]) + 1) >> 1) as u8;
    }
}

/// Sum of absolute luma differences for a fixed 8x8 block with displacement `(vx, vy)`
/// (`prev` shifted by `-(dx0, dy0)`, `next` shifted by `+(dx1, dy1)`).
#[inline]
fn block_sad_8x8(
    prev: &[u8],
    next: &[u8],
    width: usize,
    x: usize,
    y: usize,
    vx: i32,
    vy: i32,
) -> u32 {
    let (dx0, dx1) = split_half(vx);
    let (dy0, dy1) = split_half(vy);
    let mut sad = 0u32;
    if dy0 == dy1 {
        let mut p_idx = (y as i32 - dy0) as usize * width + (x as i32 - dx0) as usize;
        let mut n_idx = (y as i32 + dy1) as usize * width + (x as i32 + dx1) as usize;
        for _ in 0..8 {
            let pa: &[u8; 8] = prev[p_idx..p_idx + 8].try_into().unwrap();
            let na: &[u8; 8] = next[n_idx..n_idx + 8].try_into().unwrap();
            for i in 0..8 {
                sad += u32::from(pa[i].abs_diff(na[i]));
            }
            p_idx += width;
            n_idx += width;
        }
        return sad;
    }
    // Odd vertical displacement: the two rows synthesis blends, clamped at the
    // top edge exactly as `synthesize_row` clamps them.
    let px = (x as i32 - dx0) as usize;
    let nx = (x as i32 + dx1) as usize;
    let py0 = (y as i32 - dy0).max(0) as usize;
    let py1 = (y as i32 - dy1).max(0) as usize;
    let ny0 = (y as i32 + dy0).max(0) as usize;
    let ny1 = (y as i32 + dy1).max(0) as usize;
    let mut p_row = [0u8; 8];
    let mut n_row = [0u8; 8];
    for k in 0..8 {
        blend_row(prev, width, py0 + k, py1 + k, px, 8, &mut p_row);
        blend_row(next, width, ny0 + k, ny1 + k, nx, 8, &mut n_row);
        for i in 0..8 {
            sad += u32::from(p_row[i].abs_diff(n_row[i]));
        }
    }
    sad
}

/// Sum of absolute luma differences for a general `bw x bh` block.
#[allow(clippy::too_many_arguments)]
fn block_sad(
    prev: &[u8],
    next: &[u8],
    width: usize,
    x: usize,
    y: usize,
    bw: usize,
    bh: usize,
    vx: i32,
    vy: i32,
) -> u32 {
    if bw == 8 && bh == 8 {
        return block_sad_8x8(prev, next, width, x, y, vx, vy);
    }
    let (dx0, dx1) = split_half(vx);
    let (dy0, dy1) = split_half(vy);
    let mut sad = 0u32;
    if dy0 == dy1 {
        let mut p_idx = (y as i32 - dy0) as usize * width + (x as i32 - dx0) as usize;
        let mut n_idx = (y as i32 + dy1) as usize * width + (x as i32 + dx1) as usize;
        for _ in 0..bh {
            let pa = &prev[p_idx..p_idx + bw];
            let na = &next[n_idx..n_idx + bw];
            for (a, b) in pa.iter().zip(na) {
                sad += u32::from(a.abs_diff(*b));
            }
            p_idx += width;
            n_idx += width;
        }
        return sad;
    }
    let px = (x as i32 - dx0) as usize;
    let nx = (x as i32 + dx1) as usize;
    let py0 = (y as i32 - dy0).max(0) as usize;
    let py1 = (y as i32 - dy1).max(0) as usize;
    let ny0 = (y as i32 + dy0).max(0) as usize;
    let ny1 = (y as i32 + dy1).max(0) as usize;
    let mut p_row = [0u8; BLOCK];
    let mut n_row = [0u8; BLOCK];
    for k in 0..bh {
        blend_row(prev, width, py0 + k, py1 + k, px, bw, &mut p_row[..bw]);
        blend_row(next, width, ny0 + k, ny1 + k, nx, bw, &mut n_row[..bw]);
        for i in 0..bw {
            sad += u32::from(p_row[i].abs_diff(n_row[i]));
        }
    }
    sad
}

/// 3x3 component-wise median filter over a `cols x rows` motion vector grid.
fn median_filter(src: &[(i8, i8)], cols: usize, rows: usize, dst: &mut Vec<(i8, i8)>) {
    dst.clear();
    dst.reserve(cols * rows);
    for by in 0..rows {
        let y0 = by.saturating_sub(1);
        let y1 = (by + 1).min(rows - 1);
        for bx in 0..cols {
            let x0 = bx.saturating_sub(1);
            let x1 = (bx + 1).min(cols - 1);
            let mut xs = [0i8; 9];
            let mut ys = [0i8; 9];
            let mut n = 0;
            for ny in y0..=y1 {
                let row = &src[ny * cols..];
                for &v in &row[x0..=x1] {
                    xs[n] = v.0;
                    ys[n] = v.1;
                    n += 1;
                }
            }
            xs[..n].sort_unstable();
            ys[..n].sort_unstable();
            dst.push((xs[n / 2], ys[n / 2]));
        }
    }
}

/// Coarse motion search on the 2x-downsampled luma planes (`hw x hh`).
fn search_coarse(
    prev: &[u8],
    next: &[u8],
    hw: usize,
    hh: usize,
    raw: &mut Vec<(i8, i8)>,
    med: &mut Vec<(i8, i8)>,
) -> (usize, usize) {
    let cols = hw.div_ceil(BLOCK);
    let rows = hh.div_ceil(BLOCK);
    raw.clear();
    raw.resize(cols * rows, (0, 0));
    const DIRS_8: [(i32, i32); 8] = [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ];
    const DIRS_4: [(i32, i32); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
    for by in 0..rows {
        for bx in 0..cols {
            let x = bx * BLOCK;
            let y = by * BLOCK;
            let bw = (hw - x).min(BLOCK);
            let bh = (hh - y).min(BLOCK);
            let cost = |vx: i32, vy: i32| {
                block_sad(prev, next, hw, x, y, bw, bh, vx, vy) + 2 * (vx.abs() + vy.abs()) as u32
            };
            let zero_sad = block_sad(prev, next, hw, x, y, bw, bh, 0, 0);
            let mut best = (0, 0);
            let mut best_cost = zero_sad;
            // Seed from already-decided causal neighbours.
            let near = [
                (bx > 0).then(|| raw[by * cols + bx - 1]),
                (by > 0).then(|| raw[(by - 1) * cols + bx]),
                (by > 0 && bx + 1 < cols).then(|| raw[(by - 1) * cols + bx + 1]),
            ];
            for v in near.into_iter().flatten() {
                let (vx, vy) = (i32::from(v.0), i32::from(v.1));
                if (vx, vy) != (0, 0)
                    && usable_vector((x, y), (bw, bh), (hw, hh), (vx, vy), COARSE_RANGE)
                {
                    let c = cost(vx, vy);
                    if c < best_cost {
                        best_cost = c;
                        best = (vx, vy);
                    }
                }
            }
            // Coarse-to-fine search: step 4 (8-way), step 2 (4-way), step 1 (8-way).
            for (step, dirs) in [(4, &DIRS_8[..]), (2, &DIRS_4[..]), (1, &DIRS_8[..])] {
                let centre = best;
                for &(sx, sy) in dirs {
                    let (vx, vy) = (centre.0 + sx * step, centre.1 + sy * step);
                    if usable_vector((x, y), (bw, bh), (hw, hh), (vx, vy), COARSE_RANGE) {
                        let c = cost(vx, vy);
                        if c < best_cost {
                            best_cost = c;
                            best = (vx, vy);
                        }
                    }
                }
            }
            let area = (bw * bh) as u32;
            let best_sad = best_cost - 2 * (best.0.abs() + best.1.abs()) as u32;
            if best != (0, 0) && (best_sad * 16 > zero_sad * 15 || best_sad > MAX_MEAN_SAD * area) {
                best = (0, 0);
            }
            raw[by * cols + bx] = (best.0 as i8, best.1 as i8);
        }
    }
    median_filter(raw, cols, rows, med);
    (cols, rows)
}

/// Fine motion refinement on the full-resolution luma planes (`width x height`),
/// seeded from the coarse vector field and causal neighbours.
#[allow(clippy::too_many_arguments)]
fn search_fine(
    prev: &[u8],
    next: &[u8],
    width: usize,
    height: usize,
    coarse: &[(i8, i8)],
    ccols: usize,
    crows: usize,
    raw: &mut Vec<(i8, i8)>,
    med: &mut Vec<(i8, i8)>,
    zero_sads: &mut Vec<u32>,
) -> (usize, usize) {
    let cols = width.div_ceil(BLOCK);
    let rows = height.div_ceil(BLOCK);
    raw.clear();
    raw.resize(cols * rows, (0, 0));
    zero_sads.clear();
    zero_sads.resize(cols * rows, 0);
    const DIRS_4: [(i32, i32); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
    const DIRS_8: [(i32, i32); 8] = [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ];
    for by in 0..rows {
        let cy = (by / 2).min(crows.saturating_sub(1));
        for bx in 0..cols {
            let cx = (bx / 2).min(ccols.saturating_sub(1));
            let x = bx * BLOCK;
            let y = by * BLOCK;
            let bw = (width - x).min(BLOCK);
            let bh = (height - y).min(BLOCK);
            let zero_sad = block_sad(prev, next, width, x, y, bw, bh, 0, 0);
            zero_sads[by * cols + bx] = zero_sad;
            // Skip search on virtually static blocks.
            if zero_sad <= (bw * bh) as u32 {
                raw[by * cols + bx] = (0, 0);
                continue;
            }
            let cost = |vx: i32, vy: i32| {
                block_sad(prev, next, width, x, y, bw, bh, vx, vy)
                    + 3 * (vx.abs() + vy.abs()) as u32
            };
            let mut best = (0, 0);
            let mut best_cost = zero_sad;
            // Seed from coarse parent and refined causal neighbours.
            let cvec = coarse.get(cy * ccols + cx).copied().unwrap_or((0, 0));
            let seeds = [
                (i32::from(cvec.0) * 2, i32::from(cvec.1) * 2),
                if bx > 0 {
                    let v = raw[by * cols + bx - 1];
                    (i32::from(v.0), i32::from(v.1))
                } else {
                    (0, 0)
                },
                if by > 0 {
                    let v = raw[(by - 1) * cols + bx];
                    (i32::from(v.0), i32::from(v.1))
                } else {
                    (0, 0)
                },
            ];
            for (idx, &(vx, vy)) in seeds.iter().enumerate() {
                if (vx, vy) == (0, 0) || seeds[..idx].contains(&(vx, vy)) {
                    continue;
                }
                if usable_vector((x, y), (bw, bh), (width, height), (vx, vy), FINE_RANGE) {
                    let c = cost(vx, vy);
                    if c < best_cost {
                        best_cost = c;
                        best = (vx, vy);
                    }
                }
            }
            // Local refinement: step 2 (4-way), then step 1 (8-way).
            for (step, dirs) in [(2, &DIRS_4[..]), (1, &DIRS_8[..])] {
                let centre = best;
                for &(sx, sy) in dirs {
                    let (vx, vy) = (centre.0 + sx * step, centre.1 + sy * step);
                    if usable_vector((x, y), (bw, bh), (width, height), (vx, vy), FINE_RANGE) {
                        let c = cost(vx, vy);
                        if c < best_cost {
                            best_cost = c;
                            best = (vx, vy);
                        }
                    }
                }
            }
            raw[by * cols + bx] = (best.0 as i8, best.1 as i8);
        }
    }
    median_filter(raw, cols, rows, med);
    // Verify each median-filtered vector against the raw vector and zero
    // motion so sharp motion boundaries are not smeared and poor matches
    // fall back cleanly to a 50/50 blend.
    for by in 0..rows {
        for bx in 0..cols {
            let idx = by * cols + bx;
            let zero_sad = zero_sads[idx];
            let x = bx * BLOCK;
            let y = by * BLOCK;
            let bw = (width - x).min(BLOCK);
            let bh = (height - y).min(BLOCK);
            let area = (bw * bh) as u32;
            if zero_sad <= area {
                med[idx] = (0, 0);
                continue;
            }
            let mv = (i32::from(med[idx].0), i32::from(med[idx].1));
            let rv = (i32::from(raw[idx].0), i32::from(raw[idx].1));
            let mut chosen = (0, 0);
            let mut chosen_sad = zero_sad;
            let mut chosen_cost = zero_sad;
            if mv != (0, 0) && usable_vector((x, y), (bw, bh), (width, height), mv, FINE_RANGE) {
                let sad = block_sad(prev, next, width, x, y, bw, bh, mv.0, mv.1);
                let c = sad + 3 * (mv.0.abs() + mv.1.abs()) as u32;
                if c < chosen_cost {
                    chosen_cost = c;
                    chosen_sad = sad;
                    chosen = mv;
                }
            }
            if rv != (0, 0)
                && rv != mv
                && usable_vector((x, y), (bw, bh), (width, height), rv, FINE_RANGE)
            {
                let sad = block_sad(prev, next, width, x, y, bw, bh, rv.0, rv.1);
                let c = sad + 3 * (rv.0.abs() + rv.1.abs()) as u32 + area / 2;
                if c < chosen_cost {
                    chosen_sad = sad;
                    chosen = rv;
                }
            }
            if chosen != (0, 0)
                && (chosen_sad * 8 > zero_sad * 7 || chosen_sad > MAX_MEAN_SAD * area)
            {
                chosen = (0, 0);
            }
            med[idx] = (chosen.0 as i8, chosen.1 as i8);
        }
    }
    (cols, rows)
}

/// Average two RGB pixels with rounding.
#[inline]
const fn avg2(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    [
        ((a[0] as u16 + b[0] as u16 + 1) >> 1) as u8,
        ((a[1] as u16 + b[1] as u16 + 1) >> 1) as u8,
        ((a[2] as u16 + b[2] as u16 + 1) >> 1) as u8,
    ]
}

/// Average four RGB pixels with rounding.
#[inline]
const fn avg4(a: [u8; 3], b: [u8; 3], c: [u8; 3], d: [u8; 3]) -> [u8; 3] {
    [
        ((a[0] as u16 + b[0] as u16 + c[0] as u16 + d[0] as u16 + 2) >> 2) as u8,
        ((a[1] as u16 + b[1] as u16 + c[1] as u16 + d[1] as u16 + 2) >> 2) as u8,
        ((a[2] as u16 + b[2] as u16 + c[2] as u16 + d[2] as u16 + 2) >> 2) as u8,
    ]
}

/// Sample one RGB pixel from `src` at half-pixel coordinates `(x0..x1, y0..y1)`.
/// When `x0 == x1 && y0 == y1` this is a single lookup; otherwise bilinear.
#[inline]
fn sample_half(
    src: &[[u8; 3]],
    stride: usize,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
) -> [u8; 3] {
    if x0 == x1 && y0 == y1 {
        src[y0 * stride + x0]
    } else if y0 == y1 {
        let row = &src[y0 * stride..];
        avg2(row[x0], row[x1])
    } else if x0 == x1 {
        avg2(src[y0 * stride + x0], src[y1 * stride + x0])
    } else {
        let r0 = &src[y0 * stride..];
        let r1 = &src[y1 * stride..];
        avg4(r0[x0], r0[x1], r1[x0], r1[x1])
    }
}

/// Synthesize one logical row of the interpolated picture using `vectors`.
#[allow(clippy::too_many_arguments)]
fn synthesize_row(
    prev: &[[u8; 3]],
    next: &[[u8; 3]],
    width: usize,
    height: usize,
    stride: usize,
    y: usize,
    vectors: &[(i8, i8)],
    cols: usize,
    weight: i32,
    dst: &mut [[u8; 3]],
) {
    let by = y / BLOCK;
    let max_x = width as i32 - 1;
    let max_y = height as i32 - 1;
    for bx in 0..cols {
        let x_start = bx * BLOCK;
        let x_end = (x_start + BLOCK).min(width);
        let (vx, vy) = vectors[by * cols + bx];
        let (vx, vy) = (i32::from(vx), i32::from(vy));
        if vx == 0 && vy == 0 {
            let p_row = &prev[y * stride + x_start..y * stride + x_end];
            let n_row = &next[y * stride + x_start..y * stride + x_end];
            let d_row = &mut dst[x_start..x_end];
            for i in 0..d_row.len() {
                d_row[i] = mix_rgb(p_row[i], n_row[i], weight);
            }
            continue;
        }
        let dx = (2 * vx * weight + 128).div_euclid(256);
        let dy = (2 * vy * weight + 128).div_euclid(256);
        let (px0, px1) = split_half(dx);
        let (py0, py1) = split_half(dy);
        let (nx0, nx1) = split_half(2 * vx - dx);
        let (ny0, ny1) = split_half(2 * vy - dy);
        let exact_y = py0 == py1 && ny0 == ny1;
        let py0 = (y as i32 - py0).clamp(0, max_y) as usize;
        let py1 = (y as i32 - py1).clamp(0, max_y) as usize;
        let ny0 = (y as i32 + ny0).clamp(0, max_y) as usize;
        let ny1 = (y as i32 + ny1).clamp(0, max_y) as usize;
        // Fast path: integer displacements inside bounds.
        if px0 == px1
            && nx0 == nx1
            && exact_y
            && x_start as i32 - px0 >= 0
            && (x_end as i32 - 1) - px0 <= max_x
            && x_start as i32 + nx0 >= 0
            && (x_end as i32 - 1) + nx0 <= max_x
        {
            let p_x = (x_start as i32 - px0) as usize;
            let n_x = (x_start as i32 + nx0) as usize;
            let len = x_end - x_start;
            let p_row = &prev[py0 * stride + p_x..py0 * stride + p_x + len];
            let n_row = &next[ny0 * stride + n_x..ny0 * stride + n_x + len];
            let d_row = &mut dst[x_start..x_end];
            for i in 0..len {
                d_row[i] = mix_rgb(p_row[i], n_row[i], weight);
            }
            continue;
        }
        // General half-pixel bilateral sampling (handles odd displacements and edges).
        for (i, out_px) in dst[x_start..x_end].iter_mut().enumerate() {
            let x = (x_start + i) as i32;
            let px0 = (x - px0).clamp(0, max_x) as usize;
            let px1 = (x - px1).clamp(0, max_x) as usize;
            let nx0 = (x + nx0).clamp(0, max_x) as usize;
            let nx1 = (x + nx1).clamp(0, max_x) as usize;
            let a = sample_half(prev, stride, px0, px1, py0, py1);
            let b = sample_half(next, stride, nx0, nx1, ny0, ny1);
            *out_px = mix_rgb(a, b, weight);
        }
    }
}

#[inline]
fn mix_rgb(a: [u8; 3], b: [u8; 3], weight: i32) -> [u8; 3] {
    if weight == 128 {
        return avg2(a, b);
    }
    std::array::from_fn(|channel| {
        ((i32::from(a[channel]) * (256 - weight) + i32::from(b[channel]) * weight + 128) >> 8) as u8
    })
}

/// Plain 50/50 blend of two pictures of equal size into `out`.
///
/// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
pub fn blend(prev: &[[u8; 3]], next: &[[u8; 3]], out: &mut Vec<[u8; 3]>) {
    out.clear();
    out.extend(prev.iter().zip(next).map(|(&a, &b)| avg2(a, b)));
}

/// Motion-compensated in-between picture of `prev` and `next` (both
/// `width` x `height`, equal length) written into `out`. Returns `None`, and
/// leaves `out` untouched, if the pictures do not fit the size; otherwise the
/// `Match` describing how well the two pictures went together, which is what
/// lets the caller tell a cut from a motion.
///
/// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
pub fn interpolate(
    prev: &[[u8; 3]],
    next: &[[u8; 3]],
    width: usize,
    height: usize,
    scratch: &mut Scratch,
    out: &mut Vec<[u8; 3]>,
) -> Option<Match> {
    let motion = prepare_motion(prev, next, width, height, scratch)?;
    motion.render(prev, next, 128, scratch, out);
    Some(motion.quality)
}

pub(crate) struct PreparedMotion {
    width: usize,
    height: usize,
    row_step: usize,
    cols: usize,
    pub(crate) quality: Match,
}

pub(crate) fn prepare_motion(
    prev: &[[u8; 3]],
    next: &[[u8; 3]],
    width: usize,
    height: usize,
    scratch: &mut Scratch,
) -> Option<PreparedMotion> {
    if width == 0 || height == 0 || prev.len() != width * height || next.len() != prev.len() {
        return None;
    }
    let doubled = height.is_multiple_of(2)
        && height >= 2 * BLOCK
        && rows_doubled(prev, width)
        && rows_doubled(next, width);
    let row_step = if doubled { 2 } else { 1 };
    let logical_h = height / row_step;

    luma_into(prev, width, logical_h, row_step, &mut scratch.prev_luma);
    luma_into(next, width, logical_h, row_step, &mut scratch.next_luma);

    let (ccols, crows) = if width >= 2 * BLOCK && logical_h >= 2 * BLOCK {
        downsample_2x(&scratch.prev_luma, width, logical_h, &mut scratch.prev_half);
        downsample_2x(&scratch.next_luma, width, logical_h, &mut scratch.next_half);
        search_coarse(
            &scratch.prev_half,
            &scratch.next_half,
            width / 2,
            logical_h / 2,
            &mut scratch.coarse_raw,
            &mut scratch.coarse_med,
        )
    } else {
        scratch.coarse_med.clear();
        (0, 0)
    };

    let (cols, _rows) = search_fine(
        &scratch.prev_luma,
        &scratch.next_luma,
        width,
        logical_h,
        &scratch.coarse_med,
        ccols,
        crows,
        &mut scratch.fine_raw,
        &mut scratch.fine_med,
        &mut scratch.zero_sads,
    );

    // `search_fine` tiles the logical picture with blocks, so their zero-motion
    // sums are the whole picture's: the mean per-pixel luma difference between
    // the two pictures, which is large across a cut and small across a motion.
    let total: u64 = scratch.zero_sads.iter().map(|&s| s as u64).sum();
    let mean_zero_sad = (total / (width * logical_h) as u64) as u32;

    Some(PreparedMotion {
        width,
        height,
        row_step,
        cols,
        quality: Match { mean_zero_sad },
    })
}

impl PreparedMotion {
    /// `weight` is the position between the two source pictures on a 0–256 scale.
    pub(crate) fn render(
        &self,
        prev: &[[u8; 3]],
        next: &[[u8; 3]],
        weight: i32,
        scratch: &Scratch,
        out: &mut Vec<[u8; 3]>,
    ) {
        let width = self.width;
        let logical_h = self.height / self.row_step;
        out.clear();
        out.resize(width * self.height, [0; 3]);
        for (y, rows) in out.chunks_exact_mut(width * self.row_step).enumerate() {
            let (first, second) = rows.split_at_mut(width);
            synthesize_row(
                prev,
                next,
                width,
                logical_h,
                width * self.row_step,
                y,
                &scratch.fine_med,
                self.cols,
                weight,
                first,
            );
            if self.row_step == 2 {
                second.copy_from_slice(first);
            }
        }
    }
}

/// Peak signal-to-noise ratio in dB of `a` against `b` over all channels;
/// `f64::INFINITY` for identical pictures.
///
/// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
pub fn psnr(a: &[[u8; 3]], b: &[[u8; 3]]) -> f64 {
    let mut sum = 0u64;
    for (p, q) in a.iter().zip(b) {
        for c in 0..3 {
            let d = i64::from(p[c]) - i64::from(q[c]);
            sum += (d * d) as u64;
        }
    }
    if sum == 0 {
        return f64::INFINITY;
    }
    let mse = sum as f64 / (a.len() * 3) as f64;
    10.0 * (255.0 * 255.0 / mse).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A textured picture with a bright square at column `at`.
    fn scene(at: usize) -> Vec<[u8; 3]> {
        let (w, h) = (64, 32);
        let mut p = vec![[0u8; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 7 + y * 13) % 40) as u8;
                p[y * w + x] = [v, v, v];
            }
        }
        for y in 8..24 {
            for x in at..at + 12 {
                p[y * w + x] = [250, 120, 30];
            }
        }
        p
    }

    /// A picture unrelated to `scene`: a different tone and a different square.
    fn other_scene() -> Vec<[u8; 3]> {
        let (w, h) = (64, 32);
        let mut p = vec![[0u8; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let v = (200 + (x * 5 + y * 3) % 40) as u8;
                p[y * w + x] = [v, v, v];
            }
        }
        for y in 4..28 {
            for x in 2..20 {
                p[y * w + x] = [10, 200, 90];
            }
        }
        p
    }

    /// A gradient picture shifted `shift` columns, with rows that differ from
    /// their neighbours so the pictures are not row-doubled.
    fn ramp(shift: usize) -> Vec<[u8; 3]> {
        let (w, h) = (64, 32);
        let mut p = vec![[0u8; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let v = ((x + shift) * 7 + y * 13) % 200;
                p[y * w + x] = [v as u8, v as u8, v as u8];
            }
        }
        p
    }

    /// A square moving 8 pixels is found half way, better than a blend.
    #[test]
    fn moving_square_lands_half_way() {
        let (a, b, mid) = (scene(10), scene(18), scene(14));
        let mut out = Vec::new();
        assert!(interpolate(&a, &b, 64, 32, &mut Scratch::default(), &mut out).is_some());
        let mut blended = Vec::new();
        blend(&a, &b, &mut blended);
        assert!(psnr(&out, &mid) > psnr(&blended, &mid) + 3.0);
    }

    /// Identical pictures come back unchanged; wrong sizes are refused.
    #[test]
    fn static_picture_is_unchanged_and_bad_size_refused() {
        let a = scene(10);
        let mut out = Vec::new();
        let mut s = Scratch::default();
        assert!(interpolate(&a, &a, 64, 32, &mut s, &mut out).is_some());
        assert_eq!(out, a);
        assert!(interpolate(&a, &a, 65, 32, &mut s, &mut out).is_none());
    }

    /// Row-doubled 480-line pictures give the same result as their 240-line content.
    #[test]
    fn row_doubled_matches_progressive() {
        let double = |img: &[[u8; 3]], w: usize| -> Vec<[u8; 3]> {
            let mut out = Vec::with_capacity(img.len() * 2);
            for row in img.chunks_exact(w) {
                out.extend_from_slice(row);
                out.extend_from_slice(row);
            }
            out
        };
        let (a, b) = (scene(10), scene(18));
        let (da, db) = (double(&a, 64), double(&b, 64));
        let mut out_p = Vec::new();
        let mut out_d = Vec::new();
        let mut s = Scratch::default();
        assert!(interpolate(&a, &b, 64, 32, &mut s, &mut out_p).is_some());
        assert!(interpolate(&da, &db, 64, 64, &mut s, &mut out_d).is_some());
        assert_eq!(out_d, double(&out_p, 64));
    }

    /// Rows that differ from their neighbours are not a doubled pair: every
    /// row of the picture is synthesised once, and the result still beats a
    /// plain blend.
    #[test]
    fn progressive_rows_take_the_single_row_path() {
        let (a, b, mid) = (ramp(0), ramp(8), ramp(4));
        let mut out = Vec::new();
        let mut blended = Vec::new();
        assert!(
            interpolate(&a, &b, 64, 32, &mut Scratch::default(), &mut out).is_some(),
            "progressive pictures interpolate"
        );
        assert_eq!(out.len(), 64 * 32);
        blend(&a, &b, &mut blended);
        assert!(psnr(&out, &mid) > psnr(&blended, &mid));
    }

    /// Two unrelated pictures are a cut rather than a motion, and the match
    /// says so; the same scene moved a little does not read as a cut.
    #[test]
    fn unrelated_pictures_are_reported_as_a_cut() {
        let mut out = Vec::new();
        let mut s = Scratch::default();
        let cut = interpolate(&scene(10), &other_scene(), 64, 32, &mut s, &mut out)
            .expect("a cut still produces a picture; the caller decides");
        assert!(
            cut.mean_zero_sad > CUT_MEAN_SAD,
            "a cut reads as far apart as {} (limit {CUT_MEAN_SAD})",
            cut.mean_zero_sad
        );
        let moved = interpolate(&scene(10), &scene(18), 64, 32, &mut s, &mut out)
            .expect("motion produces a picture");
        assert!(
            moved.mean_zero_sad <= CUT_MEAN_SAD,
            "motion reads as near together, not {} ",
            moved.mean_zero_sad
        );
    }
}
