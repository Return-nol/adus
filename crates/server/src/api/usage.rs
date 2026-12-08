use std::collections::HashMap;

use adus_db::{
    pricing::{self, PricingInput},
    usage::{self, BreakdownBy},
};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::{AdminUser, CurrentUser},
    error::{ApiError, ApiJson, ApiQuery},
    pricing::{
        PricingItem, PricingTable, SyncError, SyncReport, is_valid_rate, normalize_model_id,
    },
    state::AppState,
};

/// Rentang terpanjang yang boleh diminta (hari, inklusif).
const MAX_SPAN_DAYS: i64 = 366;
/// Rentang bawaan: 30 hari kalender UTC yang berakhir hari ini.
const DEFAULT_SPAN_DAYS: i64 = 30;
const MAX_MODEL_ID_CHARS: usize = 200;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/usage/daily", get(daily))
        .route("/usage/breakdown", get(breakdown))
        .route(
            "/usage/pricing",
            get(pricing_catalog)
                .put(upsert_pricing)
                .delete(delete_pricing),
        )
        .route("/usage/pricing/sync", post(sync_pricing))
}

#[derive(Deserialize)]
struct Range {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
}

#[derive(Deserialize)]
struct BreakdownQuery {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    by: BreakdownBy,
}

#[derive(Serialize)]
struct DailyUsageResponse {
    date: NaiveDate,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    calls: i64,
    failed_calls: i64,
    estimated_cost_usd: Option<f64>,
    unpriced_tokens: i64,
}

#[derive(Serialize)]
struct UsageBreakdownResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Uuid>,
    label: String,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    calls: i64,
    estimated_cost_usd: Option<f64>,
    unpriced_tokens: i64,
}

#[derive(Serialize)]
struct PricingCatalogResponse {
    last_synced_at: Option<DateTime<Utc>>,
    synced_count: usize,
    embedded_count: usize,
    items: Vec<PricingItem>,
}

#[derive(Deserialize)]
struct UpsertPricing {
    model_id: String,
    input_per_m: f64,
    output_per_m: f64,
    cache_read_per_m: Option<f64>,
    cache_write_per_m: Option<f64>,
}

#[derive(Deserialize)]
struct ModelIdQuery {
    model_id: String,
}

#[derive(Default)]
struct CostAccumulator {
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    calls: i64,
    failed_calls: i64,
    cost_usd: f64,
    priced_contributed: bool,
    unpriced_tokens: i64,
}

impl CostAccumulator {
    #[allow(clippy::too_many_arguments)]
    fn add_row(
        &mut self,
        table: &PricingTable,
        model: &str,
        input: i64,
        output: i64,
        cache_read: i64,
        cache_write: i64,
        calls: i64,
        failed_calls: i64,
    ) {
        self.input_tokens += input;
        self.output_tokens += output;
        self.cache_read_tokens += cache_read;
        self.cache_write_tokens += cache_write;
        self.calls += calls;
        self.failed_calls += failed_calls;

        match table.estimate_cost(model, input, output, cache_read, cache_write) {
            Some(cost) => {
                self.cost_usd += cost;
                self.priced_contributed = true;
            }
            None => {
                if input != 0 || output != 0 {
                    self.unpriced_tokens += input + output;
                }
            }
        }
    }

    fn estimated_cost_usd(&self) -> Option<f64> {
        if self.unpriced_tokens > 0 && !self.priced_contributed {
            None
        } else {
            Some(self.cost_usd)
        }
    }
}

