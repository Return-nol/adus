mod common;

use adus_git::{RemoteRepo, RepoRef};
use adus_server::pricing::PricingSync;
use axum::{Router, http::StatusCode};
use common::{app_and_git, app_with_pricing, cookie_pair, get, json_req, post_json, send};
use serde_json::{Value, json};
use sqlx::PgPool;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const PASSWORD: &str = "correct horse";

async fn setup_admin(app: &Router) -> String {
    let body = json!({ "email": "admin@example.com", "password": PASSWORD });
    let reply = send(app, post_json("/api/v1/auth/setup", &body, None)).await;
    assert_eq!(reply.status, StatusCode::CREATED);
    cookie_pair(&reply)
}

async fn call(app: &Router, method: &str, uri: &str, body: &Value, cookie: &str) -> common::Reply {
    send(app, json_req(method, uri, body, Some(cookie))).await
}

/// Provider `openai` dengan satu key berlabel `label`; mengembalikan (provider_id, key_id).
async fn provider_with_key(app: &Router, admin: &str, name: &str, label: &str) -> (String, String) {
    let body = json!({ "kind": "openai", "name": name, "primary_model": "gpt-5" });
    let provider = send(app, post_json("/api/v1/ai-providers", &body, Some(admin))).await;
    let provider = provider.body["id"].as_str().unwrap().to_string();
    let uri = format!("/api/v1/ai-providers/{provider}/keys");
    let body = json!({ "label": label, "key": "sk-abcdef123456" });
    let key = send(app, post_json(&uri, &body, Some(admin))).await;
    (provider, key.body["id"].as_str().unwrap().to_string())
}

struct Row<'a> {
    at: &'a str,
    provider: &'a str,
    key: &'a str,
    model: &'a str,
    input: i32,
    output: i32,
    success: bool,
    repo: Option<&'a str>,
    cache_read: i32,
    cache_write: i32,
}

async fn insert_usage(pool: &PgPool, row: Row<'_>) {
    sqlx::query(
        "INSERT INTO llm_usage (repository_id, provider_id, key_id, model, input_tokens, \
         output_tokens, latency_ms, success, created_at, cache_read_tokens, cache_write_tokens) \
         VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6, 10, $7, $8::timestamptz, $9, $10)",
    )
    .bind(row.repo)
    .bind(row.provider)
    .bind(row.key)
    .bind(row.model)
    .bind(row.input)
    .bind(row.output)
    .bind(row.success)
    .bind(row.at)
    .bind(row.cache_read)
    .bind(row.cache_write)
    .execute(pool)
    .await
    .unwrap();
}

