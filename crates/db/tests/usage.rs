use adus_core::types::ProviderKind;
use adus_db::ai;
use adus_db::usage::{self, BreakdownBy, NewUsage};
use chrono::NaiveDate;
use sqlx::PgPool;
use uuid::Uuid;

/// One provider with one key; returns `(provider_id, key_id)`.
async fn provider_and_key(pool: &PgPool) -> (Uuid, Uuid) {
    let provider = ai::insert_provider(pool, ProviderKind::Anthropic, "p", None, "m", None)
        .await
        .unwrap();
    let key = ai::insert_key(pool, provider.id, "main", "encrypted", "1234")
        .await
        .unwrap();
    (provider.id, key.id)
}

fn new_usage(
    provider_id: Uuid,
    key_id: Uuid,
    input: i32,
    read: i32,
    write: i32,
) -> NewUsage<'static> {
    NewUsage {
        review_id: None,
        repository_id: None,
        provider_id,
        key_id,
        model: "m",
        input_tokens: input,
        output_tokens: 1,
        cache_read_tokens: read,
        cache_write_tokens: write,
        latency_ms: 5,
        success: true,
        error_kind: None,
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn daily_and_breakdown_sum_cache_tokens(pool: PgPool) {
    let (provider_id, key_id) = provider_and_key(&pool).await;
    usage::insert(&pool, new_usage(provider_id, key_id, 100, 60, 30))
        .await
        .unwrap();
    usage::insert(&pool, new_usage(provider_id, key_id, 50, 40, 0))
        .await
        .unwrap();
    // Pin both rows to one known day.
    sqlx::query("UPDATE llm_usage SET created_at = '2026-03-02T12:00:00Z'")
        .execute(&pool)
        .await
        .unwrap();
    let day = |d: u32| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();

    let daily = usage::daily(&pool, day(1), day(2)).await.unwrap();
    assert_eq!(daily.len(), 2);
    // A day without calls is zero-filled for the cache columns too.
    assert_eq!(
        (daily[0].cache_read_tokens, daily[0].cache_write_tokens),
        (0, 0)
    );
    assert_eq!(daily[1].input_tokens, 150);
    assert_eq!(
        (daily[1].cache_read_tokens, daily[1].cache_write_tokens),
        (100, 30)
    );

    let by_model = usage::breakdown(&pool, BreakdownBy::Model, day(1), day(2))
        .await
        .unwrap();
    assert_eq!(by_model.len(), 1);
    assert_eq!(
        (
            by_model[0].cache_read_tokens,
            by_model[0].cache_write_tokens
        ),
        (100, 30)
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn model_grouped_queries_and_used_models(pool: PgPool) {
    let provider = ai::insert_provider(
        &pool,
        ProviderKind::Anthropic,
        "anthropic-main",
        None,
        "gpt-5",
        Some("gpt-5-mini"),
    )
    .await
    .unwrap();
    let key = ai::insert_key(&pool, provider.id, "main", "encrypted", "1234")
        .await
        .unwrap();

    let insert_row =
        |model: &'static str, input: i32, output: i32, read: i32, write: i32, ok: bool| NewUsage {
            review_id: None,
            repository_id: None,
            provider_id: provider.id,
            key_id: key.id,
            model,
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: read,
            cache_write_tokens: write,
            latency_ms: 10,
            success: ok,
            error_kind: None,
        };

    usage::insert(&pool, insert_row("gpt-5", 100, 20, 10, 5, true))
        .await
        .unwrap();
    usage::insert(&pool, insert_row("gpt-5", 50, 10, 5, 0, false))
        .await
        .unwrap();
    usage::insert(
        &pool,
        insert_row("claude-sonnet-4-5", 200, 40, 30, 15, true),
    )
    .await
    .unwrap();

    sqlx::query("UPDATE llm_usage SET created_at = '2026-03-02T12:00:00Z'")
        .execute(&pool)
        .await
        .unwrap();
    let day = |d: u32| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();

    let daily = usage::daily_by_model(&pool, day(1), day(3)).await.unwrap();
    assert_eq!(daily.len(), 2);
    let gpt5_daily = daily.iter().find(|r| r.model == "gpt-5").unwrap();
    assert_eq!(gpt5_daily.date, day(2));
    assert_eq!(gpt5_daily.input_tokens, 150);
    assert_eq!(gpt5_daily.output_tokens, 30);
    assert_eq!(gpt5_daily.cache_read_tokens, 15);
    assert_eq!(gpt5_daily.cache_write_tokens, 5);
    assert_eq!(gpt5_daily.calls, 2);
    assert_eq!(gpt5_daily.failed_calls, 1);

    let claude_daily = daily
        .iter()
        .find(|r| r.model == "claude-sonnet-4-5")
        .unwrap();
    assert_eq!(claude_daily.date, day(2));
    assert_eq!(claude_daily.input_tokens, 200);
    assert_eq!(claude_daily.output_tokens, 40);
    assert_eq!(claude_daily.cache_read_tokens, 30);
    assert_eq!(claude_daily.cache_write_tokens, 15);
    assert_eq!(claude_daily.calls, 1);
    assert_eq!(claude_daily.failed_calls, 0);

    let breakdown = usage::breakdown_by_model(&pool, BreakdownBy::Provider, day(1), day(3))
        .await
        .unwrap();
    assert_eq!(breakdown.len(), 2);
    let gpt5_bd = breakdown.iter().find(|r| r.model == "gpt-5").unwrap();
    assert_eq!(gpt5_bd.id, Some(provider.id));
    assert_eq!(gpt5_bd.label, "anthropic-main");
    assert_eq!(gpt5_bd.input_tokens, 150);
    assert_eq!(gpt5_bd.output_tokens, 30);
    assert_eq!(gpt5_bd.cache_read_tokens, 15);
    assert_eq!(gpt5_bd.cache_write_tokens, 5);
    assert_eq!(gpt5_bd.calls, 2);

    let claude_bd = breakdown
        .iter()
        .find(|r| r.model == "claude-sonnet-4-5")
        .unwrap();
    assert_eq!(claude_bd.id, Some(provider.id));
    assert_eq!(claude_bd.label, "anthropic-main");
    assert_eq!(claude_bd.input_tokens, 200);
    assert_eq!(claude_bd.output_tokens, 40);
    assert_eq!(claude_bd.cache_read_tokens, 30);
    assert_eq!(claude_bd.cache_write_tokens, 15);
    assert_eq!(claude_bd.calls, 1);

    let models = usage::used_models(&pool).await.unwrap();
    assert!(models.contains(&"gpt-5".to_string()));
    assert!(models.contains(&"claude-sonnet-4-5".to_string()));
    assert!(models.contains(&"gpt-5-mini".to_string()));
}