/// Isi default, lalu tolak rentang terbalik atau terlalu panjang (422).
fn resolve(
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<(NaiveDate, NaiveDate), ApiError> {
    let to = to.unwrap_or_else(|| Utc::now().date_naive());
    let from = from.unwrap_or(to - Duration::days(DEFAULT_SPAN_DAYS - 1));
    if to < from {
        return Err(ApiError::validation("to must not be before from"));
    }
    if (to - from).num_days() + 1 > MAX_SPAN_DAYS {
        return Err(ApiError::validation("range must not exceed 366 days"));
    }
    Ok((from, to))
}

fn validate_model_id(raw: &str) -> Result<String, ApiError> {
    let normalized = normalize_model_id(raw);
    if normalized.is_empty() || normalized.chars().count() > MAX_MODEL_ID_CHARS {
        return Err(ApiError::validation(
            "model_id must be between 1 and 200 characters",
        ));
    }
    Ok(normalized)
}

async fn daily(
    _user: CurrentUser,
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<Range>,
) -> Result<Json<Vec<DailyUsageResponse>>, ApiError> {
    let (from, to) = resolve(q.from, q.to)?;
    let (rows, db_pricing) = tokio::try_join!(
        usage::daily_by_model(&state.db, from, to),
        pricing::list(&state.db),
    )?;
    let table = PricingTable::new(&db_pricing);

    let mut by_date: HashMap<NaiveDate, CostAccumulator> = HashMap::new();
    for r in rows {
        by_date.entry(r.date).or_default().add_row(
            &table,
            &r.model,
            r.input_tokens,
            r.output_tokens,
            r.cache_read_tokens,
            r.cache_write_tokens,
            r.calls,
            r.failed_calls,
        );
    }

    let days = (to - from).num_days() + 1;
    let mut out = Vec::with_capacity(usize::try_from(days).unwrap_or(0));
    let mut cur = from;
    while cur <= to {
        let acc = by_date.remove(&cur).unwrap_or_default();
        let estimated_cost_usd = acc.estimated_cost_usd();
        out.push(DailyUsageResponse {
            date: cur,
            input_tokens: acc.input_tokens,
            output_tokens: acc.output_tokens,
            cache_read_tokens: acc.cache_read_tokens,
            cache_write_tokens: acc.cache_write_tokens,
            calls: acc.calls,
            failed_calls: acc.failed_calls,
            estimated_cost_usd,
            unpriced_tokens: acc.unpriced_tokens,
        });
        cur += Duration::days(1);
    }
    Ok(Json(out))
}

async fn breakdown(
    _user: CurrentUser,
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<BreakdownQuery>,
) -> Result<Json<Vec<UsageBreakdownResponse>>, ApiError> {
    let (from, to) = resolve(q.from, q.to)?;
    let (rows, db_pricing) = tokio::try_join!(
        usage::breakdown_by_model(&state.db, q.by, from, to),
        pricing::list(&state.db),
    )?;
    let table = PricingTable::new(&db_pricing);

    let mut groups: HashMap<(Option<Uuid>, String), CostAccumulator> = HashMap::new();
    for r in rows {
        groups.entry((r.id, r.label)).or_default().add_row(
            &table,
            &r.model,
            r.input_tokens,
            r.output_tokens,
            r.cache_read_tokens,
            r.cache_write_tokens,
            r.calls,
            0,
        );
    }

    let mut out: Vec<UsageBreakdownResponse> = groups
        .into_iter()
        .map(|((id, label), acc)| {
            let estimated_cost_usd = acc.estimated_cost_usd();
            UsageBreakdownResponse {
                id,
                label,
                input_tokens: acc.input_tokens,
                output_tokens: acc.output_tokens,
                cache_read_tokens: acc.cache_read_tokens,
                cache_write_tokens: acc.cache_write_tokens,
                calls: acc.calls,
                estimated_cost_usd,
                unpriced_tokens: acc.unpriced_tokens,
            }
        })
        .collect();

    out.sort_by(|a, b| {
        let a_total = a.input_tokens + a.output_tokens;
        let b_total = b.input_tokens + b.output_tokens;
        b_total.cmp(&a_total).then_with(|| a.label.cmp(&b.label))
    });

    Ok(Json(out))
}

async fn pricing_catalog(
    _user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<PricingCatalogResponse>, ApiError> {
    let (db_rows, last_synced_at, used_models) = tokio::try_join!(
        pricing::list(&state.db),
        pricing::last_synced_at(&state.db),
        usage::used_models(&state.db),
    )?;
    let table = PricingTable::new(&db_rows);
    let items = table.catalog_items(&db_rows, &used_models);
    Ok(Json(PricingCatalogResponse {
        last_synced_at,
        synced_count: table.synced_count(),
        embedded_count: table.embedded_count(),
        items,
    }))
}

async fn upsert_pricing(
    _admin: AdminUser,
    State(state): State<AppState>,
    ApiJson(body): ApiJson<UpsertPricing>,
) -> Result<Json<PricingItem>, ApiError> {
    let model_id = validate_model_id(&body.model_id)?;
    if !is_valid_rate(body.input_per_m)
        || !is_valid_rate(body.output_per_m)
        || body.cache_read_per_m.is_some_and(|v| !is_valid_rate(v))
        || body.cache_write_per_m.is_some_and(|v| !is_valid_rate(v))
    {
        return Err(ApiError::validation(
            "pricing rates must be finite numbers between 0 and 10000",
        ));
    }

    let input = PricingInput {
        model_id: model_id.clone(),
        input_per_m: body.input_per_m,
        output_per_m: body.output_per_m,
        cache_read_per_m: body.cache_read_per_m,
        cache_write_per_m: body.cache_write_per_m,
    };
    pricing::upsert_custom(&state.db, &input).await?;

    let (db_rows, used_models) =
        tokio::try_join!(pricing::list(&state.db), usage::used_models(&state.db))?;
    let table = PricingTable::new(&db_rows);
    let item = table
        .catalog_items(&db_rows, &used_models)
        .into_iter()
        .find(|it| it.model_id == model_id)
        .ok_or_else(ApiError::internal)?;

    Ok(Json(item))
}

async fn delete_pricing(
    _admin: AdminUser,
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<ModelIdQuery>,
) -> Result<StatusCode, ApiError> {
    let model_id = validate_model_id(&q.model_id)?;
    if pricing::delete_custom(&state.db, &model_id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

async fn sync_pricing(
    _admin: AdminUser,
    State(state): State<AppState>,
) -> Result<Json<SyncReport>, ApiError> {
    match state.pricing.sync(&state.db).await {
        Ok(report) => Ok(Json(report)),
        Err(SyncError::InProgress) => Err(ApiError::conflict(
            "sync_in_progress",
            "pricing sync is already in progress",
        )),
        Err(SyncError::AllSourcesFailed(msg)) => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "pricing_sync_failed",
            msg,
        )),
        Err(SyncError::Db(e)) => Err(ApiError::from(e)),
    }
}
