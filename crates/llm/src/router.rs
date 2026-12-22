//! Router multi-key: satu provider punya banyak API key; key dirotasi, key yang kena 429
//! didinginkan, key yang ditolak (401/403) ditandai `invalid`, dan setiap percobaan dicatat
//! di `llm_usage`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use adus_core::crypto::Cipher;
use adus_core::types::ProviderKind;
use adus_db::ai::{self, AiKey, AiKeyStatus};
use adus_db::settings;
use adus_db::usage::{self, NewUsage};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{ChatRequest, ChatResponse, LlmClient, LlmError, ReasoningLimit, client_for};

/// Cooldown bila provider tidak menyebut `Retry-After`.
const DEFAULT_COOLDOWN: Duration = Duration::from_secs(60);

/// Untuk apa panggilan ini; ikut disimpan di baris usage.
#[derive(Debug, Clone, Default)]
pub struct UsageContext {
    pub review_id: Option<Uuid>,
    pub repository_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ChatError {
    /// Provider tidak punya key yang bisa dipakai: tidak ada key, semua disabled/invalid, atau
    /// provider dinonaktifkan/tidak ada. Key yang hanya cooldown menghasilkan `AllKeysFailed`.
    #[error("no usable API keys")]
    NoKeys,
    /// Semua key yang dicoba gagal. `retry_after` = cooldown terdekat di antara key yang kena
    /// rate limit pada panggilan ini; `None` jika tidak ada yang kena rate limit.
    #[error("all API keys failed")]
    AllKeysFailed { retry_after: Option<Duration> },
    /// Request-nya sendiri ditolak provider; key lain tidak akan membantu.
    #[error("invalid request: {0}")]
    Invalid(String),
    /// The model or endpoint does not support tool calling; key lain tidak akan membantu.
    #[error("tools not supported: {0}")]
    ToolsUnsupported(String),
    /// The prompt does not fit the model's context window; the caller must shrink it.
    #[error("context window exceeded: {0}")]
    ContextOverflow(String),
    /// Database tidak bisa dibaca, atau tidak ada key yang bisa didekripsi; LLM belum dipanggil.
    #[error("internal error: {0}")]
    Internal(String),
}

#[async_trait]
pub trait ChatService: Send + Sync {
    async fn chat(
        &self,
        provider_id: Uuid,
        req: ChatRequest,
        ctx: UsageContext,
    ) -> Result<ChatResponse, ChatError>;
}

type MakeClient = Box<dyn Fn(ProviderKind, Option<&str>) -> Box<dyn LlmClient> + Send + Sync>;

pub struct LlmRouter {
    db: PgPool,
    cipher: Arc<Cipher>,
    make_client: MakeClient,
}

impl LlmRouter {
    /// Router produksi: client HTTP asli per jenis provider.
    pub fn new(db: PgPool, cipher: Arc<Cipher>, http: reqwest::Client) -> LlmRouter {
        LlmRouter::with_client_factory(
            db,
            cipher,
            Box::new(move |kind, base_url| client_for(kind, base_url, http.clone())),
        )
    }

    /// Dipakai test untuk menyuntik client palsu.
    pub fn with_client_factory(
        db: PgPool,
        cipher: Arc<Cipher>,
        make_client: MakeClient,
    ) -> LlmRouter {
        LlmRouter {
            db,
            cipher,
            make_client,
        }
    }

    /// Provider aktif tapi tanpa key siap pakai. Ada key yang hanya sedang cooldown -> pemanggil
    /// bisa mencoba lagi nanti (`AllKeysFailed` dengan sisa cooldown terdekat); selain itu
    /// provider memang belum punya key yang bisa dipakai (`NoKeys`).
    async fn why_no_candidates(&self, provider_id: Uuid, now: DateTime<Utc>) -> ChatError {
        let keys = match ai::list_keys(&self.db, provider_id).await {
            Ok(keys) => keys,
            Err(e) => return ChatError::Internal(e.to_string()),
        };
        let soonest = keys
            .iter()
            .filter(|k| k.enabled && k.status != AiKeyStatus::Invalid)
            .filter_map(|k| k.cooldown_until)
            .filter(|until| *until > now)
            .min();
        match soonest {
            Some(until) => ChatError::AllKeysFailed {
                retry_after: Some((until - now).to_std().unwrap_or(Duration::ZERO)),
            },
            None => ChatError::NoKeys,
        }
    }

