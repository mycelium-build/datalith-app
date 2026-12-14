//! System One client
//!
//! - [OpenRouter Decisions API](https://openrouter.ai/docs/guides/features/decisions)
//! - LM Studio `/v1/systemone`

use std::collections::BTreeMap;

use anyhow::{Context, Result};

use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};

use crate::common::decision::{Choice, ChoiceOption, Question};

/// The request body for one question as a JSON string, preserving exact `criteria` option order.
///
/// # Errors
///
/// Returns an error when the request cannot be serialized.
pub(super) fn decision_request(model: &str, question: &Question) -> Result<String> {
    serde_json::to_string(&SystemOneRequest::build(model, question))
        .context("Failed to serialize the decision request")
}

/// Read the model's answer for the question `id` out of the response envelope.
///
/// # Errors
///
/// Returns an error when the body does not match the shape
/// or holds no answer for the question.
pub(super) fn decision_choice(id: &str, body: serde_json::Value) -> Result<Choice> {
    let envelopes: SystemOneResponse = serde_json::from_value(body)
        .context("The decision response does not match the System One shape")?;
    let answer = envelopes
        .answers
        .get(id)
        .with_context(|| format!("The decision response has no answer for {id}"))?;
    Ok(Choice {
        selected: answer.choice.clone(),
        probabilities: answer.probabilities.clone(),
        confidence: answer.confidence,
    })
}

/// Serializes `ChoiceOption`s as a JSON object while preserving their exact slice order.
struct OrderedCriteria<'a>(&'a [ChoiceOption]);

impl Serialize for OrderedCriteria<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for option in self.0 {
            map.serialize_entry(option.id.as_str(), option.description.as_str())?;
        }
        map.end()
    }
}

/// The System One request: `state`, `questions` keyed by id, `criteria` maps.
#[derive(Serialize)]
struct SystemOneRequest<'a> {
    model: &'a str,
    state: &'a str,
    questions: BTreeMap<&'a str, SystemOneQuestion<'a>>,
}

#[derive(Serialize)]
struct SystemOneQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    instructions: &'a str,
    criteria: OrderedCriteria<'a>,
}

impl<'a> SystemOneRequest<'a> {
    fn build(model: &'a str, question: &'a Question) -> Self {
        let mut questions = BTreeMap::new();
        questions.insert(
            question.id.as_str(),
            SystemOneQuestion {
                kind: "choice",
                instructions: question.instructions.as_str(),
                criteria: OrderedCriteria(&question.options),
            },
        );
        Self {
            model,
            state: question.state.as_str(),
            questions,
        }
    }
}

#[derive(Deserialize)]
struct SystemOneResponse {
    answers: BTreeMap<String, SystemOneAnswer>,
}

#[derive(Deserialize)]
struct SystemOneAnswer {
    choice: Option<String>,
    probabilities: Option<BTreeMap<String, f64>>,
    confidence: Option<f64>,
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
                    id: "enter:projects".to_string(),
                    description: "move to projects".to_string(),
                },
                ChoiceOption {
                    id: "stay".to_string(),
                    description: "keep it here".to_string(),
                },
                ChoiceOption {
                    id: "enter:alpha".to_string(),
                    description: "move to alpha".to_string(),
                },
            ],
        }
    }

    #[test]
    fn the_system_one_request_carries_state_and_criteria() {
        let raw = decision_request("test-model", &question()).unwrap();
        let request: serde_json::Value = serde_json::from_str(&raw).unwrap();

        assert_eq!(request["model"], "test-model");
        assert_eq!(request["state"], "the state text");
        assert_eq!(request["questions"]["sort"]["type"], "choice");
        assert_eq!(
            request["questions"]["sort"]["instructions"],
            "pick a home for the note"
        );
        assert_eq!(
            request["questions"]["sort"]["criteria"]["stay"],
            "keep it here"
        );
        assert_eq!(
            request["questions"]["sort"]["criteria"]["enter:projects"],
            "move to projects"
        );
    }

    #[test]
    fn the_system_one_wire_body_preserves_option_order() {
        let body = decision_request("test-model", &question()).unwrap();
        let projects = body.find("\"enter:projects\"").unwrap();
        let stay = body.find("\"stay\"").unwrap();
        let alpha = body.find("\"enter:alpha\"").unwrap();

        assert!(projects < stay && stay < alpha, "{body}");
    }

    #[test]
    fn the_system_one_answer_is_read_as_a_choice() {
        let choice = decision_choice(
            "sort",
            serde_json::json!({
                "answers": {
                    "sort": {
                        "choice": "enter:projects",
                        "probabilities": {"stay": 0.2, "enter:projects": 0.8},
                        "confidence": 0.8
                    }
                }
            }),
        )
        .unwrap();

        assert_eq!(choice.selected.as_deref(), Some("enter:projects"));
        assert_eq!(choice.confidence, Some(0.8));
        assert_eq!(
            choice
                .probabilities
                .as_ref()
                .and_then(|map| map.get("stay")),
            Some(&0.2)
        );
    }

    #[test]
    fn a_response_without_the_sort_answer_is_an_error() {
        let missing = decision_choice(
            "sort",
            serde_json::json!({
                "answers": {"other": {"choice": "stay"}}
            }),
        );

        assert!(missing.is_err());
    }
}
