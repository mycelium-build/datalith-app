//! `OpenAI`-compatible wire codecs
//!
//! - Decisions: [OpenAI Decisions API](https://developers.openai.com/api/docs/guides/decisions), LM Studio `/v1/decisions`

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use serde::{Deserialize, Serialize};

use crate::common::decision::Choice;
use crate::common::decision::Question;

/// The request body for one question as a JSON string.
///
/// # Errors
///
/// Returns an error when the request cannot be serialized.
pub(super) fn decision_request(model: &str, question: &Question) -> Result<String> {
    serde_json::to_string(&DecisionRequest::build(model, question))
        .context("Failed to serialize the decision request")
}

/// Read the model's answer for the question `id` out of the response envelope.
///
/// # Errors
///
/// Returns an error when the body does
/// not match the shape,
/// holds no answer for the question,
/// or the model refused the question.
pub(super) fn decision_choice(id: &str, body: serde_json::Value) -> Result<Choice> {
    let envelopes: DecisionResponse = serde_json::from_value(body)
        .context("The decision response does not match the OpenAI shape")?;
    let answer = envelopes
        .answers
        .into_iter()
        .find(|answer| answer.name.as_deref() == Some(id))
        .with_context(|| format!("The decision response has no answer for {id}"))?;
    if answer.kind.as_deref() == Some("refusal") || answer.refusal.is_some() {
        let reason = answer.refusal.as_deref().unwrap_or("no reason given");
        bail!("The decision model refused the question: {reason}");
    }
    Ok(Choice {
        selected: answer.choice,
        probabilities: answer.probabilities.map(Probabilities::into_map),
        confidence: answer.confidence,
    })
}

/// The `OpenAI` Decisions request:
/// `input` plus a questions array with `choices`.
#[derive(Serialize)]
struct DecisionRequest<'a> {
    model: &'a str,
    input: &'a str,
    questions: [DecisionQuestion<'a>; 1],
}

#[derive(Serialize)]
struct DecisionQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    name: &'a str,
    instructions: &'a str,
    choices: Vec<DecisionChoice<'a>>,
}

#[derive(Serialize)]
struct DecisionChoice<'a> {
    value: &'a str,
    description: &'a str,
}

impl<'a> DecisionRequest<'a> {
    fn build(model: &'a str, question: &'a Question) -> Self {
        Self {
            model,
            input: question.state.as_str(),
            questions: [DecisionQuestion {
                kind: "choice",
                name: question.id.as_str(),
                instructions: question.instructions.as_str(),
                choices: question
                    .options
                    .iter()
                    .map(|option| DecisionChoice {
                        value: option.id.as_str(),
                        description: option.description.as_str(),
                    })
                    .collect(),
            }],
        }
    }
}

#[derive(Deserialize)]
struct DecisionResponse {
    answers: Vec<DecisionAnswer>,
}

#[derive(Deserialize)]
struct DecisionAnswer {
    #[serde(rename = "type")]
    kind: Option<String>,
    name: Option<String>,
    choice: Option<String>,
    probabilities: Option<Probabilities>,
    confidence: Option<f64>,
    refusal: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Probabilities {
    /// `OpenAI` format
    List(Vec<Probability>),
    /// System One format
    Map(BTreeMap<String, f64>),
}

#[derive(Deserialize)]
struct Probability {
    value: String,
    probability: f64,
}

impl Probabilities {
    fn into_map(self) -> BTreeMap<String, f64> {
        match self {
            Self::List(list) => list
                .into_iter()
                .map(|entry| (entry.value, entry.probability))
                .collect(),
            Self::Map(map) => map,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::decision::ChoiceOption;

    fn question() -> Question {
        Question {
            id: "sort".to_string(),
            instructions: "pick a home for the note".to_string(),
            state: "the state text".to_string(),
            options: vec![
                ChoiceOption {
                    id: "stay".to_string(),
                    description: "keep it here".to_string(),
                },
                ChoiceOption {
                    id: "enter:projects".to_string(),
                    description: "move to projects".to_string(),
                },
            ],
        }
    }

    #[test]
    fn the_openai_request_carries_input_and_choices() {
        let raw = decision_request("test-model", &question()).unwrap();
        let request: serde_json::Value = serde_json::from_str(&raw).unwrap();

        assert_eq!(request["model"], "test-model");
        assert_eq!(request["input"], "the state text");
        assert_eq!(request["questions"][0]["type"], "choice");
        assert_eq!(request["questions"][0]["name"], "sort");
        assert_eq!(
            request["questions"][0]["instructions"],
            "pick a home for the note"
        );
        assert_eq!(request["questions"][0]["choices"][0]["value"], "stay");
        assert_eq!(
            request["questions"][0]["choices"][1]["description"],
            "move to projects"
        );
    }

    #[test]
    fn the_openai_answer_is_read_as_a_choice() {
        let one = decision_choice(
            "sort",
            serde_json::json!({
                "answers": [{
                    "type": "choice",
                    "name": "sort",
                    "choice": "stay",
                    "probabilities": [
                        {"value": "stay", "probability": 0.8},
                        {"value": "enter:projects", "probability": 0.2}
                    ],
                    "confidence": 0.7
                }]
            }),
        )
        .unwrap();

        assert_eq!(one.selected.as_deref(), Some("stay"));
        assert_eq!(one.probabilities.unwrap().get("stay"), Some(&0.8));
        assert_eq!(one.confidence, Some(0.7));
    }

    #[test]
    fn the_openai_refusal_is_an_error() {
        for answer in [
            serde_json::json!({"name": "sort", "refusal": "no option fits"}),
            serde_json::json!({"type": "refusal", "name": "sort"}),
        ] {
            let refusal = decision_choice("sort", serde_json::json!({ "answers": [answer] }));

            assert!(refusal.is_err());
        }
    }

    #[test]
    fn a_response_without_the_sort_answer_is_an_error() {
        let missing = decision_choice(
            "sort",
            serde_json::json!({
                "answers": [{"name": "other", "choice": "stay"}]
            }),
        );

        assert!(missing.is_err());
    }
}
