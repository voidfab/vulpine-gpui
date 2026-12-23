//! In-memory playback of a WAV clip: the bytes arrive in base64 parts, are joined in memory, read as a RIFF/WAVE
//! header, and played from memory through AVFoundation's `AVAudioPlayer initWithData:error:`. No file is written.
//! Library-shaped: nothing here knows where the parts come from or what the clip is.
//!
//! - [`join_base64`]: the parts, decoded and joined in order (a byte split of one WAV, the first part carrying the
//!   header), refusing anything that is not base64;
//! - [`WavHeader`]: the header's facts ([`WavHeader::read`] refuses a buffer that is not a PCM or float WAV);
//! - [`Clip`]: the bytes and their [`WavHeader`], checked once;
//! - [`play`]: hands a [`Clip`] to `AVAudioPlayer` on the calling thread (call it on the main thread). The player is
//!   kept until the next [`play`] or [`stop`], which stops the one before: one clip at a time.

use std::fmt;

/// Why a clip cannot be played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipError {
    /// A part is not standard base64.
    Base64 { part: usize },
    /// The bytes are not a RIFF/WAVE file with a `fmt ` and a `data` chunk.
    NotWav(&'static str),
    /// macOS refused it (AVAudioPlayer's words), or this platform plays nothing.
    Player(String),
}

impl fmt::Display for ClipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClipError::Base64 { part } => write!(f, "part {part} is not base64"),
            ClipError::NotWav(why) => write!(f, "not a wav: {why}"),
            ClipError::Player(why) => write!(f, "the player refused it: {why}"),
        }
    }
}

impl std::error::Error for ClipError {}

fn sextet(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Standard base64 (padding optional) to bytes; None on any other character.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let body = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in body.bytes() {
        acc = (acc << 6) | u32::from(sextet(b)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Every part decoded and joined in order (memory only).
pub fn join_base64<'a>(parts: impl IntoIterator<Item = &'a str>) -> Result<Vec<u8>, ClipError> {
    let mut out = Vec::new();
    for (part, text) in parts.into_iter().enumerate() {
        out.extend(decode_base64(text).ok_or(ClipError::Base64 { part })?);
    }
    Ok(out)
}

/// A WAV's header facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavHeader {
    /// 1 (PCM) or 3 (IEEE float); 0xFFFE (extensible) reads as given.
    pub format: u16,
    pub channels: u16,
    pub sample_rate: u32,
    pub bits: u16,
    /// The `data` chunk's length as the header says it, cut to the bytes present.
    pub data_len: u32,
}

impl WavHeader {
    /// Reads a RIFF/WAVE header: the `fmt ` chunk, then the `data` chunk's length.
    pub fn read(bytes: &[u8]) -> Result<WavHeader, ClipError> {
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(ClipError::NotWav("no RIFF/WAVE header"));
        }
        let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let u32_at =
            |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        let mut at = 12;
        let mut fmt: Option<(u16, u16, u32, u16)> = None;
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let len = u32_at(at + 4) as usize;
            let body = at + 8;
            if id == b"fmt " {
                if len < 16 || body + 16 > bytes.len() {
                    return Err(ClipError::NotWav("a short fmt chunk"));
                }
                fmt = Some((
                    u16_at(body),
                    u16_at(body + 2),
                    u32_at(body + 4),
                    u16_at(body + 14),
                ));
            } else if id == b"data" {
                let Some((format, channels, sample_rate, bits)) = fmt else {
                    return Err(ClipError::NotWav("data before fmt"));
                };
                if !matches!(format, 1 | 3 | 0xFFFE) || channels == 0 || sample_rate == 0 {
                    return Err(ClipError::NotWav("not PCM or float audio"));
                }
                let present = bytes.len().saturating_sub(body).min(len);
                return Ok(WavHeader {
                    format,
                    channels,
                    sample_rate,
                    bits,
                    data_len: u32::try_from(present).unwrap_or(u32::MAX),
                });
            }
            // Chunks are padded to an even length.
            at = body.saturating_add(len).saturating_add(len & 1);
        }
        Err(ClipError::NotWav("no data chunk"))
    }

    /// The audio's length in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        let frame = u64::from(self.channels) * u64::from(self.bits.max(8) / 8);
        let per_second = frame * u64::from(self.sample_rate);
        (u64::from(self.data_len) * 1_000)
            .checked_div(per_second)
            .unwrap_or(0)
    }
}

