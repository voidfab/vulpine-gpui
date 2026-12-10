//! WAV bytes in and out: a RIFF file with one `fmt ` chunk and one `data` chunk. Written as 16- or 24-bit PCM, any
//! number of channels; read from 16- or 24-bit PCM or 32-bit float (plain or WAVE_FORMAT_EXTENSIBLE), any number of
//! channels. No dependency. For a render saved to a file, a test or a reel; an app that plays samples does not need it.

use std::fmt;

/// How many bits a written sample takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitDepth {
    /// 16-bit PCM: a sample is scaled by 32,767 in f64, rounded, then clamped to the i16 range, so an over-range
    /// negative sample reaches -32,768 (vulpine-gpui-cues' writer).
    Pcm16,
    /// 24-bit PCM: a sample is clamped to ±1 first (a non-finite one is silence), then scaled by 8,388,607 in f32 and
    /// rounded (vulpine-gpui-music's writer).
    Pcm24,
}

impl BitDepth {
    /// Bits per sample.
    pub const fn bits(self) -> u16 {
        match self {
            BitDepth::Pcm16 => 16,
            BitDepth::Pcm24 => 24,
        }
    }

    const fn bytes(self) -> usize {
        self.bits() as usize / 8
    }

    fn put(self, value: f32, out: &mut Vec<u8>) {
        match self {
            BitDepth::Pcm16 => {
                let quantised = (f64::from(value) * 32767.0)
                    .round()
                    .clamp(-32768.0, 32767.0) as i16;
                out.extend_from_slice(&quantised.to_le_bytes());
            }
            BitDepth::Pcm24 => {
                const FULL: f32 = 8_388_607.0;
                let value = if value.is_finite() {
                    value.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                let quantised = (value * FULL).round() as i32;
                out.extend_from_slice(&quantised.to_le_bytes()[..3]);
            }
        }
    }
}

/// A WAV of `channels` (one slice each, interleaved in order; a shorter channel is padded with silence) at
/// `sample_rate` and `depth`. No channel at all writes an empty one-channel file.
///
/// # Panics
///
/// When the file would pass 4 GiB or hold more than 65,535 channels: a WAV's header cannot say either.
pub fn encode(channels: &[&[f32]], sample_rate: u32, depth: BitDepth) -> Vec<u8> {
    let count = channels.len().max(1);
    let frames = channels.iter().map(|c| c.len()).max().unwrap_or(0);
    let block = count * depth.bytes();
    let data_len = frames * block;
    let block = u16::try_from(block).expect("a WAV holds at most 65,535 channels");
    let channels_u16 = u16::try_from(count).expect("a WAV holds at most 65,535 channels");
    let mut bytes = Vec::with_capacity(44 + data_len);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(
        &u32::try_from(36 + data_len)
            .expect("a WAV under 4 GiB")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * u32::from(block)).to_le_bytes());
    bytes.extend_from_slice(&block.to_le_bytes());
    bytes.extend_from_slice(&depth.bits().to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(
        &u32::try_from(data_len)
            .expect("a WAV under 4 GiB")
            .to_le_bytes(),
    );
    for frame in 0..frames {
        for channel in channels {
            depth.put(channel.get(frame).copied().unwrap_or(0.0), &mut bytes);
        }
    }
    bytes
}

/// How a read file stored its samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pcm16,
    Pcm24,
    Float32,
}

/// A read WAV: its rate, how it was stored and each channel's samples in full scale (±1).
#[derive(Clone, Debug, PartialEq)]
pub struct Wav {
    pub sample_rate: u32,
    pub format: Format,
    pub channels: Vec<Vec<f32>>,
}

impl Wav {
    /// Samples per channel.
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    /// The channels averaged to one (summed in order in f32, then divided by the count).
    pub fn mono(&self) -> Vec<f32> {
        let count = self.channels.len().max(1) as f32;
        (0..self.frames())
            .map(|i| {
                let mut sum = 0.0f32;
                for channel in &self.channels {
                    sum += channel[i];
                }
                sum / count
            })
            .collect()
    }
}

/// Why bytes did not read as a WAV.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WavError {
    /// Not a RIFF file of type WAVE.
    NotRiffWave,
    /// A `data` chunk came before any `fmt ` chunk.
    DataBeforeFmt,
    /// A sample format other than 16- or 24-bit PCM or 32-bit float.
    Unsupported { format: u16, bits: u16 },
    /// The `fmt ` chunk says zero samples a second.
    NoSampleRate,
    /// A `fmt ` chunk shorter than the 16 bytes PCM's needs.
    ShortFmt,
    /// No `data` chunk.
    NoData,
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WavError::NotRiffWave => f.write_str("not a RIFF WAVE file"),
            WavError::DataBeforeFmt => f.write_str("a data chunk before the fmt chunk"),
            WavError::Unsupported { format, bits } => {
                write!(f, "unsupported WAV: format {format}, {bits} bits")
            }
            WavError::NoSampleRate => f.write_str("unsupported WAV: 0 Hz"),
            WavError::ShortFmt => f.write_str("a fmt chunk shorter than 16 bytes"),
            WavError::NoData => f.write_str("no data chunk"),
        }
    }
}

impl std::error::Error for WavError {}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// The WAVE_FORMAT_EXTENSIBLE tag: the real format is the subformat GUID's first two bytes.
const EXTENSIBLE: u16 = 0xFFFE;

/// Reads a WAV's first `data` chunk with the `fmt ` chunk before it. Chunks it does not need are skipped (with their
/// pad byte); a data chunk cut short by the end of the file reads its whole frames. A `fmt ` chunk shorter than
/// 16 bytes is [`WavError::ShortFmt`].
pub fn decode(bytes: &[u8]) -> Result<Wav, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotRiffWave);
    }
    let mut at = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    // every step saturates: a chunk size near u32::MAX must not wrap a 32-bit usize
    while bytes.len().saturating_sub(at) >= 8 {
        let id = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4) as usize;
        let body = &bytes[at + 8..(at + 8).saturating_add(size).min(bytes.len())];
        if id == b"fmt " {
            if body.len() < 16 {
                return Err(WavError::ShortFmt);
            }
            let mut tag = u16_at(body, 0);
            if tag == EXTENSIBLE && body.len() >= 26 {
                tag = u16_at(body, 24);
            }
            fmt = Some((tag, u16_at(body, 2), u32_at(body, 4), u16_at(body, 14)));
        } else if id == b"data" {
            let (tag, channels, sample_rate, bits) = fmt.ok_or(WavError::DataBeforeFmt)?;
            if sample_rate == 0 {
                return Err(WavError::NoSampleRate);
            }
            let format = match (tag, bits) {
                (1, 16) => Format::Pcm16,
                (1, 24) => Format::Pcm24,
                (3, 32) => Format::Float32,
                (format, bits) => return Err(WavError::Unsupported { format, bits }),
            };
            let count = usize::from(channels.max(1));
            let width = usize::from(bits / 8);
            let mut out = vec![Vec::with_capacity(body.len() / (width * count)); count];
            for frame in body.chunks_exact(width * count) {
                for (channel, s) in out.iter_mut().zip(frame.chunks_exact(width)) {
                    channel.push(match format {
                        Format::Pcm16 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0,
                        Format::Pcm24 => {
                            (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0
                        }
                        Format::Float32 => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                    });
                }
            }
            return Ok(Wav {
                sample_rate,
                format,
                channels: out,
            });
        }
        at = at
            .saturating_add(8)
            .saturating_add(size)
            .saturating_add(size & 1);
    }
    Err(WavError::NoData)
}
