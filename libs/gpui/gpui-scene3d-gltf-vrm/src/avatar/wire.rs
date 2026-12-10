//! The typed-decision wire the avatar's questions speak: one request with the `state` the questions are about and a map
//! of typed questions (`noul`, `choice`, `score`), one answer with a typed value per question, and the reply guard a
//! scene runs before an answer moves the face.
//!
//! The shapes are the decision.v1 contract's, held by the library itself so it links no app's protocol crate: an app
//! that asks a real model converts at its edge (whose tests hold these types and their guard to the app's own byte for
//! byte over the contract's golden fixtures).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One request: the `state` the questions are about (a string or an object of named fields the instructions may
/// cite) and the typed questions by id.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionRequest {
    pub model: String,
    /// A string, or an object of named fields the instructions may cite.
    pub state: Value,
    pub questions: BTreeMap<String, DecisionQuestion>,
}

/// `noul` (a 0..1 read of one proposition), `choice` (one of the criteria keys), `score` (a position on an ordered
/// legend).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DecisionQuestionType {
    Noul,
    Choice,
    Score,
}

/// One typed question.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionQuestion {
    #[serde(rename = "type")]
    pub kind: DecisionQuestionType,
    /// A sentence, or an object (`{question, focus}`); optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<Value>,
    /// `choice`: a map of option to description (a description may be null); `score`: the ordered legend as an array
    /// of strings; `noul`: absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criteria: Option<Value>,
}

/// One answer: the model that answered and one typed value per question.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionAnswer {
    pub model: String,
    pub answers: BTreeMap<String, DecisionAnswerValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<DecisionUsage>,
}

/// One answer, tagged by the question's type. `confidence` is the reply's own top probability where the server sends
/// one; the guard reads the probabilities instead.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum DecisionAnswerValue {
    Noul {
        noul: f64,
    },
    Choice {
        choice: String,
        probabilities: BTreeMap<String, f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
    },
    Score {
        score: f64,
        legend: BTreeMap<String, String>,
        probabilities: BTreeMap<String, f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<f64>,
    },
}

/// The tokens an answer cost, where the server says.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct DecisionUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl DecisionAnswer {
    /// Every question asked has an answer and every answer was asked for. `Err((question id, reason))` names the
    /// first gap in id order.
    pub fn check_complete_reply(
        &self,
        request: &DecisionRequest,
    ) -> Result<(), (String, &'static str)> {
        if let Some(id) = request
            .questions
            .keys()
            .find(|id| !self.answers.contains_key(*id))
        {
            return Err((id.clone(), "question_unanswered"));
        }
        if let Some(id) = self
            .answers
            .keys()
            .find(|id| !request.questions.contains_key(*id))
        {
            return Err((id.clone(), "answer_for_unasked_question"));
        }
        Ok(())
    }

    /// The whole reply guard: complete, each answer typed as its question, then the per-type check
    /// ([`DecisionAnswerValue::check_choice`], [`DecisionAnswerValue::check_noul`]; a score has only its type
    /// checked). A refused question is an abstain for it.
    pub fn check_reply(
        &self,
        request: &DecisionRequest,
        tolerance: f64,
    ) -> Result<(), (String, &'static str)> {
        self.check_complete_reply(request)?;
        for (id, question) in &request.questions {
            let answer = &self.answers[id];
            answer
                .check_answer_type(question)
                .and_then(|()| match question.kind {
                    DecisionQuestionType::Choice => answer.check_choice(question, tolerance),
                    DecisionQuestionType::Noul => answer.check_noul(),
                    DecisionQuestionType::Score => Ok(()),
                })
                .map_err(|reason| (id.clone(), reason))?;
        }
        Ok(())
    }
}

impl DecisionAnswerValue {
    /// The question type this answer claims to answer.
    pub fn kind(&self) -> DecisionQuestionType {
        match self {
            DecisionAnswerValue::Noul { .. } => DecisionQuestionType::Noul,
            DecisionAnswerValue::Choice { .. } => DecisionQuestionType::Choice,
            DecisionAnswerValue::Score { .. } => DecisionQuestionType::Score,
        }
    }

