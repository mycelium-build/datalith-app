//! Model clients: the shared HTTP plumbing, plus one file per API shape.
//!
//! [`RemoteModel`] owns the endpoint call, the request and response serialization of each API shape.
//! The contract these wire shapes implement lives one level up in.

mod openai;
mod systemone;

use std::time::Duration;

use anyhow::{Context, Result, ensure};

use crate::common::config::{AiConfig, ApiKind};
use crate::common::decision::{Choice, DecisionModel, Question};

/// A decision-model endpoint reached over either API shape.
pub struct RemoteModel {
    kind: ApiKind,
    agent: ureq::Agent,
    endpoint: String,
    model: String,
    api_key: Option<String>,
}

impl RemoteModel {
    /// Build the client for the merged configuration.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration names no endpoint or model.
    pub fn new(config: &AiConfig, timeout: Duration) -> Result<Self> {
        config.ensure_provider()?;
        let agent = ureq::Agent::new_with_config(
            ureq::config::Config::builder()
                .timeout_global(Some(timeout))
                .build(),
        );
        Ok(Self {
            kind: config.kind,
            agent,
            endpoint: config.endpoint.clone(),
            model: config.model.clone(),
            api_key: config.api_key(),
        })
    }

    /// The request body as JSON, in the configured shape.
    #[must_use]
    pub fn request_json(&self, question: &Question) -> serde_json::Value {
        match self.kind {
            ApiKind::SystemOne => systemone::request(&self.model, question),
            ApiKind::OpenAi => openai::request(&self.model, question),
        }
    }

    /// Read the answer of `question` out of the response envelope.
    fn choice_from(&self, question: &Question, body: &serde_json::Value) -> Result<Choice> {
        match self.kind {
            ApiKind::SystemOne => systemone::choice(&question.id, body),
            ApiKind::OpenAi => openai::choice(&question.id, body),
        }
    }
}

impl DecisionModel for RemoteModel {
    fn choose(&self, question: &Question) -> Result<Choice> {
        let request = self.request_json(question);
        let mut call = self.agent.post(&self.endpoint);
        if let Some(key) = &self.api_key {
            call = call.header("Authorization", format!("Bearer {key}"));
        }
        let mut response = call
            .send_json(request)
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
        self.choice_from(question, &body)
    }
}
