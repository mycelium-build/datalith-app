//! Embedding contract:
//! turning text inputs into dense float vectors, answered by an embedding model.
//!
//! This is the feature-agnostic layer every AI feature that embeds text speaks:
//! - the interface connecting features to embedding endpoints.

use anyhow::{Context, Result};

/// A source of dense text embeddings: an embedding-model endpoint, or a fake in tests.
pub trait EmbeddingModel {
    /// Embed a batch of inputs in order, optionally requesting `dimensions`
    /// (`None` uses the model's default output dimensionality).
    ///
    /// # Errors
    ///
    /// Returns an error when the embeddings cannot be obtained or read
    /// (network, endpoint, schema, dimension mismatch, or non-finite values).
    fn embed_batch(&self, inputs: &[&str], dimensions: Option<usize>) -> Result<Vec<Vec<f32>>>;

    /// Embed a single text input, optionally requesting `dimensions`.
    ///
    /// # Errors
    ///
    /// Returns an error when [`Self::embed_batch`] fails or returns no vector.
    fn embed(&self, input: &str, dimensions: Option<usize>) -> Result<Vec<f32>> {
        self.embed_batch(&[input], dimensions)?
            .into_iter()
            .next()
            .context("The embedding response returned no vector")
    }
}
