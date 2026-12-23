//! A sample run for a gallery, a settings page's preview or a film: a house's evening scene drafted in four steps and a
//! fifth that asks first, as a plan at `t` seconds from its start (it holds at its end). Plain words; a host shows it
//! to let a person see the card move before a real run does.

use super::{RunStep, Standing, SubStep};

/// A sub-step: its key, its doing and done words, and when it appears and finishes, in seconds from its step's start.
type Beat = (&'static str, &'static str, &'static str, f64, f64);

/// The steps: key, words, how long it works, its sub-steps.
const SCRIPT: [(&str, &str, f64, &[Beat]); 4] = [
    (
        "sensors",
        "Read the room's sensors",
        3.0,
        &[
            ("read", "Reading 6 sensors", "Read 6 sensors", 0.2, 1.3),
            (
                "hour",
                "Smoothing the last hour",
                "Smoothed the last hour",
                1.5,
                2.6,
            ),
        ],
    ),
    (
        "yesterday",
        "Compare with yesterday",
        2.1,
        &[("hours", "Matching the hours", "Matched 24 hours", 0.2, 1.7)],
    ),
    (
        "scene",
        "Draft the evening scene",
        3.6,
        &[
            ("lamps", "Picking the lamps", "Picked 4 lamps", 0.2, 1.2),
            ("warmth", "Setting the warmth", "Set 2700 K", 1.4, 2.3),
            ("fade", "Timing the fade", "A 3 s fade", 2.5, 3.2),
        ],
    ),
    (
        "check",
        "Check every lamp answers",
        2.2,
        &[("ping", "Asking each lamp", "All 4 answered", 0.2, 1.8)],
    ),
];

/// When the first step starts, in seconds (the card shows every step waiting first).
pub const LEAD_IN: f64 = 0.6;

/// How long the sample runs before it holds at its last step, in seconds.
pub fn length() -> f64 {
    LEAD_IN + SCRIPT.iter().map(|(_, _, secs, _)| secs).sum::<f64>()
}

/// The sample plan at `t` seconds from its start.
pub fn sample(t: f64) -> Vec<RunStep> {
    // At or past its end every step is done, whatever the sum of the steps' seconds rounds to.
    let ended = t >= length();
    let mut start = LEAD_IN;
    let mut steps = Vec::with_capacity(SCRIPT.len() + 1);
    for (key, words, secs, beats) in SCRIPT {
        let into = if ended { secs } else { t - start };
        let step = if into < 0.0 {
            RunStep::new(key, words, Standing::Waiting)
        } else if into >= secs {
            RunStep::new(key, words, Standing::Done).secs(secs.round() as u32)
        } else {
            let lines = beats.iter().filter(|(.., shows, _)| into >= *shows).map(
                |(line, doing, done, _, ends)| {
                    let line = SubStep::doing(*line, *doing);
                    if into >= *ends {
                        line.done(*done)
                    } else {
                        line
                    }
                },
            );
            RunStep::new(key, words, Standing::Working)
                .secs(into.floor() as u32)
                .lines(lines)
        };
        // A finished step keeps its sub-steps, so the card folds them away rather than dropping them.
        let step = if into >= secs {
            step.lines(
                beats
                    .iter()
                    .map(|(line, doing, done, ..)| SubStep::doing(*line, *doing).done(*done)),
            )
        } else {
            step
        };
        steps.push(step);
        start += secs;
    }
    steps.push(RunStep::new("send", "Turn the scene on", Standing::Asks).badge("Asks first"));
    steps
}
