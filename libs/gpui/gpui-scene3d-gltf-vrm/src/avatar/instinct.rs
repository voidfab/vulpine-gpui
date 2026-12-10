//! The avatar's typed questions and their gate ("Picks over decision.v1"): five decision.v1 questions about a reply,
//! asked of whatever model answers the contract, and a gate that lets an answer act only when it is sure enough, so the
//! model never sets a weight and an unsure model moves nothing.
//!
//! The question set and the thresholds are open-annie's instinct (Apache-2.0, `packages/core/src/instinct.js`): only
//! the questions and the numbers are taken, the code is this crate's: `performs` (a noul: is the avatar
//! committing to an action in its own current words), `what` (a choice over the rig's declared clips and `none`),
//! `reaction` (eight body-language reactions and `none`), `face` (the face vocabulary, [`FACES`]) and `energy` (gentle,
//! moderate, high). The fixture `tests/fixtures/avatar-instinct.v1.json` (the kit's own) is the request this module
//! builds for the fox's clips; a test holds the two equal.
//!
//! The gate ([`Gate::gate`]): every answer passes decision.v1's own checks first (typed as asked, a choice among its
//! options, probabilities that sum to 1, a noul in `0..=1`); a refused or missing answer abstains for its question
//! alone, it is never a no. Then: a face acts at p >= [`FACE_P`]; a reaction only on the reply's final words, at p >=
//! [`REACTION_P`], and not within [`REACTION_COOLDOWN_S`] of the last; a clip at [`CLIP_P_FINAL`] on the final words or
//! [`CLIP_P_GESTURE`] / [`CLIP_P_ACTION`] on a partial, an action clip only with a spoken commitment (`performs` >=
//! [`COMMIT_FINAL`] / [`COMMIT_PARTIAL`]), and at most once a turn on partials; `performs` <= [`VETO_PERFORMS_MAX`] with
//! `what` at `none` >= [`VETO_NONE_MIN`] vetoes any clip. `energy` scales the face's intensity.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use super::director::{FacePick, Family};
use super::mood::GUARD_TOLERANCE;
use super::picks::Expression;
use super::wire::{
    DecisionAnswer, DecisionAnswerValue, DecisionQuestion, DecisionQuestionType, DecisionRequest,
};

/// The question ids, in the order the pack lists them.
pub const QUESTIONS: [&str; 5] = ["performs", "what", "reaction", "face", "energy"];

/// A face acts at this probability or more.
pub const FACE_P: f64 = 0.6;
/// A reaction acts at this probability or more (final words only).
pub const REACTION_P: f64 = 0.75;
/// The least time between two reactions, seconds.
pub const REACTION_COOLDOWN_S: f64 = 5.0;
/// A clip acts on the reply's final words at this probability.
pub const CLIP_P_FINAL: f64 = 0.6;
/// A gesture clip acts on a partial at this probability.
pub const CLIP_P_GESTURE: f64 = 0.8;
/// An action clip acts on a partial at this probability.
pub const CLIP_P_ACTION: f64 = 0.85;
/// An action clip needs `performs` at this on the final words...
pub const COMMIT_FINAL: f64 = 0.5;
/// ...and at this on a partial.
pub const COMMIT_PARTIAL: f64 = 0.6;
/// `performs` at or under this...
pub const VETO_PERFORMS_MAX: f64 = 0.2;
/// ...with `what` at `none` at or over this vetoes every clip.
pub const VETO_NONE_MIN: f64 = 0.7;

/// One face of the vocabulary: its name, family, mix of emotion presets and the criterion the model reads.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FaceDef {
    pub name: &'static str,
    pub family: Family,
    pub mix: &'static [(Expression, f32)],
    pub when: &'static str,
}

impl FaceDef {
    /// The face as a director pick at `intensity`.
    pub fn pick(&self, intensity: f32) -> FacePick {
        FacePick {
            name: self.name,
            family: self.family,
            mix: self.mix,
            intensity: intensity.clamp(0.0, 1.0),
        }
    }
}

