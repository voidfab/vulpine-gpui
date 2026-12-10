//! The decision model drives the VRM's face.
//!
//! - **The question** is one decision.v1 `choice`, id [`QUESTION`]: which expression the face should wear, its options
//!   the VRM emotion presets ([`Mood`]: neutral, happy, angry, sad, relaxed, surprised). `neutral` is the pack rule's
//!   no-match option, and it moves no preset.
//! - **The answer** passes decision.v1's whole reply guard first (`DecisionAnswer::check_reply`: complete, typed, the
//!   choice and every probability key among the options, each in `0..=1`, the sum 1 ± [`GUARD_TOLERANCE`], the argmax
//!   the choice); a refused reply moves nothing ([`PickError::Refused`]).
//! - **Probabilities become weights**: each emotion's preset is drawn at its probability, so a sure answer is a full
//!   face and an unsure one a faint blend; a probability under [`FLOOR`] is drawn at 0, so the runners-up do not muddy
//!   the face. A reply with no probabilities (the guard allows one) draws its choice at 1. Every emotion gets a pick,
//!   so the last answer's face eases out as the new one eases in; a pick holds until the next answer.
//! - **The driver is a trait** ([`ExpressionDriver`]): asked with a request, it answers or abstains (`None`: the face
//!   keeps what it has). [`FakeStream`] is the tests' and the showcase's (a scripted run of replies); the real one is
//!   the app's (a decision cascade client blocking on a runtime of its own), so it is asked off the frame thread. No
//!   model is loaded or asked here.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use serde_json::{json, Map, Value};

use super::wire::{
    DecisionAnswer, DecisionAnswerValue, DecisionQuestion, DecisionQuestionType, DecisionRequest,
};

use super::director::{FacePick, Family};
use super::instinct::FACE_P;
use super::picks::{Expression, Pick, PickError};

/// The question id the decision model answers.
pub const QUESTION: &str = "expression";
/// A probability under this is drawn at 0.
pub const FLOOR: f64 = 0.15;
/// The probability-sum tolerance of the choice guard (decision.v1: 0.02).
pub const GUARD_TOLERANCE: f64 = 0.02;

/// One option of the expression question: a VRM emotion preset, or neutral (the no-match option).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    Neutral,
    Happy,
    Angry,
    Sad,
    Relaxed,
    Surprised,
}

impl Mood {
    /// Every option, in the order the question lists them.
    pub const ALL: [Mood; 6] = [
        Mood::Neutral,
        Mood::Happy,
        Mood::Angry,
        Mood::Sad,
        Mood::Relaxed,
        Mood::Surprised,
    ];

    /// The option's key (the VRM 1.0 preset's name).
    pub fn word(self) -> &'static str {
        match self {
            Mood::Neutral => "neutral",
            Mood::Happy => "happy",
            Mood::Angry => "angry",
            Mood::Sad => "sad",
            Mood::Relaxed => "relaxed",
            Mood::Surprised => "surprised",
        }
    }

    /// The option a key names.
    pub fn parse(word: &str) -> Option<Mood> {
        Mood::ALL.into_iter().find(|m| m.word() == word)
    }

    /// The preset it draws (neutral draws none).
    pub fn expression(self) -> Option<Expression> {
        match self {
            Mood::Neutral => None,
            Mood::Happy => Some(Expression::Happy),
            Mood::Angry => Some(Expression::Angry),
            Mood::Sad => Some(Expression::Sad),
            Mood::Relaxed => Some(Expression::Relaxed),
            Mood::Surprised => Some(Expression::Surprised),
        }
    }

    /// The option as a director face: its preset alone (neutral: none, which lets the face on show go), in its family
    /// (surprise is alert and cuts through the dwell).
    pub fn face(self, intensity: f32) -> FacePick {
        let (mix, family): (&'static [(Expression, f32)], Family) = match self {
            Mood::Neutral => (&[], Family::Calm),
            Mood::Happy => (&[(Expression::Happy, 1.0)], Family::Warm),
            Mood::Angry => (&[(Expression::Angry, 1.0)], Family::Hot),
            Mood::Sad => (&[(Expression::Sad, 1.0)], Family::Down),
            Mood::Relaxed => (&[(Expression::Relaxed, 1.0)], Family::Calm),
            Mood::Surprised => (&[(Expression::Surprised, 1.0)], Family::Alert),
        };
        FacePick {
            name: self.word(),
            family,
            mix,
            intensity: intensity.clamp(0.0, 1.0),
        }
    }

    /// The criterion the model reads for the option.
    pub fn criterion(self) -> &'static str {
        match self {
            Mood::Neutral => "none of the others: a calm, attentive face",
            Mood::Happy => "glad, pleased, amused or warm",
            Mood::Angry => "annoyed, cross or indignant",
            Mood::Sad => "sorry, disappointed or sympathetic to bad news",
            Mood::Relaxed => "content and at ease",
            Mood::Surprised => "taken aback or astonished",
        }
    }
}

