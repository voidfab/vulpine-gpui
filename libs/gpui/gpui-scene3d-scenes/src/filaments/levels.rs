//! The signal filaments' voice tracks (split out of filaments.rs, byte for byte): a recorded `vulpine.level.v1` track
//! and the presence's stand-in envelope.

use super::LEVEL_SCHEMA;

/// A recorded level track: `vulpine.level.v1`, one JSON object a line. The first line is the header
/// (`{"schema":"vulpine.level.v1","rate_hz":60,"source":"playback",...}`), each later line one sample
/// (`{"t_ms":16,"out":0.31}`; `out` is the playback level 0..1, `in` the microphone's when recorded). Numbers only:
/// never words, never audio.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelTrack {
    pub rate_hz: f32,
    pub source: String,
    pub out: Vec<f32>,
}

impl LevelTrack {
    pub fn parse(text: &str) -> Result<LevelTrack, String> {
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let head: serde_json::Value = lines
            .next()
            .ok_or("an empty level file")
            .and_then(|l| serde_json::from_str(l).map_err(|_| "the header is not JSON"))?;
        if head["schema"] != LEVEL_SCHEMA {
            return Err(format!("the header's schema is not {LEVEL_SCHEMA}"));
        }
        let rate_hz = head["rate_hz"].as_f64().unwrap_or(0.0) as f32;
        if !(1.0..=1000.0).contains(&rate_hz) {
            return Err("rate_hz is 1..1000".into());
        }
        let mut out = Vec::new();
        for (n, line) in lines.enumerate() {
            let row: serde_json::Value =
                serde_json::from_str(line).map_err(|_| format!("line {} is not JSON", n + 2))?;
            let level = row["out"]
                .as_f64()
                .ok_or_else(|| format!("line {} has no out level", n + 2))?;
            out.push((level as f32).clamp(0.0, 1.0));
        }
        if out.is_empty() {
            return Err("no samples".into());
        }
        Ok(LevelTrack {
            rate_hz,
            source: head["source"].as_str().unwrap_or("").to_string(),
            out,
        })
    }

    pub fn seconds(&self) -> f64 {
        self.out.len() as f64 / f64::from(self.rate_hz)
    }

    /// The level `t` seconds in (linear between samples; 0 outside the track).
    pub fn at(&self, t: f64) -> f32 {
        if !(0.0..self.seconds()).contains(&t) {
            return 0.0;
        }
        let x = t * f64::from(self.rate_hz);
        let i = x.floor() as usize;
        let a = self.out[i];
        let b = *self.out.get(i + 1).unwrap_or(&a);
        a + (b - a) * (x - i as f64) as f32
    }
}

/// The presence's stand-in, seconds into a speaking phase: syllables at 4.3 Hz under 4.2 s phrases with two short
/// pauses, looping. What the strands follow when the window sees that the fox speaks but no level (the observer link
/// carries none yet). Deterministic; nothing audible.
pub fn presence_level(t: f64) -> f32 {
    const PHRASE_S: f64 = 4.2;
    if t < 0.0 {
        return 0.0;
    }
    let t = t % PHRASE_S;
    if (1.45..1.7).contains(&t) || (2.9..3.1).contains(&t) {
        return 0.0;
    }
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = (std::f64::consts::PI * t / PHRASE_S).sin().max(0.0);
    let stress = 0.75 + 0.25 * (t * 1.7).sin();
    (syllable * phrase * stress).clamp(0.0, 1.0) as f32
}