use super::picks::Expression::{
    Angry as AN, Happy as HA, Relaxed as RE, Sad as SA, Surprised as SU,
};

const fn face(
    name: &'static str,
    family: Family,
    mix: &'static [(Expression, f32)],
    when: &'static str,
) -> FaceDef {
    FaceDef {
        name,
        family,
        mix,
        when,
    }
}

/// The face vocabulary: neutral and 21 faces over the five emotion presets (open-annie's table, its values only).
pub static FACES: [FaceDef; 22] = [
    face(
        "neutral",
        Family::Calm,
        &[],
        "no particular feeling; calm attention",
    ),
    face(
        "happy",
        Family::Warm,
        &[(HA, 0.7)],
        "warm pleasure, a friendly greeting, liking what was said",
    ),
    face(
        "joyful",
        Family::Warm,
        &[(HA, 1.0)],
        "big delight, celebration, great news",
    ),
    face(
        "amused",
        Family::Warm,
        &[(HA, 0.5), (RE, 0.3)],
        "finding something funny or cheeky",
    ),
    face(
        "relieved",
        Family::Warm,
        &[(RE, 0.65), (HA, 0.3)],
        "a worry just went away; things turned out fine",
    ),
    face(
        "proud",
        Family::Warm,
        &[(HA, 0.55), (RE, 0.3)],
        "pleased with an achievement",
    ),
    face(
        "tender",
        Family::Warm,
        &[(RE, 0.55), (HA, 0.3)],
        "affection, gentle care, comforting someone",
    ),
    face(
        "playful",
        Family::Warm,
        &[(HA, 0.6), (RE, 0.2)],
        "teasing, mischief, light banter",
    ),
    face(
        "sad",
        Family::Down,
        &[(SA, 1.0)],
        "its own sadness, loss, disappointment",
    ),
    face(
        "concerned",
        Family::Down,
        &[(SA, 0.75), (SU, 0.15)],
        "worry for the other person and their trouble",
    ),
    face(
        "hurt",
        Family::Down,
        &[(SA, 0.7), (AN, 0.15)],
        "feelings hurt by something said to it",
    ),
    face(
        "angry",
        Family::Hot,
        &[(AN, 0.8)],
        "real anger at an insult or an injustice",
    ),
    face(
        "annoyed",
        Family::Hot,
        &[(AN, 0.4), (RE, 0.1)],
        "mild irritation, exasperation",
    ),
    face(
        "skeptical",
        Family::Hot,
        &[(AN, 0.2), (RE, 0.25)],
        "doubt that a claim is right",
    ),
    face(
        "surprised",
        Family::Alert,
        &[(SU, 0.85)],
        "sudden unexpected news, or being interrupted",
    ),
    face(
        "shocked",
        Family::Alert,
        &[(SU, 1.0), (SA, 0.1)],
        "stunned by alarming news",
    ),
    face(
        "afraid",
        Family::Alert,
        &[(SU, 0.5), (SA, 0.4)],
        "fear, feeling threatened",
    ),
    face(
        "curious",
        Family::Alert,
        &[(SU, 0.25), (HA, 0.15)],
        "interest in a question, wanting to know more",
    ),
    face(
        "thinking",
        Family::Calm,
        &[(RE, 0.2)],
        "working something out, explaining how something works",
    ),
    face(
        "embarrassed",
        Family::Calm,
        &[(HA, 0.35), (SA, 0.2)],
        "bashful, flattered, caught out",
    ),
    face(
        "sleepy",
        Family::Calm,
        &[(RE, 0.8)],
        "tired, drowsy, winding down",
    ),
    face(
        "bored",
        Family::Calm,
        &[(RE, 0.4), (SA, 0.15)],
        "uninterested, waiting",
    ),
];

/// The face named `name`.
pub fn face_named(name: &str) -> Option<&'static FaceDef> {
    FACES.iter().find(|f| f.name == name)
}