fn row<'a>(at: &'a str, provider: &'a str, key: &'a str, input: i32, output: i32) -> Row<'a> {
    Row {
        at,
        provider,
        key,
        model: "gpt-x",
        input,
        output,
        success: true,
        repo: None,
        cache_read: 0,
        cache_write: 0,
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn daily_usage_fills_missing_days_with_zero(pool: PgPool) {
    let (app, _git) = app_and_git(pool.clone()).await;
    let admin = setup_admin(&app).await;
    let (p, k) = provider_with_key(&app, &admin, "OpenAI", "main").await;

    let cached = Row {
        cache_read: 40,
        cache_write: 20,
        ..row("2026-01-10T00:00:00Z", &p, &k, 100, 10)
    };
    insert_usage(&pool, cached).await;
    let failed = Row {
        success: false,
        ..row("2026-01-10T23:59:59Z", &p, &k, 0, 0)
    };
    insert_usage(&pool, failed).await;
    insert_usage(&pool, row("2026-01-12T12:00:00Z", &p, &k, 5, 1)).await;
    // Di luar rentang (sehari sesudahnya, tepat tengah malam UTC): tidak ikut.
    insert_usage(&pool, row("2026-01-13T00:00:00Z", &p, &k, 999, 999)).await;

    let uri = "/api/v1/usage/daily?from=2026-01-09&to=2026-01-12";
    let reply = send(&app, get(uri, Some(&admin))).await;
    assert_eq!(reply.status, StatusCode::OK);
    let day = |date: &str,
               i: i64,
               o: i64,
               cache: (i64, i64),
               calls: i64,
               failed: i64,
               cost: Option<f64>,
               unpriced: i64| {
        json!({
            "date": date,
            "input_tokens": i,
            "output_tokens": o,
            "cache_read_tokens": cache.0,
            "cache_write_tokens": cache.1,
            "calls": calls,
            "failed_calls": failed,
            "estimated_cost_usd": cost,
            "unpriced_tokens": unpriced,
        })
    };
    assert_eq!(
        reply.body,
        json!([
            day("2026-01-09", 0, 0, (0, 0), 0, 0, Some(0.0), 0),
            day("2026-01-10", 100, 10, (40, 20), 2, 1, None, 110),
            day("2026-01-11", 0, 0, (0, 0), 0, 0, Some(0.0), 0),
            day("2026-01-12", 5, 1, (0, 0), 1, 0, None, 6),
        ])
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn daily_range_defaults_and_limits(pool: PgPool) {
    let (app, _git) = app_and_git(pool).await;
    let admin = setup_admin(&app).await;
    let daily = |q: &str| get(&format!("/api/v1/usage/daily{q}"), Some(&admin));

    // Default: 30 hari yang berakhir hari ini (UTC).
    let default = send(&app, daily("")).await;
    assert_eq!(default.status, StatusCode::OK);
    let days = default.body.as_array().unwrap();
    assert_eq!(days.len(), 30);
    let today = chrono::Utc::now().date_naive().to_string();
    // Toleransi pergantian hari saat test berjalan.
    let yesterday = (chrono::Utc::now().date_naive() - chrono::Duration::days(1)).to_string();
    let last = days[29]["date"].as_str().unwrap();
    assert!(last == today || last == yesterday, "last day {last}");

    // 366 hari inklusif boleh, 367 tidak; terbalik tidak.
    let max = send(&app, daily("?from=2025-01-01&to=2026-01-01")).await;
    assert_eq!(max.status, StatusCode::OK);
    assert_eq!(max.body.as_array().unwrap().len(), 366);
    for q in [
        "?from=2024-12-31&to=2026-01-01",
        "?from=2026-01-02&to=2026-01-01",
    ] {
        let reply = send(&app, daily(q)).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{q}");
        assert_eq!(reply.body["error"]["code"], "validation_error");
    }
    let garbage = send(&app, daily("?from=yesterday")).await;
    assert_eq!(garbage.status, StatusCode::BAD_REQUEST);
    let anonymous = send(&app, get("/api/v1/usage/daily", None)).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
async fn breakdown_by_key_uses_label(pool: PgPool) {
    let (app, _git) = app_and_git(pool.clone()).await;
    let admin = setup_admin(&app).await;
    let (p1, k1) = provider_with_key(&app, &admin, "OpenAI", "primary").await;
    let (p2, k2) = provider_with_key(&app, &admin, "Backup AI", "backup").await;

    insert_usage(&pool, row("2026-02-01T10:00:00Z", &p1, &k1, 10, 5)).await;
    insert_usage(&pool, row("2026-02-02T10:00:00Z", &p1, &k1, 10, 5)).await;
    let cached = Row {
        cache_read: 300,
        cache_write: 50,
        ..row("2026-02-02T11:00:00Z", &p2, &k2, 500, 100)
    };
    insert_usage(&pool, cached).await;

    let q = "from=2026-02-01&to=2026-02-28";
    let by_key = send(
        &app,
        get(&format!("/api/v1/usage/breakdown?by=key&{q}"), Some(&admin)),
    )
    .await;
    assert_eq!(by_key.status, StatusCode::OK);
    // Token terbanyak dulu; label = label key, bukan last4.
    assert_eq!(
        by_key.body,
        json!([
            { "id": k2, "label": "backup", "input_tokens": 500, "output_tokens": 100, "cache_read_tokens": 300, "cache_write_tokens": 50, "calls": 1, "estimated_cost_usd": null, "unpriced_tokens": 600 },
            { "id": k1, "label": "primary", "input_tokens": 20, "output_tokens": 10, "cache_read_tokens": 0, "cache_write_tokens": 0, "calls": 2, "estimated_cost_usd": null, "unpriced_tokens": 30 },
        ])
    );

    let by_provider = send(
        &app,
        get(
            &format!("/api/v1/usage/breakdown?by=provider&{q}"),
            Some(&admin),
        ),
    )
    .await;
    assert_eq!(by_provider.body[0]["label"], "Backup AI");
    assert_eq!(by_provider.body[1]["label"], "OpenAI");

    // Model tidak punya id.
    let by_model = send(
        &app,
        get(
            &format!("/api/v1/usage/breakdown?by=model&{q}"),
            Some(&admin),
        ),
    )
    .await;
    assert_eq!(
        by_model.body,
        json!([{ "label": "gpt-x", "input_tokens": 520, "output_tokens": 110, "cache_read_tokens": 300, "cache_write_tokens": 50, "calls": 3, "estimated_cost_usd": null, "unpriced_tokens": 630 }])
    );

    // Key dihapus: usage-nya bertahan dengan label "(deleted)".
    let del = call(
        &app,
        "DELETE",
        &format!("/api/v1/ai-keys/{k1}"),
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    let after = send(
        &app,
        get(&format!("/api/v1/usage/breakdown?by=key&{q}"), Some(&admin)),
    )
    .await;
    assert_eq!(
        after.body,
        json!([
            { "id": k2, "label": "backup", "input_tokens": 500, "output_tokens": 100, "cache_read_tokens": 300, "cache_write_tokens": 50, "calls": 1, "estimated_cost_usd": null, "unpriced_tokens": 600 },
            { "label": "(deleted)", "input_tokens": 20, "output_tokens": 10, "cache_read_tokens": 0, "cache_write_tokens": 0, "calls": 2, "estimated_cost_usd": null, "unpriced_tokens": 30 },
        ])
    );

    let bad = send(&app, get("/api/v1/usage/breakdown?by=color", Some(&admin))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let missing = send(&app, get("/api/v1/usage/breakdown", Some(&admin))).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
async fn breakdown_by_repository_uses_owner_name(pool: PgPool) {
    let (app, git) = app_and_git(pool.clone()).await;
    let admin = setup_admin(&app).await;
    git.with(|s| {
        s.repos = vec![RemoteRepo {
            r#ref: RepoRef {
                external_id: "1".into(),
                owner: "acme".into(),
                project: None,
                name: "api".into(),
            },
            default_branch: Some("main".into()),
            project_name: None,
        }]
    });
    let conn =
        json!({ "kind": "github", "name": "Acme", "org_or_owner": "acme", "token": "ghp_x1111" });
    let conn = send(&app, post_json("/api/v1/connections", &conn, Some(&admin))).await;
    let add = json!({ "connection_id": conn.body["id"], "external_id": "1" });
    let repo = send(&app, post_json("/api/v1/repositories", &add, Some(&admin))).await;
    let repo_id = repo.body["id"].as_str().unwrap().to_string();
    let (p, k) = provider_with_key(&app, &admin, "OpenAI", "main").await;

    let with_repo = Row {
        repo: Some(&repo_id),
        ..row("2026-03-01T10:00:00Z", &p, &k, 30, 3)
    };
    insert_usage(&pool, with_repo).await;
    // Tanpa repo (mis. tes key): digabung ke "(deleted)".
    insert_usage(&pool, row("2026-03-01T11:00:00Z", &p, &k, 1, 1)).await;

    let uri = "/api/v1/usage/breakdown?by=repository&from=2026-03-01&to=2026-03-01";
    let reply = send(&app, get(uri, Some(&admin))).await;
    assert_eq!(
        reply.body,
        json!([
            { "id": repo_id, "label": "acme/api", "input_tokens": 30, "output_tokens": 3, "cache_read_tokens": 0, "cache_write_tokens": 0, "calls": 1, "estimated_cost_usd": null, "unpriced_tokens": 33 },
            { "label": "(deleted)", "input_tokens": 1, "output_tokens": 1, "cache_read_tokens": 0, "cache_write_tokens": 0, "calls": 1, "estimated_cost_usd": null, "unpriced_tokens": 2 },
        ])
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn breakdown_by_repository_uses_azure_project_name(pool: PgPool) {
    let (app, git) = app_and_git(pool.clone()).await;
    let admin = setup_admin(&app).await;
    git.with(|s| {
        s.repos = vec![RemoteRepo {
            r#ref: RepoRef {
                external_id: "1".into(),
                owner: "ovalteam".into(),
                project: Some("project-guid".into()),
                name: "api".into(),
            },
            default_branch: None,
            project_name: Some("myvalue".into()),
        }]
    });
    let conn = json!({
        "kind": "azure_devops", "name": "Az", "org_or_owner": "ovalteam", "token": "pat-x1111"
    });
    let conn = send(&app, post_json("/api/v1/connections", &conn, Some(&admin))).await;
    let add = json!({ "connection_id": conn.body["id"], "external_id": "1" });
    let repo = send(&app, post_json("/api/v1/repositories", &add, Some(&admin))).await;
    let repo_id = repo.body["id"].as_str().unwrap().to_string();
    let (p, k) = provider_with_key(&app, &admin, "OpenAI", "main").await;

    let with_repo = Row {
        repo: Some(&repo_id),
        ..row("2026-03-01T10:00:00Z", &p, &k, 30, 3)
    };
    insert_usage(&pool, with_repo).await;

    let uri = "/api/v1/usage/breakdown?by=repository&from=2026-03-01&to=2026-03-01";
    let reply = send(&app, get(uri, Some(&admin))).await;
    assert_eq!(
        reply.body,
        json!([{ "id": repo_id, "label": "myvalue/api", "input_tokens": 30, "output_tokens": 3, "cache_read_tokens": 0, "cache_write_tokens": 0, "calls": 1, "estimated_cost_usd": null, "unpriced_tokens": 33 }])
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn user_role_can_read_usage_but_not_edit_keys(pool: PgPool) {
    let (app, _git) = app_and_git(pool).await;
    let admin = setup_admin(&app).await;
    let (provider, key) = provider_with_key(&app, &admin, "OpenAI", "main").await;
    let body = json!({ "email": "u@example.com", "password": PASSWORD, "role": "user" });
    send(&app, post_json("/api/v1/users", &body, Some(&admin))).await;
    let login = json!({ "email": "u@example.com", "password": PASSWORD });
    let user = cookie_pair(&send(&app, post_json("/api/v1/auth/login", &login, None)).await);

    for uri in [
        "/api/v1/usage/daily",
        "/api/v1/usage/breakdown?by=model",
        "/api/v1/ai-providers",
        "/api/v1/settings",
    ] {
        let reply = send(&app, get(uri, Some(&user))).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
    }
    // Pengguna biasa melihat key (tanpa rahasia) tetapi tidak bisa mengubah apa pun.
    let list = send(&app, get("/api/v1/ai-providers", Some(&user))).await;
    assert_eq!(list.body[0]["keys"][0]["key_last4"], "3456");

    let settings = send(&app, get("/api/v1/settings", Some(&user))).await.body;
    let key_uri = format!("/api/v1/ai-keys/{key}");
    let provider_uri = format!("/api/v1/ai-providers/{provider}");
    let attempts = [
        (
            "POST",
            "/api/v1/ai-providers".to_string(),
            json!({ "kind": "openai", "name": "x", "primary_model": "gpt-5" }),
        ),
        ("PATCH", provider_uri.clone(), json!({ "name": "x" })),
        ("DELETE", provider_uri.clone(), Value::Null),
        (
            "POST",
            format!("{provider_uri}/keys"),
            json!({ "label": "x", "key": "y" }),
        ),
        ("PATCH", key_uri.clone(), json!({ "key": "sk-stolen" })),
        ("DELETE", key_uri.clone(), Value::Null),
        ("POST", format!("{key_uri}/test"), json!({ "model": "m" })),
        (
            "PUT",
            "/api/v1/settings".to_string(),
            json!({ "default_provider_id": null,
                    "max_files_per_review": 1, "max_patch_lines_per_file": 1 }),
        ),
    ];
    for (method, uri, body) in attempts {
        let reply = call(&app, method, &uri, &body, &user).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(reply.body["error"]["code"], "forbidden");
    }
    // Tidak ada yang berubah.
    let now = send(&app, get("/api/v1/settings", Some(&user))).await;
    assert_eq!(now.body, settings);
    let list = send(&app, get("/api/v1/ai-providers", Some(&admin))).await;
    assert_eq!(list.body[0]["name"], "OpenAI");
    assert_eq!(list.body[0]["keys"][0]["key_last4"], "3456");
}

#[sqlx::test(migrations = "../../migrations")]
async fn daily_and_breakdown_compute_estimated_cost_and_partial_unpriced(pool: PgPool) {
    let (app, _git) = app_and_git(pool.clone()).await;
    let admin = setup_admin(&app).await;
    let (p1, k1) = provider_with_key(&app, &admin, "Anthropic", "priced").await;
    let (p2, k2) = provider_with_key(&app, &admin, "Custom", "mixed").await;

    // $0 custom override for local-free
    let put_free = call(
        &app,
        "PUT",
        "/api/v1/usage/pricing",
        &json!({
            "model_id": "local-free",
            "input_per_m": 0.0,
            "output_per_m": 0.0,
        }),
        &admin,
    )
    .await;
    assert_eq!(put_free.status, StatusCode::OK);

    // Day 1 (2026-04-01): mixed priced (claude-sonnet-4-5 with cache) + unpriced (gpt-x)
    // claude-sonnet-4-5: input=3.0/M, output=15.0/M, cache_read=0.3/M, cache_write=3.75/M
    // input=1_000_000 (cache_read=200_000, cache_write=100_000 -> uncached=700_000), output=100_000
    // cost = 0.7*3.0 + 0.2*0.3 + 0.1*3.75 + 0.1*15.0 = 2.1 + 0.06 + 0.375 + 1.5 = 4.035
    insert_usage(
        &pool,
        Row {
            model: "claude-sonnet-4-5",
            cache_read: 200_000,
            cache_write: 100_000,
            ..row("2026-04-01T10:00:00Z", &p1, &k1, 1_000_000, 100_000)
        },
    )
    .await;
    insert_usage(
        &pool,
        Row {
            model: "gpt-x",
            ..row("2026-04-01T11:00:00Z", &p2, &k2, 500, 200)
        },
    )
    .await;

    // Day 2 (2026-04-02): $0 custom override + 0-token failed call of unpriced model
    insert_usage(
        &pool,
        Row {
            model: "local-free",
            ..row("2026-04-02T10:00:00Z", &p1, &k1, 10_000, 2_000)
        },
    )
    .await;
    insert_usage(
        &pool,
        Row {
            model: "gpt-x",
            success: false,
            ..row("2026-04-02T11:00:00Z", &p2, &k2, 0, 0)
        },
    )
    .await;

    // Day 3 (2026-04-03): only unpriced model with tokens
    insert_usage(
        &pool,
        Row {
            model: "gpt-x",
            ..row("2026-04-03T10:00:00Z", &p2, &k2, 300, 100)
        },
    )
    .await;

    let daily = send(
        &app,
        get(
            "/api/v1/usage/daily?from=2026-04-01&to=2026-04-03",
            Some(&admin),
        ),
    )
    .await;
    assert_eq!(daily.status, StatusCode::OK);
    let days = daily.body.as_array().unwrap();
    assert_eq!(days.len(), 3);

    // Day 1: priced + unpriced -> Some(4.035), unpriced_tokens = 700
    assert!((days[0]["estimated_cost_usd"].as_f64().unwrap() - 4.035).abs() < 1e-9);
    assert_eq!(days[0]["unpriced_tokens"], 700);

    // Day 2: $0 override + 0-token failed call -> Some(0.0), unpriced_tokens = 0
    assert_eq!(days[1]["estimated_cost_usd"].as_f64(), Some(0.0));
    assert_eq!(days[1]["unpriced_tokens"], 0);

    // Day 3: only unpriced -> null, unpriced_tokens = 400
    assert_eq!(days[2]["estimated_cost_usd"], Value::Null);
    assert_eq!(days[2]["unpriced_tokens"], 400);

    // Breakdown by model
    let by_model = send(
        &app,
        get(
            "/api/v1/usage/breakdown?by=model&from=2026-04-01&to=2026-04-03",
            Some(&admin),
        ),
    )
    .await;
    assert_eq!(by_model.status, StatusCode::OK);
    let models = by_model.body.as_array().unwrap();
    assert_eq!(models.len(), 3);
    // Ordered by (input + output) DESC: claude-sonnet-4-5 (1.1M), local-free (12k), gpt-x (1.1k)
    assert_eq!(models[0]["label"], "claude-sonnet-4-5");
    assert!((models[0]["estimated_cost_usd"].as_f64().unwrap() - 4.035).abs() < 1e-9);
    assert_eq!(models[0]["unpriced_tokens"], 0);

    assert_eq!(models[1]["label"], "local-free");
    assert_eq!(models[1]["estimated_cost_usd"].as_f64(), Some(0.0));
    assert_eq!(models[1]["unpriced_tokens"], 0);

    assert_eq!(models[2]["label"], "gpt-x");
    assert_eq!(models[2]["estimated_cost_usd"], Value::Null);
    assert_eq!(models[2]["unpriced_tokens"], 1100);

    // Breakdown by key
    let by_key = send(
        &app,
        get(
            "/api/v1/usage/breakdown?by=key&from=2026-04-01&to=2026-04-03",
            Some(&admin),
        ),
    )
    .await;
    assert_eq!(by_key.status, StatusCode::OK);
    let keys = by_key.body.as_array().unwrap();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0]["label"], "priced");
    assert!((keys[0]["estimated_cost_usd"].as_f64().unwrap() - 4.035).abs() < 1e-9);
    assert_eq!(keys[0]["unpriced_tokens"], 0);
    assert_eq!(keys[1]["label"], "mixed");
    assert_eq!(keys[1]["estimated_cost_usd"], Value::Null);
    assert_eq!(keys[1]["unpriced_tokens"], 1100);
}

#[sqlx::test(migrations = "../../migrations")]
async fn pricing_crud_supports_slashes_validation_and_rbac(pool: PgPool) {
    let (app, _git) = app_and_git(pool).await;
    let admin = setup_admin(&app).await;

    // Register a provider with "anthropic/claude-sonnet-4.5" so it is in_use
    let prov = send(
        &app,
        post_json(
            "/api/v1/ai-providers",
            &json!({
                "kind": "openai_compatible",
                "base_url": "https://openrouter.ai/api/v1",
                "name": "OpenRouter",
                "primary_model": "anthropic/claude-sonnet-4.5",
            }),
            Some(&admin),
        ),
    )
    .await;
    assert_eq!(prov.status, StatusCode::CREATED);

    // Admin PUT custom override with slashes and dots
    let put = call(
        &app,
        "PUT",
        "/api/v1/usage/pricing",
        &json!({
            "model_id": "  Anthropic/Claude-Sonnet-4.5 ",
            "input_per_m": 4.0,
            "output_per_m": 20.0,
            "cache_read_per_m": 0.5,
            "cache_write_per_m": 5.0,
        }),
        &admin,
    )
    .await;
    assert_eq!(put.status, StatusCode::OK);
    assert_eq!(put.body["model_id"], "anthropic/claude-sonnet-4.5");
    assert_eq!(put.body["in_use"], true);
    assert_eq!(put.body["source"], "custom");
    assert_eq!(put.body["effective"]["input_per_m"], 4.0);
    assert_eq!(put.body["effective"]["output_per_m"], 20.0);
    assert_eq!(put.body["default_rate"]["input_per_m"], 3.0);
    assert!(put.body["updated_at"].is_string());

    // Admin GET catalog
    let catalog = send(&app, get("/api/v1/usage/pricing", Some(&admin))).await;
    assert_eq!(catalog.status, StatusCode::OK);
    assert_eq!(catalog.body["last_synced_at"], Value::Null);
    assert_eq!(catalog.body["synced_count"], 0);
    assert!(catalog.body["embedded_count"].as_u64().unwrap() > 0);
    let item = catalog.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["model_id"] == "anthropic/claude-sonnet-4.5")
        .expect("custom item in catalog");
    assert_eq!(item["source"], "custom");
    assert_eq!(item["in_use"], true);
    assert_eq!(item["default_rate"]["input_per_m"], 3.0);

    // Validation errors (422)
    for bad in [
        json!({ "model_id": "   ", "input_per_m": 1.0, "output_per_m": 2.0 }),
        json!({ "model_id": "a".repeat(201), "input_per_m": 1.0, "output_per_m": 2.0 }),
        json!({ "model_id": "gpt-5", "input_per_m": -0.1, "output_per_m": 2.0 }),
        json!({ "model_id": "gpt-5", "input_per_m": 1.0, "output_per_m": 10_000.1 }),
        json!({ "model_id": "gpt-5", "input_per_m": 1.0, "output_per_m": 2.0, "cache_read_per_m": -1.0 }),
        json!({ "model_id": "gpt-5", "input_per_m": 1.0, "output_per_m": 2.0, "cache_write_per_m": 10_001.0 }),
    ] {
        let reply = call(&app, "PUT", "/api/v1/usage/pricing", &bad, &admin).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(reply.body["error"]["code"], "validation_error");
    }

    let blank_del = call(
        &app,
        "DELETE",
        "/api/v1/usage/pricing?model_id=%20%20",
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(blank_del.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(blank_del.body["error"]["code"], "validation_error");

    // Admin DELETE custom override -> 204, then 404 on repeat
    let del = call(
        &app,
        "DELETE",
        "/api/v1/usage/pricing?model_id=anthropic%2Fclaude-sonnet-4.5",
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);

    let del_again = call(
        &app,
        "DELETE",
        "/api/v1/usage/pricing?model_id=anthropic%2Fclaude-sonnet-4.5",
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(del_again.status, StatusCode::NOT_FOUND);
    assert_eq!(del_again.body["error"]["code"], "not_found");

    // Fallback to embedded is restored
    let after_del = send(&app, get("/api/v1/usage/pricing", Some(&admin))).await;
    let restored = after_del.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["model_id"] == "anthropic/claude-sonnet-4.5")
        .expect("in_use model still in catalog");
    assert_eq!(restored["source"], "embedded");
    assert_eq!(restored["effective"]["input_per_m"], 3.0);
    assert_eq!(restored["default_rate"], Value::Null);

    // RBAC: regular user can GET /usage/pricing (200) but gets 403 on PUT, DELETE, POST /sync
    let create_user = json!({ "email": "u@example.com", "password": PASSWORD, "role": "user" });
    send(&app, post_json("/api/v1/users", &create_user, Some(&admin))).await;
    let login = json!({ "email": "u@example.com", "password": PASSWORD });
    let user = cookie_pair(&send(&app, post_json("/api/v1/auth/login", &login, None)).await);

    let user_get = send(&app, get("/api/v1/usage/pricing", Some(&user))).await;
    assert_eq!(user_get.status, StatusCode::OK);

    for (m, uri, body) in [
        (
            "PUT",
            "/api/v1/usage/pricing",
            json!({ "model_id": "gpt-5", "input_per_m": 1.0, "output_per_m": 2.0 }),
        ),
        (
            "DELETE",
            "/api/v1/usage/pricing?model_id=gpt-5",
            Value::Null,
        ),
        ("POST", "/api/v1/usage/pricing/sync", Value::Null),
    ] {
        let reply = call(&app, m, uri, &body, &user).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{m} {uri}");
        assert_eq!(reply.body["error"]["code"], "forbidden");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn pricing_sync_handles_full_partial_and_total_failure(pool: PgPool) {
    let server = MockServer::start().await;
    let pricing = PricingSync::with_urls(
        format!("{}/models.dev", server.uri()),
        format!("{}/openrouter", server.uri()),
    );
    let app = app_with_pricing(pool, pricing).await;
    let admin = setup_admin(&app).await;

    // Seed a custom override that sync must never touch.
    let put_custom = call(
        &app,
        "PUT",
        "/api/v1/usage/pricing",
        &json!({
            "model_id": "gpt-5",
            "input_per_m": 99.0,
            "output_per_m": 199.0,
        }),
        &admin,
    )
    .await;
    assert_eq!(put_custom.status, StatusCode::OK);

    // 1) Full sync: both sources succeed
    Mock::given(method("GET"))
        .and(path("/models.dev"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "openai": {
                "models": {
                    "model-from-md": { "cost": { "input": 1.5, "output": 6.0 } }
                }
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/openrouter"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {
                    "id": "openai/gpt-5",
                    "pricing": { "prompt": "0.000002", "completion": "0.000010" }
                },
                {
                    "id": "vendor/model-from-or",
                    "pricing": { "prompt": "0.000003", "completion": "0.000012" }
                }
            ]
        })))
        .mount(&server)
        .await;

    let full = call(
        &app,
        "POST",
        "/api/v1/usage/pricing/sync",
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(full.body["models_dev"]["ok"], true);
    assert_eq!(full.body["openrouter"]["ok"], true);
    assert_eq!(full.body["total_synced"], 3);

    let catalog = send(&app, get("/api/v1/usage/pricing", Some(&admin))).await;
    assert!(catalog.body["last_synced_at"].is_string());
    assert_eq!(catalog.body["synced_count"], 3);
    let items = catalog.body["items"].as_array().unwrap();
    let gpt5 = items.iter().find(|it| it["model_id"] == "gpt-5").unwrap();
    assert_eq!(gpt5["source"], "custom");
    assert_eq!(gpt5["effective"]["input_per_m"], 99.0);
    assert!(
        items
            .iter()
            .any(|it| it["model_id"] == "model-from-md" && it["source"] == "synced")
    );
    assert!(
        items
            .iter()
            .any(|it| it["model_id"] == "vendor/model-from-or" && it["source"] == "synced")
    );

    // 2) Partial failure: models.dev fails (500), openrouter succeeds with updated rate
    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/models.dev"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/openrouter"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {
                    "id": "vendor/model-from-or",
                    "pricing": { "prompt": "0.000004", "completion": "0.000016" }
                }
            ]
        })))
        .mount(&server)
        .await;

    let partial = call(
        &app,
        "POST",
        "/api/v1/usage/pricing/sync",
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(partial.status, StatusCode::OK);
    assert_eq!(partial.body["models_dev"]["ok"], false);
    assert_eq!(partial.body["openrouter"]["ok"], true);

    let after_partial = send(&app, get("/api/v1/usage/pricing", Some(&admin))).await;
    let partial_items = after_partial.body["items"].as_array().unwrap();
    // Prior models.dev entry is preserved
    assert!(
        partial_items
            .iter()
            .any(|it| it["model_id"] == "model-from-md" && it["source"] == "synced")
    );
    let updated_or = partial_items
        .iter()
        .find(|it| it["model_id"] == "vendor/model-from-or")
        .unwrap();
    assert_eq!(updated_or["effective"]["input_per_m"], 4.0);

    // 3) Total failure: both fail -> 502 pricing_sync_failed, DB intact
    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/models.dev"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/openrouter"))
        .respond_with(ResponseTemplate::new(502))
        .mount(&server)
        .await;

    let failed = call(
        &app,
        "POST",
        "/api/v1/usage/pricing/sync",
        &Value::Null,
        &admin,
    )
    .await;
    assert_eq!(failed.status, StatusCode::BAD_GATEWAY);
    assert_eq!(failed.body["error"]["code"], "pricing_sync_failed");

    let after_fail = send(&app, get("/api/v1/usage/pricing", Some(&admin))).await;
    let fail_items = after_fail.body["items"].as_array().unwrap();
    assert!(
        fail_items
            .iter()
            .any(|it| it["model_id"] == "model-from-md" && it["source"] == "synced")
    );
    assert!(
        fail_items
            .iter()
            .any(|it| it["model_id"] == "gpt-5" && it["source"] == "custom")
    );
}