/// The expression question: a `choice` over [`Mood::ALL`], each option with its criterion.
pub fn expression_question() -> DecisionQuestion {
    let criteria: Map<String, Value> = Mood::ALL
        .into_iter()
        .map(|m| (m.word().to_string(), Value::from(m.criterion())))
        .collect();
    DecisionQuestion {
        kind: DecisionQuestionType::Choice,
        instructions: Some(json!({
            "question": "Which expression should the avatar's face wear while it says this?",
            "focus": "the feeling of the words to be spoken, not the listener's",
        })),
        criteria: Some(Value::Object(criteria)),
    }
}

/// One request asking the expression question about `state` (the assistant sends an object: the words to be spoken,
/// the turn's facts). `model` is `local`: the adapter puts the loaded model's name in.
pub fn expression_request(state: Value) -> DecisionRequest {
    DecisionRequest {
        model: "local".into(),
        state,
        questions: BTreeMap::from([(QUESTION.to_string(), expression_question())]),
    }
}

/// The weights a guarded expression answer draws, one per emotion preset (neutral draws none).
pub fn mood_weights(answer: &DecisionAnswerValue) -> Vec<(Expression, f32)> {
    let DecisionAnswerValue::Choice {
        choice,
        probabilities,
        ..
    } = answer
    else {
        return Vec::new();
    };
    Mood::ALL
        .into_iter()
        .filter_map(|m| {
            let p = if probabilities.is_empty() {
                if m.word() == choice {
                    1.0
                } else {
                    0.0
                }
            } else {
                probabilities.get(m.word()).copied().unwrap_or(0.0)
            };
            let w = if p < FLOOR { 0.0 } else { p.min(1.0) as f32 };
            m.expression().map(|e| (e, w))
        })
        .collect()
}

/// A reply to `request` as the face's picks, each held for `hold` (`None`: until the next answer): the whole reply
/// guard first, then one pick per emotion preset at its weight.
pub fn picks_from_answer(
    request: &DecisionRequest,
    answer: &DecisionAnswer,
    hold: Option<Duration>,
) -> Result<Vec<Pick>, PickError> {
    answer
        .check_reply(request, GUARD_TOLERANCE)
        .map_err(|(question, reason)| PickError::Refused { question, reason })?;
    let Some(value) = answer.answers.get(QUESTION) else {
        return Err(PickError::Refused {
            question: QUESTION.into(),
            reason: "question_unasked",
        });
    };
    Ok(mood_weights(value)
        .into_iter()
        .map(|(expression, weight)| Pick {
            expression,
            weight,
            hold,
        })
        .collect())
}

/// Whatever answers the expression question.
pub trait ExpressionDriver: Send {
    /// Asks `request`. Blocking: call it off the frame thread. `None` is an abstain (the face keeps what it has).
    fn ask(&mut self, request: &DecisionRequest) -> Option<DecisionAnswer>;
}

