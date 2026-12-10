//! The one WAV writer and reader vulpine-gpui-music and vulpine-gpui-cues share: the header round-trips at 16 and 24
//! bits, mono and stereo, and the writer is byte for byte the two writers it replaced (their bodies are pinned below as
//! they stood, before the change deleted them).

use vulpine_gpui_audio_io::wav::{decode, encode, BitDepth, Format, WavError};

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// vulpine-gpui-cues' `wav::pcm16` as it stood before the crates shared a writer.
fn old_cues_pcm16(channels: &[&[f32]], sample_rate: u32) -> Vec<u8> {
    let count = channels.len().max(1);
    let frames = channels.iter().map(|c| c.len()).max().unwrap_or(0);
    let data_len = frames * count * 2;
    let mut bytes = Vec::with_capacity(44 + data_len);
    let channels_u16 = u16::try_from(count).unwrap();
    let block = channels_u16 * 2;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&u32::try_from(36 + data_len).unwrap().to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * u32::from(block)).to_le_bytes());
    bytes.extend_from_slice(&block.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&u32::try_from(data_len).unwrap().to_le_bytes());
    for frame in 0..frames {
        for channel in channels {
            let value = channel.get(frame).copied().unwrap_or(0.0);
            let quantised = (f64::from(value) * 32767.0)
                .round()
                .clamp(-32768.0, 32767.0) as i16;
            bytes.extend_from_slice(&quantised.to_le_bytes());
        }
    }
    bytes
}

/// vulpine-gpui-music's `wav::encode_pcm24` as it stood before the crates shared a writer.
fn old_music_pcm24(left: &[f32], right: &[f32], rate: u32) -> Vec<u8> {
    let frames = left.len().max(right.len());
    let data_len = (frames * 6) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 6).to_le_bytes());
    b.extend_from_slice(&6u16.to_le_bytes());
    b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    const FULL: f32 = 8_388_607.0;
    for i in 0..frames {
        for ch in [left, right] {
            let v = ch.get(i).copied().unwrap_or(0.0);
            let v = if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let q = (v * FULL).round() as i32;
            b.extend_from_slice(&q.to_le_bytes()[..3]);
        }
    }
    b
}

/// Every edge a quantiser can trip on, then a seeded sweep a little past full scale.
fn sweep(len: usize, seed: u32) -> Vec<f32> {
    let mut out = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        -0.5,
        2.0,
        -2.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MIN_POSITIVE,
        1e-9,
        -1e-9,
        0.999_999_94,
        -0.999_999_94,
        1.000_000_1,
        -1.000_000_1,
        0.5 / 32_767.0,
        -0.5 / 32_767.0,
        0.5 / 8_388_607.0,
        -0.5 / 8_388_607.0,
    ];
    let mut state = seed;
    while out.len() < len {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        out.push((f64::from(state) / f64::from(u32::MAX) * 2.4 - 1.2) as f32);
    }
    out
}

#[test]
fn the_16_bit_writer_is_byte_for_byte_gpui_cues_old_one() {
    let (left, right) = (sweep(20_000, 7), sweep(19_000, 11));
    for channels in [vec![&left[..]], vec![&left[..], &right[..]], vec![]] {
        assert_eq!(
            encode(&channels, 48_000, BitDepth::Pcm16),
            old_cues_pcm16(&channels, 48_000),
            "{} channel(s)",
            channels.len()
        );
    }
}

#[test]
fn the_24_bit_writer_is_byte_for_byte_gpui_music_old_one() {
    let (left, right) = (sweep(20_000, 3), sweep(19_000, 5));
    assert_eq!(
        encode(&[&left, &right], 48_000, BitDepth::Pcm24),
        old_music_pcm24(&left, &right, 48_000)
    );
}