/// A WAV ready to play: its bytes and its header, checked once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    bytes: Vec<u8>,
    wav: WavHeader,
}

impl Clip {
    /// Checks the bytes are a WAV ([`WavHeader::read`]).
    pub fn from_wav(bytes: Vec<u8>) -> Result<Clip, ClipError> {
        let wav = WavHeader::read(&bytes)?;
        Ok(Clip { bytes, wav })
    }

    /// The parts of a clip, joined ([`join_base64`]) and checked.
    pub fn from_base64_parts<'a>(
        parts: impl IntoIterator<Item = &'a str>,
    ) -> Result<Clip, ClipError> {
        Clip::from_wav(join_base64(parts)?)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn wav(&self) -> WavHeader {
        self.wav
    }
}

#[cfg(target_os = "macos")]
mod player {
    use std::cell::RefCell;

    use objc2::msg_send;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSData, NSString};

    use super::{Clip, ClipError};

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    /// A main-thread voice independent of the shared preview slot. Dropping
    /// its owner (for instance, closing a movie) silences just this voice.
    pub struct ClipVoice(Retained<AnyObject>);

    impl ClipVoice {
        /// The playhead in seconds, including the offset passed to [`start`].
        /// A stopped player can report zero again; never rewind to that value.
        pub fn position(&self) -> Option<f64> {
            // SAFETY: the retained AVAudioPlayer exposes isPlaying (BOOL) and
            // currentTime (NSTimeInterval, a double); neither has arguments.
            let t: f64 = unsafe { msg_send![&*self.0, currentTime] };
            let running: Bool = unsafe { msg_send![&*self.0, isPlaying] };
            (running.as_bool() && t.is_finite() && t >= 0.).then_some(t)
        }
    }

    impl Drop for ClipVoice {
        fn drop(&mut self) {
            // SAFETY: this is the AVAudioPlayer retained in start. No argument or return value.
            let () = unsafe { msg_send![&*self.0, stop] };
        }
    }

    thread_local! {
        /// The player playing now (AVAudioPlayer stops when released).
        static CURRENT: RefCell<Option<ClipVoice>> = const { RefCell::new(None) };
    }

    pub fn stop() {
        CURRENT.with(|slot| drop(slot.take()));
    }

    pub fn play(clip: &Clip) -> Result<(), ClipError> {
        stop();
        let voice = start(clip, std::time::Duration::ZERO)?;
        CURRENT.with(|slot| *slot.borrow_mut() = Some(voice));
        Ok(())
    }

    /// Play from the indicated time, returning ownership of this voice to
    /// the caller. Call on the main thread. Does not replace a preview.
    pub fn start(clip: &Clip, at: std::time::Duration) -> Result<ClipVoice, ClipError> {
        let class = AnyClass::get(c"AVAudioPlayer")
            .ok_or_else(|| ClipError::Player("AVAudioPlayer is missing".into()))?;
        let data = NSData::with_bytes(clip.bytes());
        let mut error: Option<Retained<AnyObject>> = None;
        // SAFETY: `alloc` on the AVAudioPlayer class gives an allocated receiver; `initWithData:error:` takes an
        // NSData and an NSError out-parameter, consumes the receiver and returns nil (None) on a refusal.
        let player: Option<Retained<AnyObject>> = unsafe {
            let allocated: Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![allocated, initWithData: &*data, error: &mut error]
        };
        let Some(player) = player else {
            let why = error.map_or_else(
                || "no reason given".to_string(),
                |e| {
                    // SAFETY: `e` is the NSError AVAudioPlayer set; `localizedDescription` returns an NSString.
                    let words: Option<Retained<NSString>> =
                        unsafe { msg_send![&*e, localizedDescription] };
                    words.map_or_else(|| "no reason given".to_string(), |w| w.to_string())
                },
            );
            return Err(ClipError::Player(why));
        };
        if !at.is_zero() {
            // SAFETY: AVAudioPlayer.currentTime is a read-write NSTimeInterval (double, in seconds).
            let () = unsafe { msg_send![&*player, setCurrentTime: at.as_secs_f64()] };
        }
        // SAFETY: `player` is a live AVAudioPlayer; `play` takes no argument and returns a BOOL.
        let started: Bool = unsafe { msg_send![&*player, play] };
        if !started.as_bool() {
            return Err(ClipError::Player("it would not start".into()));
        }
        Ok(ClipVoice(player))
    }
}

