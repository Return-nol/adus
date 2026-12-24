//! How a review stage calls the model: the shared call context and the traced single-turn call.
//! The multi-step loop is `agent.rs`.

use std::sync::Arc;

use adus_llm::router::{ChatError, ChatService, UsageContext};
use adus_llm::{ChatRequest, ReasoningEffort};
use uuid::Uuid;

use crate::budget::TokenBudget;
use crate::trace;

/// Shared LLM call context carried by review stages before binding a system prompt and effort.
#[derive(Clone, Copy)]
pub(crate) struct LlmContext<'a> {
    pub chat: &'a dyn ChatService,
    pub provider_id: Uuid,
    pub model: &'a str,
    pub usage: &'a UsageContext,
    pub token_budget: Option<&'a Arc<TokenBudget>>,
}

impl<'a> LlmContext<'a> {
    /// A context outside a review's stages, so without a token budget.
    pub(crate) fn without_budget(
        chat: &'a dyn ChatService,
        provider_id: Uuid,
        model: &'a str,
        usage: &'a UsageContext,
    ) -> Self {
        Self {
            chat,
            provider_id,
            model,
            usage,
            token_budget: None,
        }
    }

    /// Returns a copy targeting `model` while keeping the same provider, usage, and budget.
    pub(crate) fn with_model<'b>(self, model: &'b str) -> LlmContext<'b>
    where
        'a: 'b,
    {
        LlmContext {
            chat: self.chat,
            provider_id: self.provider_id,
            model,
            usage: self.usage,
            token_budget: self.token_budget,
        }
    }

    /// Binds `system` and `effort` for a ReAct loop or single-turn call.
    pub(crate) fn for_agent(
        self,
        system: &'a str,
        effort: Option<ReasoningEffort>,
    ) -> AgentLlm<'a> {
        AgentLlm {
            chat: self.chat,
            provider_id: self.provider_id,
            model: self.model,
            system,
            effort,
            usage: self.usage,
        }
    }

    /// Runs a single-turn text call and records its input tokens in `self.token_budget`.
    pub(crate) async fn single_turn(
        self,
        call: &'static str,
        system: &str,
        effort: Option<ReasoningEffort>,
        prompt: String,
        max_tokens: u32,
    ) -> Result<String, ChatError> {
        let llm = LlmContext::for_agent(self, system, effort);
        chat_single_turn(
            &llm,
            call,
            self.token_budget.map(Arc::as_ref),
            prompt,
            max_tokens,
        )
        .await
    }
}

/// Where and how the agent talks to the model.
#[derive(Clone, Copy)]
pub(crate) struct AgentLlm<'a> {
    pub chat: &'a dyn ChatService,
    pub provider_id: Uuid,
    pub model: &'a str,
    pub system: &'a str,
    pub effort: Option<ReasoningEffort>,
    /// Cloned into every `chat` call.
    pub usage: &'a UsageContext,
}

/// Single-turn text call at `llm.effort` (default `Low`), recording `input_tokens` into
/// `token_budget`. `call` names it in the live trace.
pub(crate) async fn chat_single_turn(
    llm: &AgentLlm<'_>,
    call: &'static str,
    token_budget: Option<&TokenBudget>,
    prompt: String,
    max_tokens: u32,
) -> Result<String, ChatError> {
    trace::prompt(Some(call), llm.system, &prompt);
    let request = ChatRequest::text(llm.model, llm.system, prompt, max_tokens)
        .with_effort(llm.effort.unwrap_or(ReasoningEffort::Low));
    let response = llm
        .chat
        .chat(llm.provider_id, request, llm.usage.clone())
        .await?;
    trace::response(1, &response);
    if let Some(budget) = token_budget {
        budget.add(
            response.input_tokens,
            response.cache_read_tokens,
            response.cache_write_tokens,
        );
    }
    Ok(response.text)
}

/// `AllKeysFailed`, `NoKeys` and `Internal` may pass when the job is retried later.
pub(crate) fn is_retryable(err: &ChatError) -> bool {
    matches!(
        err,
        ChatError::AllKeysFailed { .. } | ChatError::NoKeys | ChatError::Internal(_)
    )
}
