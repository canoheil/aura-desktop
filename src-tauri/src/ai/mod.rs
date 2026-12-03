//! AI layer: a provider-neutral `ChatProvider` trait plus the Ollama implementation (v1 is Ollama-only;
//! an OpenAI-compatible provider can be added later without touching the chat service or the UI).

pub mod ollama;
pub mod stream;
pub mod types;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;
use types::{AiError, ChatRequest, Flow, ModelCaps, ModelInfo, Piece, ProviderInfo, StreamEnd};

#[async_trait]
pub trait ChatProvider: Send + Sync {
    /// Is the server up? (`/api/version`)
    async fn health(&self) -> Result<ProviderInfo, AiError>;
    /// Installed models (`/api/tags`).
    async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError>;
    /// Capabilities + trained context length (`/api/show`).
    async fn model_caps(&self, model: &str) -> Result<ModelCaps, AiError>;
    /// Streams one reply. Every decoded piece goes to `on_piece`; returning `Flow::Stop` ends the reply
    /// (soft stop) and closes the connection. Cancelling `cancel` aborts with `ErrorKind::Cancelled`.
    async fn chat(
        &self,
        req: &ChatRequest,
        cancel: &CancellationToken,
        on_piece: &mut (dyn FnMut(Piece) -> Flow + Send),
    ) -> Result<StreamEnd, AiError>;
}
