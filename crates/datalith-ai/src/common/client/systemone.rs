//! System One client
//!
//! - [OpenRouter Decisions API](https://openrouter.ai/docs/guides/features/decisions)
//! - LM Studio `/v1/systemone`

use std::collections::BTreeMap;

use anyhow::{Context, Result};

use serde::{Deserialize, Serialize};

use crate::common::decision::Choice;
use crate::common::decision::Question;

/// The request body for one question.
///
/// # Errors
///
/// Returns an error when the request cannot be serialized.
pub(super) fn request(model: &str, question: &Question) -> Result<serde_json::Value> {
    serde_json::to_value(SystemOneRequest::build(model, question))
        .context("Failed to serialize the decision request")
}

/// Read the model's answer for the question `id` out of the response envelope.
///
/// # Errors
///
/// Returns an error when the body does not match the shape
/// or holds no answer for the question.
pub(super) fn choice(id: &str, body: serde_json::Value) -> Result<Choice> {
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
    criteria: BTreeMap<&'a str, &'a str>,
}

impl<'a> SystemOneRequest<'a> {
    fn build(model: &'a str, question: &'a Question) -> Self {
        let mut criteria = BTreeMap::new();
        for option in &question.options {
            criteria.insert(option.id.as_str(), option.description.as_str());
        }
        let mut questions = BTreeMap::new();
        questions.insert(
            question.id.as_str(),
            SystemOneQuestion {
                kind: "choice",
                instructions: question.instructions.as_str(),
                criteria,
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
    fn the_system_one_request_carries_state_and_criteria() {
        let request = request("test-model", &question()).unwrap();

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
    fn the_system_one_answer_is_read_as_a_choice() {
        let choice = choice(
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
        let missing = choice(
            "sort",
            serde_json::json!({
                "answers": {"other": {"choice": "stay"}}
            }),
        );

        assert!(missing.is_err());
    }
}
