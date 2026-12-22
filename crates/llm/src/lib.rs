mod anthropic;
mod gemini;
mod openai;
pub mod router;
mod types;

use async_trait::async_trait;

pub use adus_core::types::ProviderKind;
use anthropic::AnthropicClient;
use gemini::GeminiClient;
use openai::OpenAiClient;
pub use types::{
    AssistantPart, CACHE_BREAK, ChatRequest, ChatResponse, LlmClient, LlmError, Message,
    ReasoningEffort, ReasoningLimit, StopReason, ToolCall, ToolDef, ToolResult, UserPart,
    user_parts,
};

/// Base URL bawaan tiap provider. `OpenaiCompatible` tidak punya (wajib diisi admin).
pub(crate) fn default_base_url(kind: ProviderKind) -> Option<&'static str> {
    match kind {
        ProviderKind::Openai => Some("https://api.openai.com/v1"),
        ProviderKind::Anthropic => Some("https://api.anthropic.com"),
        ProviderKind::Gemini => Some("https://generativelanguage.googleapis.com"),
        ProviderKind::OpenaiCompatible => None,
    }
}

/// `base_url` yang diisi menimpa default. Untuk `OpenaiCompatible` tanpa `base_url`, client
/// yang dikembalikan selalu gagal dengan `Invalid` (tidak panic).
pub fn client_for(
    kind: ProviderKind,
    base_url: Option<&str>,
    http: reqwest::Client,
) -> Box<dyn LlmClient> {
    let Some(base) = base_url.or(default_base_url(kind)) else {
        return Box::new(MissingBaseUrl);
    };
    match kind {
        // OpenAI asli menolak `max_tokens` di model baru; server kompatibel umumnya hanya kenal itu.
        ProviderKind::Openai => Box::new(OpenAiClient::new(http, base, "max_completion_tokens")),
        ProviderKind::OpenaiCompatible => Box::new(OpenAiClient::new(http, base, "max_tokens")),
        ProviderKind::Anthropic => Box::new(AnthropicClient::new(http, base)),
        ProviderKind::Gemini => Box::new(GeminiClient::new(http, base)),
    }
}

struct MissingBaseUrl;

#[async_trait]
impl LlmClient for MissingBaseUrl {
    async fn chat(&self, _api_key: &str, _req: &ChatRequest) -> Result<ChatResponse, LlmError> {
        Err(LlmError::Invalid(
            "base_url required for openai_compatible".into(),
        ))
    }

    async fn list_models(&self, _api_key: &str) -> Result<Vec<String>, LlmError> {
        Err(LlmError::Invalid(
            "base_url required for openai_compatible".into(),
        ))
    }
}