#[cfg(target_os = "macos")]
pub use player::{start, ClipVoice};

/// Plays `clip` from memory, stopping the one before. Call it on the main thread. Nothing is written to disk.
pub fn play(clip: &Clip) -> Result<(), ClipError> {
    #[cfg(target_os = "macos")]
    {
        player::play(clip)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = clip;
        Err(ClipError::Player("this platform plays no clip".into()))
    }
}

/// Stops the clip playing now, if one is.
pub fn stop() {
    #[cfg(target_os = "macos")]
    player::stop();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16-bit mono WAV of `samples` silent samples at 16 kHz.
    fn wav(samples: usize) -> Vec<u8> {
        let data = samples * 2;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend(u32::try_from(36 + data).unwrap().to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes()); // PCM
        out.extend(1u16.to_le_bytes()); // mono
        out.extend(16_000u32.to_le_bytes());
        out.extend(32_000u32.to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(u32::try_from(data).unwrap().to_le_bytes());
        out.extend(std::iter::repeat_n(0u8, data));
        out
    }

    fn encode(bytes: &[u8]) -> String {
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = (u32::from(chunk[0]) << 16)
                | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
                | u32::from(*chunk.get(2).unwrap_or(&0));
            for k in 0..4 {
                if k <= chunk.len() {
                    out.push(ABC[((n >> (18 - 6 * k)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    #[test]
    fn parts_join_into_the_wav_they_were_cut_from() {
        let whole = wav(8_000);
        // A byte split, as the gateway cuts a clip (the header only in the first part).
        let (a, b) = whole.split_at(1_001);
        let parts = [encode(a), encode(b)];
        let clip = Clip::from_base64_parts(parts.iter().map(String::as_str)).expect("a clip");
        assert_eq!(clip.bytes(), &whole[..]);
        let w = clip.wav();
        assert_eq!(
            (w.format, w.channels, w.sample_rate, w.bits, w.data_len),
            (1, 1, 16_000, 16, 16_000)
        );
        assert_eq!(w.duration_ms(), 500);
    }

    #[test]
    fn base64_and_headers_are_checked() {
        assert_eq!(decode_base64("aGk="), Some(b"hi".to_vec()));
        assert_eq!(decode_base64("aGk"), Some(b"hi".to_vec()));
        assert_eq!(decode_base64("a!"), None);
        assert_eq!(
            join_base64(["aGk=", "%%"]).unwrap_err(),
            ClipError::Base64 { part: 1 }
        );
        assert!(matches!(
            Clip::from_wav(b"not a wav at all".to_vec()),
            Err(ClipError::NotWav(_))
        ));
        let mut cut = wav(10);
        cut.truncate(46);
        assert_eq!(
            Clip::from_wav(cut)
                .expect("a header, its data cut")
                .wav()
                .data_len,
            2,
            "the data present, not the length the header claims"
        );
        let mut no_data = wav(0);
        no_data.truncate(36);
        assert_eq!(
            WavHeader::read(&no_data).unwrap_err(),
            ClipError::NotWav("no data chunk")
        );
    }
}
