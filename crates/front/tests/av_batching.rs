// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

use std::hash::{DefaultHasher, Hash, Hasher};
use std::num::NonZeroU64;

use retro3do_core::audio::mix::Stereo;
use retro3do_core::clio::offsets::{AUDOUT, DSPP_GW};
use retro3do_core::machine::Device as _;
use retro3do_core::memory::{CLIO_ADDR, MADAM_ADDR};
use retro3do_core::profile::Profile;
use retro3do_front::shell::{Machine, Runner};

const VDL: u32 = 0x0020_0100;
const ACTIVE: u32 = 0x0020_0200;
const FRAMEBUFFER: u32 = 0x0021_0000;
const DSP_INPUT: u32 = CLIO_ADDR + 0x342c;
const FIELD_COUNT: usize = 5;

#[derive(Debug, PartialEq, Eq)]
struct Field {
    cycles: u64,
    publications: u64,
    frames: u64,
    native_hash: u64,
    presented_hash: u64,
    colours: [[u8; 3]; 2],
    samples: usize,
}

fn replay(quanta: &[u64], drain_between_fields: bool) -> (Vec<Field>, Vec<Stereo>) {
    fn put(runner: &mut Runner, address: u32, word: u32) {
        runner.machine.write(address, &word.to_be_bytes());
    }

    fn picture_hash(pixels: &[[u8; 3]]) -> u64 {
        let mut hash = DefaultHasher::new();
        pixels.hash(&mut hash);
        hash.finish()
    }

    let mut runner = Runner::new(Profile::Original);
    runner.machine.boot(&0xeaff_fffe_u32.to_be_bytes()).unwrap(); // ARM branch to self.

    // One repeated VDL and a two-colour framebuffer in LR form. Both source
    // rows in each word carry the same pen. Opera Specification §§3.5, 3.15.5.
    let row_pair: Vec<_> = (0..320)
        .flat_map(|x| {
            if x < 160 {
                [0; 4]
            } else {
                [0x42, 0x10, 0x42, 0x10]
            }
        })
        .collect();
    runner.machine.write(FRAMEBUFFER, &row_pair.repeat(120));
    for (address, word) in [
        (VDL, 16),
        (VDL + 12, ACTIVE),
        (ACTIVE, (1 << 21) | (3 << 15) | (3 << 9)),
        (ACTIVE + 4, FRAMEBUFFER),
        (ACTIVE + 8, FRAMEBUFFER),
        (ACTIVE + 12, VDL),
        (ACTIVE + 16, 0xe00c_2238), // Background RGB(12, 34, 56).
        (ACTIVE + 20, 0x1040_80c0), // Pen 16 RGB(64, 128, 192).
        (ACTIVE + 24, 0xc000_0028), // Normal vertical interpolation.
        (MADAM_ADDR + 0x584, VDL),
        (MADAM_ADDR + 8, 1 << 13),
    ] {
        put(&mut runner, address, word);
    }

    // Upload through CLIO. DSPP moves EI08D to AUDLOCK, EI08B/08C to the
    // stereo latches, then sleeps until the next audio word boundary.
    // WO 94/16383 pp.16–20 and 51–54. Opera Hardware Addresses pp.22, 33–34.
    for (offset, word) in [
        (0x1800, 0x9beb_808d),
        (0x1804, 0x9bfe_808b),
        (0x1808, 0x9bff_808c),
        (0x180c, 0x8380_0000),
        (0x3434, 0x8000),
        (DSPP_GW, 1),
        (AUDOUT, 0xc005_0f0f),
    ] {
        put(&mut runner, CLIO_ADDR + offset, word);
    }
    put(&mut runner, DSP_INPUT, 0x4000);
    put(&mut runner, DSP_INPUT + 4, 0xe000);

    let mut fields = Vec::new();
    let mut pcm = Vec::new();
    let start = runner.machine.cycles();
    for &quantum in quanta.iter().cycle() {
        runner.cycles_per_advance = NonZeroU64::new(quantum).unwrap();
        let before = runner.machine.cycles();
        let advance = runner.advance().expect("advance synthetic replay");
        let cycles = runner.machine.cycles() - start;
        assert!(advance.cycles > 0, "each advance must make guest progress");
        assert_eq!(runner.machine.cycles() - before, advance.cycles);
        assert!(
            cycles < 2_000_000,
            "five fields must complete within the replay"
        );
        if drain_between_fields || advance.frame_complete {
            runner.drain_audio(&mut pcm);
        }
        if !advance.frame_complete {
            continue;
        }

        let native = runner
            .machine
            .picture()
            .expect("native picture after a field");
        let presented = runner.frame().expect("host picture after a field");
        assert_eq!((presented.mode.width, presented.height), (320, 480));
        fields.push(Field {
            cycles,
            publications: runner.machine.presentation_frames(),
            frames: runner.frames,
            native_hash: picture_hash(native.pixels),
            presented_hash: picture_hash(presented.pixels),
            colours: [presented.pixels[200 * 320], presented.pixels[201 * 320 - 1]],
            samples: pcm.len(),
        });
        if fields.len() == FIELD_COUNT {
            break;
        }
        if fields.len() == 2 {
            // Identical guest checkpoint in each replay. Subsequent scanout
            // samples the new palette while DSPP emits a different stereo pair.
            put(&mut runner, ACTIVE + 16, 0xe0a0_3060);
            put(&mut runner, ACTIVE + 20, 0x1008_a060);
            put(&mut runner, DSP_INPUT, 0xc000);
            put(&mut runner, DSP_INPUT + 4, 0x2000);
        }
    }
    (fields, pcm)
}

#[test]
fn short_and_catch_up_batches_publish_the_same_fields_and_pcm() {
    let (short, short_pcm) = replay(&[12_500], true);
    let (catch_up, catch_up_pcm) = replay(&[2_003, 420_001, 31_007], false);

    assert_eq!(short, catch_up);
    assert_eq!(short_pcm.len(), catch_up_pcm.len());
    for (index, (short_sample, catch_up_sample)) in short_pcm.iter().zip(&catch_up_pcm).enumerate()
    {
        assert_eq!(short_sample, catch_up_sample, "stereo sample {index}");
    }

    assert_eq!(short[1].colours, [[12, 34, 56], [64, 128, 192]]);
    assert_eq!(short[3].colours, [[160, 48, 96], [8, 160, 96]]);
    assert_ne!(short[1].native_hash, short[3].native_hash);
    for (index, field) in short.iter().enumerate() {
        assert_eq!(field.publications, index as u64 + 1);
    }
    for pair in short.windows(2) {
        let field_cycles = pair[1].cycles - pair[0].cycles;
        let samples = pair[1].samples - pair[0].samples;
        let expected_samples = field_cycles * 44_100 / 12_500_000;
        assert!(
            samples > 700 && (samples as u64).abs_diff(expected_samples) <= 1,
            "{samples} stereo samples in {field_cycles} guest cycles"
        );
    }
    assert!(short_pcm[short[0].samples..short[1].samples]
        .iter()
        .all(|&sample| sample == [0.5, -0.25]));
    assert!(short_pcm[short[2].samples..short[4].samples]
        .iter()
        .all(|&sample| sample == [-0.5, 0.25]));
}
