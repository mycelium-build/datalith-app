//! `OpenAI`-compatible wire codecs
//!
//! - Decisions: [OpenAI Decisions API](https://developers.openai.com/api/docs/guides/decisions), LM Studio `/v1/decisions`
//! - Embeddings: `OpenAI` Embeddings API (`/v1/embeddings`)

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};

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

/// The request body for an `OpenAI`-compatible `/embeddings` call as a JSON string.
///
/// # Errors
///
/// Returns an error when the request cannot be serialized.
pub(super) fn embedding_request(
    model: &str,
    inputs: &[&str],
    dimensions: Option<usize>,
) -> Result<String> {
    serde_json::to_string(&EmbeddingRequest {
        model,
        input: inputs,
        dimensions,
    })
    .context("Failed to serialize the embedding request")
}

/// Read the dense embedding vectors out of an `OpenAI`-compatible `/embeddings` response,
/// re-sorted by `index` and validated for count, finiteness, and consistent dimensionality.
///
/// When `expected_dims` is smaller than the vector returned by the provider
/// each vector is truncated to `expected_dims` and L2-normalized client-side.
///
/// # Errors
///
/// Returns an error when the response does not match the shape, has the wrong item count,
/// contains empty or non-finite vectors, has inconsistent lengths within the batch,
/// or returns fewer dimensions than `expected_dims`.
pub(super) fn embedding_vectors(
    body: serde_json::Value,
    expected_len: usize,
    expected_dims: Option<usize>,
) -> Result<Vec<Vec<f32>>> {
    let mut response: EmbeddingResponse = serde_json::from_value(body)
        .context("The embedding response does not match the OpenAI shape")?;
    ensure!(
        response.data.len() == expected_len,
        "The embedding response returned {} vectors, expected {expected_len}",
        response.data.len()
    );
    response.data.sort_by_key(|item| item.index);
    let mut vectors = Vec::with_capacity(response.data.len());
    let mut raw_dims: Option<usize> = None;
    for (position, mut item) in response.data.into_iter().enumerate() {
        ensure!(
            item.index == position,
            "The embedding response has unexpected index {} at position {position}",
            item.index
        );
        ensure!(
            !item.embedding.is_empty(),
            "The embedding response returned an empty vector at index {position}"
        );
        if let Some(expected_raw) = raw_dims {
            ensure!(
                item.embedding.len() == expected_raw,
                "The embedding response returned {}-dimensional vector, expected {expected_raw}",
                item.embedding.len()
            );
        } else {
            raw_dims = Some(item.embedding.len());
        }
        ensure!(
            item.embedding.iter().all(|value| value.is_finite()),
            "The embedding response contains a non-finite value at index {position}"
        );
        if let Some(dims) = expected_dims {
            ensure!(
                item.embedding.len() >= dims,
                "The embedding response returned {}-dimensional vector, fewer than requested {dims}",
                item.embedding.len()
            );
            if item.embedding.len() > dims {
                truncate_and_normalize(&mut item.embedding, dims);
            }
        }
        vectors.push(item.embedding);
    }
    Ok(vectors)
}

fn truncate_and_normalize(embedding: &mut Vec<f32>, dims: usize) {
    embedding.truncate(dims);
    let norm = embedding
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    if norm > 0.0 && norm.is_finite() {
        for value in embedding.iter_mut() {
            *value /= norm;
        }
    }
}

#[derive(Serialize)]
struct EmbeddingRequest<'a> {
    model: &'a str,
    input: &'a [&'a str],
    #[serde(skip_serializing_if = "Option::is_none")]
    dimensions: Option<usize>,
}

#[derive(Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingItem>,
}

#[derive(Deserialize)]
struct EmbeddingItem {
    index: usize,
    embedding: Vec<f32>,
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

    #[test]
    fn the_embedding_request_omits_dimensions_when_auto_and_includes_when_set() {
        let auto = embedding_request("nomic", &["alpha", "beta"], None).unwrap();
        let auto_json: serde_json::Value = serde_json::from_str(&auto).unwrap();
        assert_eq!(auto_json["model"], "nomic");
        assert_eq!(auto_json["input"], serde_json::json!(["alpha", "beta"]));
        assert!(auto_json.get("dimensions").is_none());

        let fixed = embedding_request("nomic", &["alpha"], Some(512)).unwrap();
        let fixed_json: serde_json::Value = serde_json::from_str(&fixed).unwrap();
        assert_eq!(fixed_json["dimensions"], 512);
    }

    #[test]
    fn embedding_vectors_are_sorted_by_index_and_validated() {
        let vectors = embedding_vectors(
            serde_json::json!({
                "data": [
                    { "index": 1, "embedding": [0.3, 0.4] },
                    { "index": 0, "embedding": [0.1, 0.2] }
                ]
            }),
            2,
            Some(2),
        )
        .unwrap();
        assert_eq!(vectors, vec![vec![0.1_f32, 0.2], vec![0.3_f32, 0.4]]);

        // Wrong count
        assert!(
            embedding_vectors(
                serde_json::json!({ "data": [{ "index": 0, "embedding": [0.1] }] }),
                2,
                None
            )
            .is_err()
        );
        // Dimension mismatch
        assert!(
            embedding_vectors(
                serde_json::json!({
                    "data": [
                        { "index": 0, "embedding": [0.1, 0.2] },
                        { "index": 1, "embedding": [0.3] }
                    ]
                }),
                2,
                None
            )
            .is_err()
        );
        // Requested dimension mismatch
        assert!(
            embedding_vectors(
                serde_json::json!({ "data": [{ "index": 0, "embedding": [0.1, 0.2] }] }),
                1,
                Some(3)
            )
            .is_err()
        );
        // Empty vector
        assert!(
            embedding_vectors(
                serde_json::json!({ "data": [{ "index": 0, "embedding": [] }] }),
                1,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn embedding_vectors_truncate_and_normalize_when_provider_ignores_dimensions() {
        let vectors = embedding_vectors(
            serde_json::json!({
                "data": [{ "index": 0, "embedding": [3.0, 4.0, 10.0, 20.0] }]
            }),
            1,
            Some(2),
        )
        .unwrap();
        assert_eq!(vectors.len(), 1);
        assert_eq!(vectors[0].len(), 2);
        assert!((vectors[0][0] - 0.6_f32).abs() < 1e-6);
        assert!((vectors[0][1] - 0.8_f32).abs() < 1e-6);
    }
}
