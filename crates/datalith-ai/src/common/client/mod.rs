//! Model clients: the shared HTTP plumbing, plus one file per API shape.
//!
//! [`RemoteModel`] owns the endpoint call, the request and response serialization of each API shape.
//! The contract these wire shapes implement lives one level up in.

mod openai;
mod systemone;

use std::time::Duration;

use anyhow::{Context, Result, ensure};

use crate::common::config::{AiConfig, ApiKind, Provider};
use crate::common::decision::{Choice, DecisionModel, Question};

/// How long any single decision-model call may take.
pub const DECISION_TIMEOUT: Duration = Duration::from_secs(30);

/// The decisions endpoint of a provider:
/// the base URL plus the path its API shape defines.
/// The base URL carries everything up to the version segment,
/// so no per-provider path logic exists anywhere else.
fn decision_url(provider: &Provider) -> String {
    let base = provider.base_url.trim_end_matches('/');
    match provider.kind {
        ApiKind::SystemOne => format!("{base}/systemone"),
        ApiKind::OpenAi => format!("{base}/decisions"),
    }
}

/// A decision-model endpoint reached over either API shape.
pub struct RemoteModel {
    kind: ApiKind,
    agent: ureq::Agent,
    endpoint: String,
    model: String,
    api_key: Option<String>,
}

impl RemoteModel {
    /// Build the client for the resolved configuration:
    /// the provider's inferred endpoint, the model's id, the provider's keychain key.
    ///
    /// # Errors
    ///
    /// Returns an error when the keychain fails.
    pub fn new(config: &AiConfig, timeout: Duration) -> Result<Self> {
        let agent = ureq::Agent::new_with_config(
            ureq::config::Config::builder()
                .timeout_global(Some(timeout))
                .build(),
        );
        Ok(Self {
            kind: config.provider.kind,
            agent,
            endpoint: decision_url(&config.provider),
            model: config.model_id.clone(),
            api_key: config.provider_key()?,
        })
    }

    /// The request body as a JSON string, preserving exact option order in `criteria` / `choices`.
    ///
    /// # Errors
    ///
    /// Returns an error when the request cannot be serialized.
    pub fn request_body(&self, question: &Question) -> Result<String> {
        match self.kind {
            ApiKind::SystemOne => systemone::request(&self.model, question),
            ApiKind::OpenAi => openai::request(&self.model, question),
        }
    }

    /// Read the answer of `question` out of the response envelope.
    fn choice_from(&self, question: &Question, body: serde_json::Value) -> Result<Choice> {
        match self.kind {
            ApiKind::SystemOne => systemone::choice(&question.id, body),
            ApiKind::OpenAi => openai::choice(&question.id, body),
        }
    }
}

impl DecisionModel for RemoteModel {
    fn choose(&self, question: &Question) -> Result<Choice> {
        let body = self.request_body(question)?;
        let mut call = self
            .agent
            .post(&self.endpoint)
            .header("Content-Type", "application/json");
        if let Some(key) = &self.api_key {
            call = call.header("Authorization", format!("Bearer {key}"));
        }
        let mut response = call
            .send(body)
            .with_context(|| format!("Decision endpoint {} failed", self.endpoint))?;
        ensure!(
            response.status().is_success(),
            "Decision endpoint {} answered {} {}",
            self.endpoint,
            response.status(),
            response.status().canonical_reason().unwrap_or_default()
        );
        let body = response
            .body_mut()
            .read_json::<serde_json::Value>()
            .context("The decision endpoint returned unreadable JSON")?;
        self.choice_from(question, body)
    }
}