#[test]
fn the_header_round_trips_at_16_and_24_bits_mono_and_stereo() {
    let left = [0.0f32, 0.25, -0.5, 1.0, -1.0, 0.125, 0.75];
    let right = [0.5f32, -0.25, 0.0, -1.0];
    for depth in [BitDepth::Pcm16, BitDepth::Pcm24] {
        let (bits, width) = match depth {
            BitDepth::Pcm16 => (16u16, 2usize),
            BitDepth::Pcm24 => (24, 3),
        };
        for channels in [vec![&left[..]], vec![&left[..], &right[..]]] {
            let label = format!("{bits}-bit, {} channel(s)", channels.len());
            let count = channels.len();
            let b = encode(&channels, 44_100, depth);
            let data = left.len() * count * width;
            assert_eq!(b.len(), 44 + data, "{label}");
            assert_eq!(&b[0..4], b"RIFF");
            assert_eq!(u32_at(&b, 4) as usize, b.len() - 8, "{label}");
            assert_eq!(&b[8..16], b"WAVEfmt ");
            assert_eq!(u32_at(&b, 16), 16, "{label}: fmt size");
            assert_eq!(u16_at(&b, 20), 1, "{label}: PCM");
            assert_eq!(usize::from(u16_at(&b, 22)), count, "{label}: channels");
            assert_eq!(u32_at(&b, 24), 44_100, "{label}: rate");
            assert_eq!(
                u32_at(&b, 28) as usize,
                44_100 * count * width,
                "{label}: byte rate"
            );
            assert_eq!(usize::from(u16_at(&b, 32)), count * width, "{label}: block");
            assert_eq!(u16_at(&b, 34), bits, "{label}: bits");
            assert_eq!(&b[36..40], b"data");
            assert_eq!(u32_at(&b, 40) as usize, data, "{label}: data size");

            let wav = decode(&b).unwrap_or_else(|e| panic!("{label}: {e}"));
            assert_eq!(wav.sample_rate, 44_100, "{label}");
            assert_eq!(
                wav.format,
                if bits == 16 {
                    Format::Pcm16
                } else {
                    Format::Pcm24
                }
            );
            assert_eq!(wav.channels.len(), count, "{label}");
            assert_eq!(wav.frames(), left.len(), "{label}");
            // a read is the written sample to within two steps of the depth (written at 2^(bits-1) - 1, read at 2^(bits-1))
            let step = 2.0 / (1u32 << (bits - 1)) as f32;
            for (c, written) in channels.iter().enumerate() {
                for (i, read) in wav.channels[c].iter().enumerate() {
                    let want = written.get(i).copied().unwrap_or(0.0);
                    assert!(
                        (read - want).abs() <= step,
                        "{label}: channel {c} sample {i} read {read}, wrote {want}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_16_bit_wav_interleaves_its_channels_and_saturates() {
    let left = [0.0f32, 0.5, -1.0];
    let right = [1.0f32, -0.5, 2.0];
    let bytes = encode(&[&left, &right], 48_000, BitDepth::Pcm16);
    let data: Vec<i16> = bytes[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect();
    assert_eq!(data, vec![0, 32767, 16384, -16384, -32767, 32767]);
}

#[test]
fn a_24_bit_wav_quantises_full_scale_without_wrapping() {
    let b = encode(
        &[&[1.0, -1.0, 2.0], &[0.5, 0.0, -2.0]],
        48_000,
        BitDepth::Pcm24,
    );
    let s = |i: usize| {
        let o = 44 + i * 3;
        i32::from_le_bytes([0, b[o], b[o + 1], b[o + 2]]) >> 8
    };
    assert_eq!(s(0), 8_388_607);
    assert_eq!(s(1), 4_194_304);
    assert_eq!(s(2), -8_388_607);
    assert_eq!(s(3), 0);
    assert_eq!(s(4), 8_388_607, "clamped, not wrapped");
    assert_eq!(s(5), -8_388_607);
}

/// A WAV of the given fmt chunk body and data, with a LIST chunk of odd size (and its pad byte) between them.
fn hand_built(fmt: &[u8], data: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(b"WAVE");
    b.extend_from_slice(b"fmt ");
    b.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    b.extend_from_slice(fmt);
    b.extend_from_slice(b"LIST");
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(b"abc\0");
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(data);
    b
}

fn fmt_chunk(tag: u16, channels: u16, rate: u32, bits: u16) -> Vec<u8> {
    let block = channels * bits / 8;
    let mut f = Vec::new();
    f.extend_from_slice(&tag.to_le_bytes());
    f.extend_from_slice(&channels.to_le_bytes());
    f.extend_from_slice(&rate.to_le_bytes());
    f.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    f.extend_from_slice(&block.to_le_bytes());
    f.extend_from_slice(&bits.to_le_bytes());
    f
}

#[test]
fn a_float_wav_reads_its_samples_and_mono_averages_the_channels() {
    let frames = [[0.5f32, -0.25], [1.0, 0.0], [-1.0, -0.5]];
    let data: Vec<u8> = frames
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let wav = decode(&hand_built(&fmt_chunk(3, 2, 24_000, 32), &data)).unwrap();
    assert_eq!(wav.format, Format::Float32);
    assert_eq!(wav.sample_rate, 24_000);
    assert_eq!(
        wav.channels,
        vec![vec![0.5, 1.0, -1.0], vec![-0.25, 0.0, -0.5]]
    );
    assert_eq!(wav.mono(), vec![0.125, 0.5, -0.75]);
}

#[test]
fn an_extensible_wav_reads_by_its_subformat() {
    let mut fmt = fmt_chunk(0xFFFE, 1, 48_000, 16);
    fmt.extend_from_slice(&22u16.to_le_bytes());
    fmt.extend_from_slice(&16u16.to_le_bytes());
    fmt.extend_from_slice(&4u32.to_le_bytes());
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&[0u8; 14]);
    let data: Vec<u8> = [16_384i16, -32_768]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let wav = decode(&hand_built(&fmt, &data)).unwrap();
    assert_eq!(wav.format, Format::Pcm16);
    assert_eq!(wav.channels, vec![vec![0.5, -1.0]]);
}

#[test]
fn what_is_not_a_readable_wav_is_named() {
    assert_eq!(decode(b"RIFX\0\0\0\0WAVE"), Err(WavError::NotRiffWave));
    assert_eq!(decode(b"RIFF"), Err(WavError::NotRiffWave));
    let mut data_first = b"RIFF\0\0\0\0WAVEdata\x02\0\0\0\0\0".to_vec();
    data_first.extend_from_slice(b"fmt ");
    assert_eq!(decode(&data_first), Err(WavError::DataBeforeFmt));
    assert_eq!(
        decode(&hand_built(&fmt_chunk(1, 1, 8_000, 8), &[0, 0])),
        Err(WavError::Unsupported { format: 1, bits: 8 })
    );
    assert_eq!(
        decode(&hand_built(&fmt_chunk(1, 1, 0, 16), &[0, 0])),
        Err(WavError::NoSampleRate)
    );
    let mut no_data = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
    no_data.extend_from_slice(&fmt_chunk(1, 1, 8_000, 16));
    assert_eq!(decode(&no_data), Err(WavError::NoData));
}

/// RIFF, WAVE and a 16-bit stereo 8 kHz fmt chunk: the start every hand-cut file below shares.
fn stereo_16_bit_head() -> Vec<u8> {
    let mut b = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
    b.extend_from_slice(&fmt_chunk(1, 2, 8_000, 16));
    b
}

#[test]
fn a_data_chunk_sized_past_the_end_reads_its_whole_frames_and_drops_the_partial_one() {
    let mut b = stereo_16_bit_head();
    b.extend_from_slice(b"data");
    b.extend_from_slice(&1_000u32.to_le_bytes());
    for v in [16_384i16, -16_384, 8_192, -8_192] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&[0x00, 0x40]); // half a frame: the left sample alone
    let wav = decode(&b).unwrap();
    assert_eq!(wav.channels, vec![vec![0.5, 0.25], vec![-0.5, -0.25]]);
}

#[test]
fn a_chunk_sized_u32_max_ends_the_walk_without_wrapping() {
    let mut b = stereo_16_bit_head();
    b.extend_from_slice(b"JUNK");
    b.extend_from_slice(&u32::MAX.to_le_bytes());
    b.extend_from_slice(b"data\x04\0\0\0\0\0\0\0");
    assert_eq!(decode(&b), Err(WavError::NoData));
}

#[test]
fn a_fmt_chunk_shorter_than_16_bytes_is_named() {
    let mut b = b"RIFF\0\0\0\0WAVEfmt \x0e\0\0\0".to_vec();
    b.extend_from_slice(&fmt_chunk(1, 1, 8_000, 16)[..14]);
    b.extend_from_slice(b"data\x02\0\0\0\0\0");
    assert_eq!(decode(&b), Err(WavError::ShortFmt));
}
