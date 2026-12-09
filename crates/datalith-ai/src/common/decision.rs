//! Decision contract:
//! a typed question over enumerated options, answered by a decision model.
//!
//! This is the feature-agnostic layer every AI feature that asks a decision model speaks:
//! - the question type,
//! - the answer type,
//! - and the interface that connects them.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::Serialize;

/// One answer the model may pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    /// The option id, meaningful to the caller: the sorter uses `stay` and `enter:<folder name>`.
    pub id: String,
    /// A short text telling the model what the answer means.
    pub description: String,
}

/// One question a feature poses to a decision model,
/// in the neutral form both API serializers translate from.
#[derive(Clone, Debug)]
pub struct Question {
    /// Question id, matched against the answer in the response, one feature names one id.
    pub id: String,
    /// The instruction line sent with the question.
    pub instructions: String,
    /// The evidence the model decides over, as plain text.
    pub state: String,
    /// Every legal answer, as the caller enumerated them.
    pub options: Vec<ChoiceOption>,
}

/// The model's answer over the enumerated options.
///
/// `probabilities` and `confidence` are optional in API schemas.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Choice {
    /// The selected option id, as the caller enumerated it.
    pub selected: Option<String>,
    /// Probability for every offered option, when the provider returns them.
    pub probabilities: Option<BTreeMap<String, f64>>,
    /// The provider's calibrated confidence in its selection, when it gives one.
    pub confidence: Option<f64>,
}

/// A source of decisions: a decision-model endpoint, or a script in tests.
pub trait DecisionModel {
    /// Answer one question.
    ///
    /// # Errors
    ///
    /// Returns an error when the answer cannot be obtained or read (network, endpoint, schema).
    /// A low-scoring answer is not an error, it reaches the caller,
    /// which decides what an unusable answer means.
    fn choose(&self, question: &Question) -> Result<Choice>;
}