    /// Catat satu percobaan. Gagal mencatat tidak boleh menggagalkan panggilan LLM
    /// (yang mungkin sudah berhasil dan berbayar), jadi hanya di-log.
    async fn log_usage(
        &self,
        ctx: &UsageContext,
        key: &AiKey,
        req: &ChatRequest,
        latency_ms: i32,
        response: Option<&ChatResponse>,
        error_kind: Option<&str>,
    ) {
        let new = new_usage(
            ctx,
            key.provider_id,
            key.id,
            &req.model,
            latency_ms,
            response,
            error_kind,
        );
        warn_on_error("write usage row", usage::insert(&self.db, new).await);
    }
}

/// Build a `NewUsage` row for one LLM attempt (router or key test).
pub fn new_usage<'a>(
    ctx: &UsageContext,
    provider_id: Uuid,
    key_id: Uuid,
    model: &'a str,
    latency_ms: i32,
    response: Option<&ChatResponse>,
    error_kind: Option<&'a str>,
) -> NewUsage<'a> {
    let tokens = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
    NewUsage {
        review_id: ctx.review_id,
        repository_id: ctx.repository_id,
        provider_id,
        key_id,
        model,
        input_tokens: response.map_or(0, |r| tokens(r.input_tokens)),
        output_tokens: response.map_or(0, |r| tokens(r.output_tokens)),
        cache_read_tokens: response.map_or(0, |r| tokens(r.cache_read_tokens)),
        cache_write_tokens: response.map_or(0, |r| tokens(r.cache_write_tokens)),
        latency_ms,
        success: error_kind.is_none(),
        error_kind,
    }
}

#[async_trait]
impl ChatService for LlmRouter {
    async fn chat(
        &self,
        provider_id: Uuid,
        mut req: ChatRequest,
        ctx: UsageContext,
    ) -> Result<ChatResponse, ChatError> {
        let now = Utc::now();
        let keys = ai::candidate_keys(&self.db, provider_id, now)
            .await
            .map_err(|e| ChatError::Internal(e.to_string()))?;
        let provider = ai::get_provider(&self.db, provider_id)
            .await
            .map_err(|e| ChatError::Internal(e.to_string()))?
            .filter(|p| p.enabled)
            .ok_or(ChatError::NoKeys)?;
        if keys.is_empty() {
            return Err(self.why_no_candidates(provider_id, now).await);
        }
        let client = (self.make_client)(provider.kind, provider.base_url.as_deref());
        req.reasoning_limit = match settings::get(&self.db).await {
            Ok(s) => ReasoningLimit::from_setting(s.reasoning_max_tokens),
            Err(e) => {
                tracing::warn!(error = %e, "read settings; using the default reasoning limit");
                ReasoningLimit::Default
            }
        };

        // Cooldown terpendek di antara key yang kena rate limit pada panggilan ini.
        let mut soonest: Option<Duration> = None;
        let mut decrypted_any = false;
        // Tiap key dicoba maksimal sekali.
        for key in keys {
            let Ok(api_key) = self.cipher.decrypt(&key.encrypted_key) else {
                // Biasanya `ADUS_SECRET_KEY` salah, bukan key-nya: status key tidak diubah,
                // supaya semua key kembali jalan setelah secret-nya dibetulkan.
                self.log_usage(&ctx, &key, &req, 0, None, Some("decrypt"))
                    .await;
                continue;
            };
            decrypted_any = true;

            let started = Instant::now();
            let result = client.chat(&api_key, &req).await;
            let latency_ms = i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX);

            match result {
                Ok(response) => {
                    warn_on_error(
                        "mark key used",
                        ai::mark_used(&self.db, key.id, Utc::now()).await,
                    );
                    self.log_usage(&ctx, &key, &req, latency_ms, Some(&response), None)
                        .await;
                    return Ok(response);
                }
                Err(err) => {
                    self.log_usage(&ctx, &key, &req, latency_ms, None, Some(err.error_kind()))
                        .await;
                    let chat_err = match err {
                        LlmError::RateLimited { retry_after } => {
                            let cooldown = retry_after.unwrap_or(DEFAULT_COOLDOWN);
                            let wait = chrono::Duration::from_std(cooldown)
                                .unwrap_or(chrono::Duration::seconds(60));
                            warn_on_error(
                                "start key cooldown",
                                ai::mark_cooldown(&self.db, key.id, Utc::now() + wait).await,
                            );
                            soonest = Some(soonest.map_or(cooldown, |s| s.min(cooldown)));
                            continue;
                        }
                        LlmError::Unauthorized => {
                            warn_on_error(
                                "mark key invalid",
                                ai::mark_invalid(&self.db, key.id).await,
                            );
                            continue;
                        }
                        LlmError::Transient(_) => continue,
                        // Request-level errors: the key is fine, so its status is left alone.
                        LlmError::Invalid(m) => ChatError::Invalid(m),
                        LlmError::ToolsUnsupported(m) => ChatError::ToolsUnsupported(m),
                        LlmError::ContextOverflow(m) => ChatError::ContextOverflow(m),
                    };
                    return Err(chat_err);
                }
            }
        }
        if !decrypted_any {
            return Err(ChatError::Internal(
                "cannot decrypt API keys — check ADUS_SECRET_KEY".into(),
            ));
        }
        Err(ChatError::AllKeysFailed {
            retry_after: soonest,
        })
    }
}

/// Pembukuan key (status, usage) bersifat best-effort: kegagalannya hanya di-log.
fn warn_on_error(what: &str, result: adus_db::Result<()>) {
    if let Err(e) = result {
        tracing::warn!("failed to {what}: {e}");
    }
}