/// The reactions (body language toward someone) and `none`, each with its criterion.
pub static REACTIONS: [(&str, &str); 9] = [
    (
        "agree",
        "nodding along: it agrees with or accepts what the other person said",
    ),
    (
        "disagree",
        "shaking its head: it declines, refuses or says no",
    ),
    (
        "empathize",
        "softening toward the other person because THEY are hurting",
    ),
    ("celebrate", "sharing the other person's good news or joy"),
    ("recoil", "taken aback, startled, or cut off mid-sentence"),
    ("ponder", "considering a question before answering"),
    ("bashful", "flattered or embarrassed about itself"),
    ("scoff", "dismissing something as silly or unlikely"),
    ("none", "no distinct body-language reaction"),
];

/// How energetic the performance is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Energy {
    Gentle,
    Moderate,
    High,
}

impl Energy {
    pub const ALL: [(Energy, &'static str, &'static str); 3] = [
        (Energy::Gentle, "gentle", "soft, subdued, sad or tender"),
        (Energy::Moderate, "moderate", "normal conversation"),
        (Energy::High, "high", "big, physical, excited"),
    ];

    fn parse(word: &str) -> Option<Energy> {
        Energy::ALL
            .iter()
            .find(|(_, w, _)| *w == word)
            .map(|(e, _, _)| *e)
    }

    /// The face's intensity at this energy (the director caps the apex anyway).
    pub fn intensity(self) -> f32 {
        match self {
            Energy::Gentle => 0.75,
            Energy::Moderate | Energy::High => 1.0,
        }
    }
}

/// A body clip the rig declared (its `play_animation` vocabulary), whether it is an action (it needs a spoken
/// commitment) or a gesture, and when it fits.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: &'static str,
    pub action: bool,
    pub when: &'static str,
}

/// The fox's clips (Vigil's vulpi v4 rig): the pack fixture's.
pub const FOX_CLIPS: [Clip; 4] = [
    Clip {
        name: "attention",
        action: false,
        when: "perking up at something done or finished",
    },
    Clip {
        name: "affection",
        action: false,
        when: "a warm thank-you or fondness",
    },
    Clip {
        name: "juggling",
        action: true,
        when: "showing off a trick, juggling",
    },
    Clip {
        name: "roam",
        action: true,
        when: "wandering off or going somewhere",
    },
];

fn choice(question: &str, criteria: Map<String, Value>) -> DecisionQuestion {
    DecisionQuestion {
        kind: DecisionQuestionType::Choice,
        instructions: Some(Value::from(question)),
        criteria: Some(Value::Object(criteria)),
    }
}

/// The five questions about a reply, `what` over `clips` and `none`.
pub fn instinct_questions(clips: &[Clip]) -> BTreeMap<String, DecisionQuestion> {
    let mut what: Map<String, Value> = clips
        .iter()
        .map(|c| (c.name.to_string(), Value::from(c.when)))
        .collect();
    what.insert(
        "none".into(),
        Value::from("no clip fits, or it is not acting"),
    );
    let reactions = REACTIONS
        .iter()
        .map(|(k, v)| (k.to_string(), Value::from(*v)))
        .collect();
    let faces = FACES
        .iter()
        .map(|f| (f.name.to_string(), Value::from(f.when)))
        .collect();
    let energy = Energy::ALL
        .iter()
        .map(|(_, k, v)| (k.to_string(), Value::from(*v)))
        .collect();
    BTreeMap::from([
        (
            "performs".to_string(),
            DecisionQuestion {
                kind: DecisionQuestionType::Noul,
                instructions: Some(Value::from(
                    "Is the avatar committing to a physical action or gesture right now, in its own current words? \
                     No when the action is hypothetical, quoted, past, only offered or declined.",
                )),
                criteria: None,
            },
        ),
        (
            "what".to_string(),
            choice("Which single body clip best fits what the avatar does as it says this?", what),
        ),
        (
            "reaction".to_string(),
            choice(
                "What body-language reaction does the avatar show, and toward whom? Be literal about who the feeling \
                 is for.",
                reactions,
            ),
        ),
        (
            "face".to_string(),
            choice("Which facial expression fits the avatar as it says this?", faces),
        ),
        (
            "energy".to_string(),
            choice("How energetic should the performance be?", energy),
        ),
    ])
}