/// A reply to the expression question that chose `choice` with `probabilities` (`model` "fake").
pub fn expression_answer(choice: Mood, probabilities: &[(Mood, f64)]) -> DecisionAnswer {
    DecisionAnswer {
        model: "fake".into(),
        answers: BTreeMap::from([(
            QUESTION.to_string(),
            DecisionAnswerValue::Choice {
                choice: choice.word().into(),
                probabilities: probabilities
                    .iter()
                    .map(|(m, p)| (m.word().to_string(), *p))
                    .collect(),
                confidence: None,
            },
        )]),
        usage: None,
    }
}

/// A scripted run of replies, one per ask, in order; `None` once it runs out (or, looping, from the start again).
#[derive(Clone, Debug, Default)]
pub struct FakeStream {
    replies: VecDeque<Option<DecisionAnswer>>,
    looping: bool,
    /// How many times it was asked.
    pub asked: usize,
}

impl FakeStream {
    /// `replies` in order (`None` is an abstain).
    pub fn new(replies: impl IntoIterator<Item = Option<DecisionAnswer>>) -> FakeStream {
        FakeStream {
            replies: replies.into_iter().collect(),
            looping: false,
            asked: 0,
        }
    }

    /// The same, from the start again after the last.
    pub fn looping(mut self) -> FakeStream {
        self.looping = true;
        self
    }

    /// The showcase's run: happy, surprised, sad, angry, relaxed, then neutral, each as a model unsure in a
    /// different way, looping.
    pub fn demo() -> FakeStream {
        use Mood::*;
        let reply = |choice, rest: &[(Mood, f64)]| Some(expression_answer(choice, rest));
        FakeStream::new([
            reply(Happy, &[(Happy, 0.82), (Relaxed, 0.12), (Neutral, 0.06)]),
            reply(
                Surprised,
                &[(Surprised, 0.64), (Happy, 0.26), (Neutral, 0.10)],
            ),
            reply(Sad, &[(Sad, 0.71), (Neutral, 0.19), (Angry, 0.10)]),
            reply(Angry, &[(Angry, 0.77), (Sad, 0.16), (Neutral, 0.07)]),
            reply(Relaxed, &[(Relaxed, 0.58), (Happy, 0.30), (Neutral, 0.12)]),
            reply(Neutral, &[(Neutral, 0.90), (Relaxed, 0.10)]),
        ])
        .looping()
    }
}

impl ExpressionDriver for FakeStream {
    fn ask(&mut self, _request: &DecisionRequest) -> Option<DecisionAnswer> {
        self.asked += 1;
        let reply = self.replies.pop_front()?;
        if self.looping {
            self.replies.push_back(reply.clone());
        }
        reply
    }
}

/// Asks `driver` the expression question about `state` and turns its reply into picks held until the next answer:
/// `None` on an abstain, the guard's refusal as an error.
pub fn decide(
    driver: &mut dyn ExpressionDriver,
    state: Value,
) -> Option<Result<(DecisionAnswer, Vec<Pick>), PickError>> {
    let request = expression_request(state);
    let answer = driver.ask(&request)?;
    Some(picks_from_answer(&request, &answer, None).map(|picks| (answer, picks)))
}

/// A reply to the expression question as one director face: the whole reply guard first, then the choice acts only
/// at p >= [`FACE_P`] (its confidence, else its probability; a reply with no probabilities is sure), else `None` (the
/// face keeps what it has). The director then holds it through the dwell.
pub fn face_from_answer(
    request: &DecisionRequest,
    answer: &DecisionAnswer,
) -> Result<Option<(FacePick, f64)>, PickError> {
    answer
        .check_reply(request, GUARD_TOLERANCE)
        .map_err(|(question, reason)| PickError::Refused { question, reason })?;
    let Some(DecisionAnswerValue::Choice {
        choice,
        probabilities,
        confidence,
    }) = answer.answers.get(QUESTION)
    else {
        return Err(PickError::Refused {
            question: QUESTION.into(),
            reason: "question_unasked",
        });
    };
    let p = confidence
        .or_else(|| probabilities.get(choice).copied())
        .unwrap_or(if probabilities.is_empty() { 1.0 } else { 0.0 });
    Ok(Mood::parse(choice)
        .filter(|_| p >= FACE_P)
        .map(|m| (m.face(1.0), p)))
}
