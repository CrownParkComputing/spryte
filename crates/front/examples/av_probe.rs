// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//! Bounded AV capture: frame hashes, sparse PPMs and stereo WAV, without changing guest timing.
//! Usage: av_probe <rom> <disc> <advances> <out> [original|optimised] [cel-scale]
//! Optional RETRO3DO_NVRAM_SEED_FILE supplies a copy of the battery image.
//! RETRO3DO_AV_FIELDS=first:last saves native and presented PPMs for those field deliveries.
//! RETRO3DO_AV_DETAIL=1 prints how many presentations used the host surface.
//! RETRO3DO_AV_BENCH=1 omits capture work when measuring emulation throughput.

use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use retro3do_core::clio::Revision;
use retro3do_core::machine::Machine as CoreMachine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::pbus::Pad;
use retro3do_core::profile::Profile;
use retro3do_core::xbus::Device;
use retro3do_front::shell::{Disc, Machine, Runner};

fn write_ppm(
    path: PathBuf,
    frame: retro3do_core::enhance::present::Frame<'_>,
) -> Result<(), String> {
    use std::io::Write;
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    write!(file, "P6\n{} {}\n255\n", frame.mode.width, frame.height)
        .and_then(|()| file.write_all(frame.pixels.as_flattened()))
        .and_then(|()| file.flush())
        .map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let rom =
        PathBuf::from(args.next().ok_or(
            "usage: av_probe <rom> <disc> <advances> <out> [original|optimised] [cel-scale]",
        )?);
    let disc =
        PathBuf::from(args.next().ok_or(
            "usage: av_probe <rom> <disc> <advances> <out> [original|optimised] [cel-scale]",
        )?);
    let limit: u64 = args
        .next()
        .ok_or("missing advances")?
        .parse()
        .map_err(|_| "advances must be a positive integer")?;
    if limit == 0 {
        return Err("advances must be positive".into());
    }
    let out = args
        .next()
        .map(PathBuf::from)
        .ok_or("av_probe <rom> <disc> <advances> <out> [original|optimised] [cel-scale]")?;
    let profile = match args.next().as_deref() {
        None | Some("original") => Profile::Original,
        Some("optimised") => Profile::Optimised,
        Some(value) => return Err(format!("unknown profile: {value}")),
    };
    let scale = args
        .next()
        .map(|word| word.parse::<usize>())
        .transpose()
        .map_err(|_| "invalid cel scale")?;
    if args.next().is_some() {
        return Err("too many arguments".into());
    }
    let benchmark = std::env::var_os("RETRO3DO_AV_BENCH").is_some();
    // RETRO3DO_AV_DETAIL=1 counts presentations by host surface or native fallback.
    let detail = std::env::var_os("RETRO3DO_AV_DETAIL").is_some();
    // RETRO3DO_AV_SERIES=1 also prints each presentation's coverage.
    let series = std::env::var_os("RETRO3DO_AV_SERIES").is_some();
    let mut detail_host = 0u32;
    let (mut detail_covered, mut detail_detailed, mut detail_half) = (0f64, 0f64, 0u32);
    let mut detail_reasons = std::collections::BTreeMap::<String, u32>::new();
    let mut detail_fallbacks = Vec::<u64>::new();
    let fields = match std::env::var("RETRO3DO_AV_FIELDS") {
        Ok(range) => {
            let error = "RETRO3DO_AV_FIELDS expects first:last with 1 <= first <= last";
            let (first, last) = range.split_once(':').ok_or(error)?;
            let first = first.parse::<u64>().map_err(|_| error)?;
            let last = last.parse::<u64>().map_err(|_| error)?;
            if first == 0 || first > last || benchmark {
                return Err(format!(
                    "{error}; field capture requires benchmark mode to be off"
                ));
            }
            Some(first..=last)
        }
        Err(std::env::VarError::NotPresent) => None,
        Err(e) => return Err(e.to_string()),
    };

    let image = std::fs::read(&rom).map_err(|e| e.to_string())?;
    let disc = Disc::open(&disc).map_err(|e| e.to_string())?;
    let mut runner = Runner {
        machine: CoreMachine::new(profile, Revision::Red, 0x0102_0000, MemoryMap::default()),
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
    // RETRO3DO_AV_CELS=1 classifies the cels drawn in the RETRO3DO_AV_FIELDS range.
    let cel_stats = std::env::var_os("RETRO3DO_AV_CELS").is_some();
    // cels, one-row, narrow strips, rectangles, slanted; then the pixels in each.
    let mut shape = [0u64; 9];
    runner.boot(&image, disc, profile)?;
    if let Some(scale) = scale {
        runner.machine.set_internal_scale(scale)?;
    }

    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    if let Some(path) = std::env::var_os("RETRO3DO_NVRAM_SEED_FILE") {
        runner
            .machine
            .restore_nvram(&std::fs::read(path).map_err(|e| e.to_string())?);
    }
    // RETRO3DO_AV_OVERCLOCK=n runs the machine overclocked (0 is off).
    if let Some(factor) = std::env::var("RETRO3DO_AV_OVERCLOCK")
        .ok()
        .and_then(|text| text.parse().ok())
    {
        runner.machine.set_overclock(factor);
    }
    let mut hashes = std::collections::BTreeSet::new();
    let mut audio = Vec::new();
    let mut samples = Vec::new();
    let mut last_hash = None;
    let mut last_change = 0;
    let start = std::time::Instant::now();
    let mut csv = String::from("advance,cycles,frames,hash,nonzero_samples,scanout\n");
    let mut nonzero = 0u64;
    let mut cycles = 0u64;
    let mut advance = 0u64;
    let mut presentations = 0u64;
    let trace_mmio = std::env::var_os("RETRO3DO_AV_MMIO").is_some();
    runner.machine.set_access_trace(trace_mmio);
    let mut mmio = String::from("cycle,address,write,value\n");
    // RETRO3DO_AV_PAD=start:end:button,... holds control-pad buttons over
    // spans of guest seconds (a b c play stop l r up down left right), so a
    // headless run can leave the attract loop and start a game.
    let presses: Vec<(f64, f64, String)> = std::env::var("RETRO3DO_AV_PAD")
        .map(|spec| {
            spec.split(',')
                .filter_map(|press| {
                    let mut parts = press.split(':');
                    Some((
                        parts.next()?.parse().ok()?,
                        parts.next()?.parse().ok()?,
                        parts.next()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    while cycles < limit.saturating_mul(125_000) {
        advance += 1;
        if !presses.is_empty() {
            use retro3do_core::pbus::{ControlPad, Report, Stick};
            let now = cycles as f64 / 12_500_000.0;
            let down = |name: &str| {
                presses
                    .iter()
                    .any(|(start, end, button)| button == name && (*start..*end).contains(&now))
            };
            let stick = if down("up") {
                Stick::Up
            } else if down("down") {
                Stick::Down
            } else if down("left") {
                Stick::Left
            } else if down("right") {
                Stick::Right
            } else {
                Stick::default()
            };
            let pad = ControlPad {
                stick,
                a: down("a"),
                b: down("b"),
                c: down("c"),
                play: down("play"),
                stop: down("stop"),
                right_shift: down("r"),
                left_shift: down("l"),
            };
            runner
                .machine
                .load_pad_reports(&[pad.report(), Report::no_device()])?;
        }
        if cel_stats {
            runner.machine.set_cel_trace(true);
        }
        let report = runner.advance()?;
        if trace_mmio {
            for access in runner.machine.drain_access_trace() {
                if matches!(access.address, 0x0340_17e0..=0x0340_17fc | 0x0340_0300..=0x0340_03cc | 0x0330_0400..=0x0330_053c)
                {
                    mmio.push_str(&format!(
                        "{},{:08x},{},{:08x}\n",
                        access.cycle,
                        access.address,
                        u8::from(access.write),
                        access.value
                    ));
                }
            }
        }
        cycles += report.cycles;
        samples.clear();
        runner.drain_audio(&mut samples);
        if !benchmark {
            for sample in &samples {
                if *sample != [0.0; 2] {
                    nonzero += 1;
                }
                for value in sample {
                    audio.extend_from_slice(
                        &((value.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes(),
                    );
                }
            }
        }
        if report.frame_complete {
            use std::hash::{Hash, Hasher};
            let cel_trace = if cel_stats {
                runner.machine.take_cel_trace()
            } else {
                None
            };
            let Some(frame) = runner.machine.picture() else {
                continue;
            };
            presentations += 1;
            if benchmark {
                continue;
            }
            if cel_stats {
                if let (Some(trace), true) = (
                    cel_trace,
                    fields
                        .as_ref()
                        .is_some_and(|range| range.contains(&presentations)),
                ) {
                    let mut rows: std::collections::BTreeMap<u32, Vec<(i32, i32, i32)>> =
                        Default::default();
                    for span in &trace.spans {
                        rows.entry(span.cel)
                            .or_default()
                            .push((span.y, span.x0, span.x1));
                    }
                    for spans in rows.values() {
                        let area: u64 = spans.iter().map(|&(_, a, b)| (b - a).max(0) as u64).sum();
                        let first = spans[0];
                        let slanted = spans.iter().any(|&(_, a, b)| (a, b) != (first.1, first.2));
                        shape[0] += 1;
                        let kind = if spans.len() == 1 {
                            1
                        } else if first.2 - first.1 <= 2 {
                            2
                        } else if !slanted {
                            3
                        } else {
                            4
                        };
                        shape[kind] += 1;
                        shape[4 + kind] += area;
                    }
                }
            }
            if detail {
                // Host surface or native fallback, and the refusal on record.
                let used = runner
                    .machine
                    .presentation_picture()
                    .is_some_and(|host| host.height > frame.height);
                let reason = match runner.machine.internal_cel_frame() {
                    Err(error) => format!("{error:?}"),
                    Ok(None) => "no host surface".to_string(),
                    Ok(Some(_)) => "surface kept, none published".to_string(),
                };
                if used {
                    detail_host += 1;
                    if let Some(c) = runner.machine.internal_coverage() {
                        if series {
                            println!(
                                "PRES {presentations} {:.3} {:.4}",
                                c.covered as f64 / c.total as f64,
                                c.detailed as f64 / c.samples as f64
                            );
                        }
                        detail_covered += c.covered as f64 / c.total as f64;
                        detail_detailed += c.detailed as f64 / c.samples as f64;
                        detail_half += u32::from(c.covered * 2 >= c.total);
                    }
                } else {
                    *detail_reasons.entry(reason).or_insert(0u32) += 1;
                    detail_fallbacks.push(presentations);
                }
            }
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            frame.pixels.as_flattened().hash(&mut hash);
            let hash = hash.finish();
            hashes.insert(hash);
            if last_hash != Some(hash) {
                last_change = runner.frames;
            }
            last_hash = Some(hash);
            csv.push_str(&format!(
                "{advance},{},{},{hash:016x},{nonzero},{:x}\n",
                runner.machine.statistics().cycles,
                runner.frames,
                runner.machine.scanout_pointers().map_or(0, |p| p[0])
            ));
            if runner.frames.is_multiple_of(100) {
                write_ppm(out.join(format!("frame-{:06}.ppm", runner.frames)), frame)?;
            }
            if fields
                .as_ref()
                .is_some_and(|range| range.contains(&presentations))
            {
                write_ppm(out.join(format!("native-{presentations:05}.ppm")), frame)?;
                let host = runner
                    .machine
                    .presentation_picture()
                    .ok_or("missing presentation")?;
                write_ppm(out.join(format!("host-{presentations:05}.ppm")), host)?;
            }
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    std::fs::write(out.join("frames.csv"), csv).map_err(|e| e.to_string())?;
    if trace_mmio {
        std::fs::write(out.join("dsp-mmio.csv"), mmio).map_err(|e| e.to_string())?;
    }
    let data_len = u32::try_from(audio.len()).map_err(|_| "WAV exceeds RIFF size")?;
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    let rate = retro3do_core::audio::clock::FZ1_PCM_HZ;
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&audio);
    std::fs::write(out.join("audio.wav"), wav).map_err(|e| e.to_string())?;
    println!("elapsed={elapsed:.3}s cycles={cycles} frames={} presentations={presentations} full_fps={:.2} presentation_fps={:.2} realtime={:.2} unique={} last_change={last_change} nonzero_audio={nonzero} samples={} report={:?}", runner.frames, runner.frames as f64 / elapsed, presentations as f64 / elapsed, cycles as f64 / 12_500_000.0 / elapsed, hashes.len(), data_len / 4, runner.title_boot_report());
    if cel_stats {
        println!(
            "CELS total={} one_row={} narrow_strip={} rect={} slanted={} | pixels one_row={} narrow_strip={} rect={} slanted={}",
            shape[0], shape[1], shape[2], shape[3], shape[4], shape[5], shape[6], shape[7], shape[8]
        );
    }
    if detail {
        let stats = runner.machine.statistics();
        println!("MADAM {:?} SPORT {:?}", stats.madam, stats.sport);
    }
    if detail {
        println!(
            "DETAIL presentations={presentations} host={detail_host} fallback={} mean_covered={:.4} mean_detailed={:.4} half_covered={detail_half} reasons={detail_reasons:?} fallback_fields={:?}",
            detail_fallbacks.len(),
            detail_covered / f64::from(detail_host.max(1)),
            detail_detailed / f64::from(detail_host.max(1)),
            detail_fallbacks
        );
    }
    let mut snapshot = Vec::new();
    for index in 0..512 {
        snapshot.extend_from_slice(
            &runner
                .machine
                .board
                .chips
                .dsp
                .program_word(index)
                .unwrap()
                .to_be_bytes(),
        );
    }
    std::fs::write(out.join("dspp-program.bin"), snapshot).map_err(|e| e.to_string())?;
    {
        // What the board cycles were spent on, for host-cost estimates.
        let stats = runner.machine.statistics();
        println!(
            "per board cycle: cpu_instructions={:.3} dsp_instructions={:.3}",
            stats.cpu.instructions as f64 / stats.cycles as f64,
            stats.dsp.instructions as f64 / stats.cycles as f64
        );
    }
    if std::env::var_os("RETRO3DO_AV_STATE").is_some() {
        let chips = &runner.machine.board.chips;
        println!(
            "scanout pointers: {:08x?}",
            runner.machine.scanout_pointers()
        );
        let video: [u32; 8] =
            std::array::from_fn(|i| chips.madam.read_register(0x580 + i as u32 * 4).unwrap());
        println!("video registers: {video:08x?}");
        std::fs::write(out.join("dram.bin"), &chips.dram).map_err(|e| e.to_string())?;
        std::fs::write(out.join("vram.bin"), chips.vram()).map_err(|e| e.to_string())?;
        for channel in (0..13).chain(16..20) {
            let base = 0x400 + channel * 16;
            let status_address = if channel < 13 {
                0xd0 + channel
            } else {
                0xe0 + channel - 16
            };
            let oma: Vec<_> = (0..4)
                .map(|i| chips.madam.read_register((base + i * 4) as u32).unwrap())
                .collect();
            println!(
                "channel {channel}: OMA={oma:08x?} status={:04x}",
                chips.dsp.clone().read(status_address as u16)
            );
        }
        for base in (0..0x100).step_by(8) {
            let words: Vec<_> = (base..base + 8).map(|i| chips.dsp.iram_word(i)).collect();
            println!("IRAM {:03x}: {words:04x?}", base + 0x100);
        }
        for base in (0..0x80).step_by(8) {
            let words: Vec<_> = (base..base + 8).map(|i| chips.dsp.eti_word(i)).collect();
            println!("ETI {base:03x}: {words:04x?}");
        }
    }
    println!("AUDLOCK={}", runner.machine.board.chips.dsp.audlock());
    println!(
        "DMAREQEN={:#x} DSPPDMA={:#x}",
        runner.machine.board.chips.clio.read(0x03400304),
        runner.machine.board.chips.clio.read(0x034017e0)
    );
    let stats = runner.machine.statistics();
    // Documented hardware the core answered with nothing: anything but
    // zeros here is a gap the title actually reached.
    println!(
        "gaps: cel_refusals={} maths_unimplemented={}",
        stats.madam.refusals.total(),
        stats.madam.maths_unimplemented
    );
    println!(
        "dsp: instructions={} dma_in={} ch_reads={} (non-zero {}) audio_writes={} (non-zero {})",
        stats.dsp.instructions,
        stats.dsp.dma_words_in,
        stats.dsp.channel_reads,
        stats.dsp.channel_reads_nonzero,
        stats.dsp.audio_writes,
        stats.dsp.audio_writes_nonzero
    );
    Ok(())
}
