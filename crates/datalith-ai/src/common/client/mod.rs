//! AI HTTP client: shared transport plus per-provider wire codecs.
//!
//! [`AiClient`] owns the HTTP transport (`post_json`)
//! and implements capability traits such as
//! - [`DecisionModel`]
//! - [`EmbeddingModel`]

mod openai;
mod systemone;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Error, Result, bail, ensure};
use datalith_vault::vectors::RejectedInput;

use crate::common::config::{ApiKind, ResolvedModel};
use crate::common::decision::{Choice, DecisionModel, Question};
use crate::common::embedding::EmbeddingModel;

/// How long any single decision-model call may take.
pub const DECISION_TIMEOUT: Duration = Duration::from_secs(30);

/// How long any single embedding-model batch call may take.
pub const EMBEDDING_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum number of text inputs sent in a single `/embeddings` request.
const MAX_EMBED_BATCH_SIZE: usize = 32;

const RETRY_DELAYS_SECS: [u64; 5] = [1, 2, 4, 8, 16];

/// Endpoint path for `OpenAI`-compatible embedding requests.
const EMBEDDING_PATH: &str = "/embeddings";

/// Endpoint path for decision requests on each provider API shape.
const fn decision_path(kind: ApiKind) -> &'static str {
    match kind {
        ApiKind::SystemOne => "/systemone",
        ApiKind::OpenAi => "/decisions",
    }
}

/// Capability-agnostic HTTP client for one resolved model and provider.
pub struct AiClient {
    kind: ApiKind,
    agent: ureq::Agent,
    base_url: String,
    model: String,
    api_key: Option<String>,
}

impl AiClient {
    /// Build a client for a resolved model and provider, loading its keychain API key.
    ///
    /// # Errors
    ///
    /// Returns an error when the keychain fails.
    pub fn new(model: &ResolvedModel, timeout: Duration) -> Result<Self> {
        let agent = ureq::Agent::new_with_config(
            ureq::config::Config::builder()
                .timeout_global(Some(timeout))
                .build(),
        );
        Ok(Self {
            kind: model.provider.kind,
            agent,
            base_url: model.provider.base_url.trim_end_matches('/').to_string(),
            model: model.model_id.clone(),
            api_key: model.provider_key()?,
        })
    }

    /// The serialized decision request body, preserving exact option order in `criteria` / `choices`.
    ///
    /// # Errors
    ///
    /// Returns an error when the request cannot be serialized.
    pub fn decision_request_body(&self, question: &Question) -> Result<String> {
        match self.kind {
            ApiKind::SystemOne => systemone::decision_request(&self.model, question),
            ApiKind::OpenAi => openai::decision_request(&self.model, question),
        }
    }

    pub(crate) fn embed_batch_with_retries(
        &self,
        inputs: &[&str],
        dimensions: Option<usize>,
        cancel: &AtomicBool,
    ) -> Result<Vec<Vec<f32>>> {
        let mut vectors = Vec::with_capacity(inputs.len());
        for request in inputs.chunks(MAX_EMBED_BATCH_SIZE) {
            let mut delays = RETRY_DELAYS_SECS.into_iter().map(Duration::from_secs);
            vectors.extend(loop {
                ensure!(!cancel.load(Ordering::Relaxed), "Embedding cancelled");
                let result = self.embed_batch(request, dimensions);
                if !result.as_ref().is_err_and(should_retry) {
                    break result?;
                }
                let Some(delay) = delays.next() else {
                    break result?;
                };
                let start = Instant::now();
                while start.elapsed() < delay && !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
        }
        Ok(vectors)
    }

    /// Send a JSON `POST` request to `path` under the provider's base URL and parse the JSON body.
    fn post_json(&self, path: &str, body: String) -> Result<serde_json::Value> {
        let endpoint = format!("{}{path}", self.base_url);
        let mut call = self
            .agent
            .post(&endpoint)
            .header("Content-Type", "application/json");
        if let Some(key) = &self.api_key {
            call = call.header("Authorization", format!("Bearer {key}"));
        }
        let mut response = call
            .send(body)
            .with_context(|| format!("AI endpoint {endpoint} failed"))?;
        ensure!(
            response.status().is_success(),
            "AI endpoint {endpoint} answered {} {}",
            response.status(),
            response.status().canonical_reason().unwrap_or_default()
        );
        response
            .body_mut()
            .read_json::<serde_json::Value>()
            .with_context(|| format!("AI endpoint {endpoint} returned unreadable JSON"))
    }

    /// Read the answer of `question` out of a decision response envelope.
    fn decision_choice(&self, question: &Question, body: serde_json::Value) -> Result<Choice> {
        match self.kind {
            ApiKind::SystemOne => systemone::decision_choice(&question.id, body),
            ApiKind::OpenAi => openai::decision_choice(&question.id, body),
        }
    }
}

impl DecisionModel for AiClient {
    fn choose(&self, question: &Question) -> Result<Choice> {
        let body = self.decision_request_body(question)?;
        let response = self.post_json(decision_path(self.kind), body)?;
        self.decision_choice(question, response)
    }
}

impl EmbeddingModel for AiClient {
    fn embed_batch(&self, inputs: &[&str], dimensions: Option<usize>) -> Result<Vec<Vec<f32>>> {
        if self.kind != ApiKind::OpenAi {
            bail!(
                "Provider API kind {:?} does not support embeddings; use an OpenAI-compatible provider",
                self.kind
            );
        }
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let mut all_vectors = Vec::with_capacity(inputs.len());
        let mut expected_dims = dimensions;
        for chunk in inputs.chunks(MAX_EMBED_BATCH_SIZE) {
            let body = openai::embedding_request(&self.model, chunk, dimensions)?;
            let response = self.post_json(EMBEDDING_PATH, body).map_err(|error| {
                match error.downcast_ref() {
                    Some(ureq::Error::StatusCode(400 | 413 | 422)) => error.context(RejectedInput),
                    _ => error,
                }
            })?;
            let vectors = openai::embedding_vectors(response, chunk.len(), expected_dims)?;
            if expected_dims.is_none()
                && let Some(first) = vectors.first()
            {
                expected_dims = Some(first.len());
            }
            all_vectors.extend(vectors);
        }
        Ok(all_vectors)
    }
}

fn should_retry(error: &Error) -> bool {
    match error.downcast_ref() {
        Some(ureq::Error::StatusCode(code)) => matches!(code, 408 | 429 | 500..=599),
        Some(ureq::Error::Io(error)) => error.kind() != std::io::ErrorKind::ConnectionRefused,
        // ureq reports a timeout while it reads the body as `Other`.
        Some(ureq::Error::Json(error)) => error
            .io_error_kind()
            .is_some_and(|kind| kind != std::io::ErrorKind::Other),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