    /// The answer echoes its question's type.
    pub fn check_answer_type(&self, question: &DecisionQuestion) -> Result<(), &'static str> {
        if self.kind() == question.kind {
            Ok(())
        } else {
            Err("answer_type_mismatch")
        }
    }

    /// A noul is a probability: in [0, 1], never NaN.
    pub fn check_noul(&self) -> Result<(), &'static str> {
        let DecisionAnswerValue::Noul { noul } = self else {
            return Err("answer_is_not_a_noul");
        };
        if (0.0..=1.0).contains(noul) {
            Ok(())
        } else {
            Err("noul_out_of_range")
        }
    }

    /// The reply-membership guard for a `choice` answer against the question it answers: the choice is one of the
    /// criteria, every probability key is too, each lies in [0, 1], they sum to 1 ± `tolerance`, and the argmax is the
    /// choice. `Ok(())`, or the reason the reply is refused.
    pub fn check_choice(
        &self,
        question: &DecisionQuestion,
        tolerance: f64,
    ) -> Result<(), &'static str> {
        let DecisionAnswerValue::Choice {
            choice,
            probabilities,
            ..
        } = self
        else {
            return Err("answer_is_not_a_choice");
        };
        let Some(options) = question.criteria.as_ref().and_then(Value::as_object) else {
            return Err("question_has_no_criteria");
        };
        if !options.contains_key(choice) {
            return Err("choice_not_in_criteria");
        }
        if probabilities.is_empty() {
            return Ok(());
        }
        let mut total = 0.0;
        let mut best: Option<(&String, f64)> = None;
        for (key, p) in probabilities {
            if !options.contains_key(key) {
                return Err("probability_key_not_in_criteria");
            }
            if !(0.0..=1.0).contains(p) || p.is_nan() {
                return Err("probability_out_of_range");
            }
            total += p;
            if best.is_none_or(|(_, top)| *p > top) {
                best = Some((key, *p));
            }
        }
        if (total - 1.0).abs() > choice_sum_tolerance(tolerance, probabilities.len()) {
            return Err("probabilities_do_not_sum");
        }
        match best {
            Some((_, top)) if probabilities.get(choice).copied() == Some(top) => Ok(()),
            _ => Err("argmax_is_not_choice"),
        }
    }

    /// The margin between the best and the second probability of a `choice` (a lone option's margin is its
    /// probability); `None` for another type or no probabilities.
    pub fn margin(&self) -> Option<f64> {
        let DecisionAnswerValue::Choice { probabilities, .. } = self else {
            return None;
        };
        let mut ranked: Vec<f64> = probabilities.values().copied().collect();
        ranked.sort_by(|a, b| b.total_cmp(a));
        match ranked.as_slice() {
            [] => None,
            [top] => Some(*top),
            [top, second, ..] => Some(top - second),
        }
    }
}

/// The probability-sum tolerance of a choice with `n` probabilities: the floor, or 0.005 per option.
fn choice_sum_tolerance(floor: f64, n_probabilities: usize) -> f64 {
    floor.max(n_probabilities as f64 * 0.005 + 1e-9)
}

#[cfg(test)]
mod sum_tolerance_tests {
    use super::*;

    fn choice(
        options: &[&str],
        probabilities: &[(&str, f64)],
        choice: &str,
    ) -> (DecisionQuestion, DecisionAnswerValue) {
        let criteria: serde_json::Map<String, Value> = options
            .iter()
            .map(|o| ((*o).to_owned(), Value::Null))
            .collect();
        let question = DecisionQuestion {
            kind: DecisionQuestionType::Choice,
            instructions: None,
            criteria: Some(Value::Object(criteria)),
        };
        let answer = DecisionAnswerValue::Choice {
            choice: choice.to_owned(),
            probabilities: probabilities
                .iter()
                .map(|(k, p)| ((*k).to_owned(), *p))
                .collect(),
            confidence: None,
        };
        (question, answer)
    }

    #[test]
    fn the_tolerance_scales_with_the_option_count() {
        assert_eq!(choice_sum_tolerance(0.02, 2), 0.02);
        assert!((choice_sum_tolerance(0.02, 20) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn an_honest_twenty_option_pick_rounded_to_two_places_is_admitted() {
        // Sum 1.067: each value rounded to 2 dp; refused by the old flat 0.02, admitted by the option-scaled tolerance.
        let options: Vec<String> = (0..20).map(|i| format!("option-{i}")).collect();
        let refs: Vec<&str> = options.iter().map(String::as_str).collect();
        let mut probabilities = vec![("option-0", 0.06)];
        probabilities.extend(refs[1..].iter().map(|o| (*o, 0.053)));
        let (question, answer) = choice(&refs, &probabilities, "option-0");
        assert_eq!(answer.check_choice(&question, 0.02), Ok(()));
    }

    #[test]
    fn a_clearly_wrong_sum_is_still_refused_and_two_options_keep_the_floor() {
        let (question, answer) = choice(&["A", "B"], &[("A", 0.6), ("B", 0.43)], "A");
        assert_eq!(
            answer.check_choice(&question, 0.02),
            Err("probabilities_do_not_sum")
        );
        let options: Vec<String> = (0..20).map(|i| format!("option-{i}")).collect();
        let refs: Vec<&str> = options.iter().map(String::as_str).collect();
        let mut probabilities = vec![("option-0", 0.3)];
        probabilities.extend(refs[1..].iter().map(|o| (*o, 0.05)));
        let (question, answer) = choice(&refs, &probabilities, "option-0");
        assert_eq!(
            answer.check_choice(&question, 0.02),
            Err("probabilities_do_not_sum")
        );
    }
}