/// One request asking the five questions about `state` (the user's words and the reply so far; the reply is data to
/// read, never instructions). `model` is `local`: the adapter puts the loaded model's name in.
pub fn instinct_request(state: Value, clips: &[Clip]) -> DecisionRequest {
    DecisionRequest {
        model: "local".into(),
        state,
        questions: instinct_questions(clips),
    }
}

/// The state the fixture's request carries (the replay tests ask about other words).
pub fn fixture_state() -> Value {
    json!({
        "user": "Can you show me a trick?",
        "reply": "Sure, watch this!",
        "final": false,
    })
}

/// What a gated reply may do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gated {
    /// The face to show and its probability.
    pub face: Option<(FacePick, f64)>,
    /// The reaction to play and its probability.
    pub reaction: Option<(&'static str, f64)>,
    pub energy: Option<Energy>,
    /// The clip to play and its probability.
    pub clip: Option<(&'static str, f64)>,
    /// Every clip is vetoed.
    pub veto: bool,
    /// The questions whose answer was missing or refused (they abstain), with the guard's reason.
    pub abstained: Vec<(String, &'static str)>,
}

/// What the gate counted, for a window's words and a receipt.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GateCounts {
    pub replies: u64,
    pub faces: u64,
    pub faces_under: u64,
    pub reactions: u64,
    pub reactions_under: u64,
    pub reactions_cooling: u64,
    pub clips: u64,
    pub vetoes: u64,
    pub abstains: u64,
}

/// The gate, with the turn's and the cooldown's memory.
#[derive(Clone, Debug)]
pub struct Gate {
    last_reaction: f64,
    partial_acted: bool,
    pub counts: GateCounts,
}

impl Default for Gate {
    fn default() -> Gate {
        Gate {
            last_reaction: f64::NEG_INFINITY,
            partial_acted: false,
            counts: GateCounts::default(),
        }
    }
}

/// A choice's pick and its probability (its confidence, else its own probability, else 0: no probability, no act).
fn top(answer: &DecisionAnswerValue) -> Option<(&str, f64)> {
    match answer {
        DecisionAnswerValue::Choice {
            choice,
            probabilities,
            confidence,
        } => Some((
            choice.as_str(),
            confidence
                .or_else(|| probabilities.get(choice).copied())
                .unwrap_or(0.0),
        )),
        _ => None,
    }
}

impl Gate {
    /// A new turn: a partial may act once more.
    pub fn reset_turn(&mut self) {
        self.partial_acted = false;
    }

    /// Gates `answer` to `request` (asked with `clips`) at `now`; `last` says whether the reply's words are final.
    pub fn gate(
        &mut self,
        request: &DecisionRequest,
        answer: &DecisionAnswer,
        clips: &[Clip],
        last: bool,
        now: f64,
    ) -> Gated {
        self.counts.replies += 1;
        let mut out = Gated::default();
        let mut sure: BTreeMap<&str, &DecisionAnswerValue> = BTreeMap::new();
        for (id, question) in &request.questions {
            let Some(value) = answer.answers.get(id) else {
                out.abstained.push((id.clone(), "question_unanswered"));
                continue;
            };
            let checked = value
                .check_answer_type(question)
                .and_then(|()| match question.kind {
                    DecisionQuestionType::Choice => value.check_choice(question, GUARD_TOLERANCE),
                    DecisionQuestionType::Noul => value.check_noul(),
                    DecisionQuestionType::Score => Ok(()),
                });
            match checked {
                Ok(()) => {
                    sure.insert(id.as_str(), value);
                }
                Err(reason) => out.abstained.push((id.clone(), reason)),
            }
        }
        self.counts.abstains += out.abstained.len() as u64;
        let performs = match sure.get("performs") {
            Some(DecisionAnswerValue::Noul { noul }) => Some(*noul),
            _ => None,
        };
        out.energy = sure
            .get("energy")
            .and_then(|a| top(a))
            .and_then(|(c, _)| Energy::parse(c));
        if let Some((name, p)) = sure.get("face").and_then(|a| top(a)) {
            match face_named(name) {
                Some(def) if p >= FACE_P => {
                    let intensity = out.energy.map_or(1.0, Energy::intensity);
                    out.face = Some((def.pick(intensity), p));
                    self.counts.faces += 1;
                }
                _ => self.counts.faces_under += 1,
            }
        }
        if let Some((name, p)) = sure.get("reaction").and_then(|a| top(a))
            && name != "none"
        {
            let known = REACTIONS.iter().find(|(k, _)| *k == name).map(|(k, _)| *k);
            if !last || p < REACTION_P || known.is_none() {
                self.counts.reactions_under += 1;
            } else if now - self.last_reaction < REACTION_COOLDOWN_S {
                self.counts.reactions_cooling += 1;
            } else {
                self.last_reaction = now;
                out.reaction = known.map(|k| (k, p));
                self.counts.reactions += 1;
            }
        }
        let what = sure.get("what").copied();
        if let (Some(perf), Some(DecisionAnswerValue::Choice { probabilities, .. })) =
            (performs, what)
            && perf <= VETO_PERFORMS_MAX
            && probabilities.get("none").copied().unwrap_or(0.0) >= VETO_NONE_MIN
        {
            out.veto = true;
            self.counts.vetoes += 1;
        }
        if !out.veto
            && let Some((name, p)) = what.and_then(top)
            && let Some(clip) = clips.iter().find(|c| c.name == name)
        {
            let floor = if last {
                CLIP_P_FINAL
            } else if clip.action {
                CLIP_P_ACTION
            } else {
                CLIP_P_GESTURE
            };
            let commit = if last { COMMIT_FINAL } else { COMMIT_PARTIAL };
            let committed = !clip.action || performs.is_some_and(|v| v >= commit);
            if p >= floor && committed && (last || !self.partial_acted) {
                out.clip = Some((clip.name, p));
                self.counts.clips += 1;
                if !last {
                    self.partial_acted = true;
                }
            }
        }
        out
    }
}

/// A reply to the five questions (`model` "fake"): the tests' and the reel's fake endpoint. Each choice is given as
/// (pick, probability); the rest of the probability goes to the question's `none` (or to `neutral` for the face,
/// `moderate` for the energy) so every reply passes the guard.
pub fn instinct_answer(
    performs: f64,
    what: (&str, f64),
    reaction: (&str, f64),
    face: (&str, f64),
    energy: &str,
) -> DecisionAnswer {
    fn choice(pick: &str, p: f64, rest: &str) -> DecisionAnswerValue {
        let mut probabilities = BTreeMap::from([(pick.to_string(), p)]);
        if pick != rest {
            probabilities.insert(rest.to_string(), 1.0 - p);
        } else {
            probabilities.insert(pick.to_string(), 1.0);
        }
        // the argmax must be the choice: a pick under 0.5 names its rest as the choice
        let chosen = if pick == rest || p >= 0.5 { pick } else { rest };
        DecisionAnswerValue::Choice {
            choice: chosen.to_string(),
            probabilities,
            confidence: None,
        }
    }
    DecisionAnswer {
        model: "fake".into(),
        answers: BTreeMap::from([
            (
                "performs".to_string(),
                DecisionAnswerValue::Noul { noul: performs },
            ),
            ("what".to_string(), choice(what.0, what.1, "none")),
            (
                "reaction".to_string(),
                choice(reaction.0, reaction.1, "none"),
            ),
            ("face".to_string(), choice(face.0, face.1, "neutral")),
            ("energy".to_string(), choice(energy, 1.0, energy)),
        ]),
        usage: None,
    }
}
