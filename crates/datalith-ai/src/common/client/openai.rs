//! `OpenAI` client
//!
//! - [OpenAI Decisions API](https://developers.openai.com/api/docs/guides/decisions)
//! - LM Studio `/v1/decisions`

use anyhow::{Context, Result, bail};

use serde::{Deserialize, Serialize};

use crate::common::decision::Choice;
use crate::common::decision::Question;

/// The request body for one question.
///
/// # Errors
///
/// Returns an error when the request cannot be serialized.
pub(super) fn request(model: &str, question: &Question) -> Result<serde_json::Value> {
    serde_json::to_value(OpenAiRequest::build(model, question))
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
pub(super) fn choice(id: &str, body: serde_json::Value) -> Result<Choice> {
    let envelopes: OpenAiResponse = serde_json::from_value(body)
        .context("The decision response does not match the OpenAI shape")?;
    let answer = envelopes
        .answers
        .iter()
        .find(|answer| answer.name.as_deref() == Some(id))
        .with_context(|| format!("The decision response has no answer for {id}"))?;
    if let Some(refusal) = &answer.refusal {
        bail!("The decision model refused the question: {refusal}");
    }
    Ok(Choice {
        selected: answer.choice.clone(),
        probabilities: answer.probabilities.clone(),
        confidence: answer.confidence,
    })
}

/// The `OpenAI` Decisions request:
/// `input` plus a questions array with `choices`.
#[derive(Serialize)]
struct OpenAiRequest<'a> {
    model: &'a str,
    input: &'a str,
    questions: [OpenAiQuestion<'a>; 1],
}

#[derive(Serialize)]
struct OpenAiQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    name: &'a str,
    instructions: &'a str,
    choices: Vec<OpenAiChoice<'a>>,
}

#[derive(Serialize)]
struct OpenAiChoice<'a> {
    value: &'a str,
    description: &'a str,
}

impl<'a> OpenAiRequest<'a> {
    fn build(model: &'a str, question: &'a Question) -> Self {
        Self {
            model,
            input: question.state.as_str(),
            questions: [OpenAiQuestion {
                kind: "choice",
                name: question.id.as_str(),
                instructions: question.instructions.as_str(),
                choices: question
                    .options
                    .iter()
                    .map(|option| OpenAiChoice {
                        value: option.id.as_str(),
                        description: option.description.as_str(),
                    })
                    .collect(),
            }],
        }
    }
}

#[derive(Deserialize)]
struct OpenAiResponse {
    answers: Vec<OpenAiAnswer>,
}

#[derive(Deserialize)]
struct OpenAiAnswer {
    name: Option<String>,
    choice: Option<String>,
    probabilities: Option<std::collections::BTreeMap<String, f64>>,
    confidence: Option<f64>,
    refusal: Option<String>,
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
        let request = request("test-model", &question()).unwrap();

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
        let one = choice(
            "sort",
            serde_json::json!({
                "answers": [{"name": "sort", "choice": "stay"}]
            }),
        )
        .unwrap();

        assert_eq!(one.selected.as_deref(), Some("stay"));
        assert_eq!(one.confidence, None);
    }

    #[test]
    fn the_openai_refusal_is_an_error() {
        let refusal = choice(
            "sort",
            serde_json::json!({
                "answers": [{"name": "sort", "refusal": "no option fits"}]
            }),
        );

        assert!(refusal.is_err());
    }

    #[test]
    fn a_response_without_the_sort_answer_is_an_error() {
        let missing = choice(
            "sort",
            serde_json::json!({
                "answers": [{"name": "other", "choice": "stay"}]
            }),
        );

        assert!(missing.is_err());
    }
}
