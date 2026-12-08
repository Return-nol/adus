use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use adus_db::pricing::{ModelPricing, PricingInput, PricingSource};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

pub const MODELS_DEV_URL: &str = "https://models.dev/api.json";
pub const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1/models";
pub const MAX_RATE_PER_M: f64 = 10_000.0;
const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;
const CANONICAL_PROVIDERS: &[&str] = &[
    "openai",
    "anthropic",
    "google",
    "deepseek",
    "xai",
    "mistral",
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_read_per_m: Option<f64>,
    pub cache_write_per_m: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateSource {
    Custom,
    Synced,
    Embedded,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResolvedRate {
    pub rate: Rate,
    pub source: RateSource,
}

#[derive(Debug, Clone, Serialize)]
pub struct PricingItem {
    pub model_id: String,
    pub in_use: bool,
    pub effective: Option<Rate>,
    pub source: Option<RateSource>,
    pub default_rate: Option<Rate>,
    pub updated_at: Option<DateTime<Utc>>,
}

/// Normalize a model identifier for lookup and storage:
/// trim whitespace, lowercase, and strip a leading `models/` prefix.
pub fn normalize_model_id(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    trimmed
        .strip_prefix("models/")
        .unwrap_or(&trimmed)
        .to_string()
}

pub fn is_valid_rate(v: f64) -> bool {
    v.is_finite() && (0.0..=MAX_RATE_PER_M).contains(&v)
}

fn embedded_catalog() -> &'static HashMap<String, Rate> {
    static CATALOG: OnceLock<HashMap<String, Rate>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let raw: HashMap<String, Rate> =
            serde_json::from_str(include_str!("pricing_catalog.json")).unwrap_or_default();
        raw.into_iter()
            .filter(|(_, r)| {
                is_valid_rate(r.input_per_m)
                    && is_valid_rate(r.output_per_m)
                    && r.cache_read_per_m.is_none_or(is_valid_rate)
                    && r.cache_write_per_m.is_none_or(is_valid_rate)
            })
            .map(|(k, r)| (normalize_model_id(&k), r))
            .collect()
    })
}

pub struct PricingTable {
    custom: HashMap<String, Rate>,
    synced: HashMap<String, Rate>,
    embedded: &'static HashMap<String, Rate>,
}

impl PricingTable {
    pub fn new(db_rows: &[ModelPricing]) -> Self {
        let mut custom = HashMap::new();
        let mut synced = HashMap::new();
        for row in db_rows {
            let rate = Rate {
                input_per_m: row.input_per_m,
                output_per_m: row.output_per_m,
                cache_read_per_m: row.cache_read_per_m,
                cache_write_per_m: row.cache_write_per_m,
            };
            let key = normalize_model_id(&row.model_id);
            match row.source {
                PricingSource::Custom => {
                    custom.insert(key, rate);
                }
                PricingSource::Synced => {
                    synced.insert(key, rate);
                }
            }
        }
        Self {
            custom,
            synced,
            embedded: embedded_catalog(),
        }
    }

    pub fn resolve(&self, model: &str) -> Option<ResolvedRate> {
        let candidates = lookup_candidates(model);
        if let Some(rate) = resolve_in_map(&self.custom, &candidates) {
            return Some(ResolvedRate {
                rate,
                source: RateSource::Custom,
            });
        }
        self.resolve_default_candidates(&candidates)
    }

    pub fn default_rate(&self, model: &str) -> Option<ResolvedRate> {
        let candidates = lookup_candidates(model);
        self.resolve_default_candidates(&candidates)
    }

    fn resolve_default_candidates(&self, candidates: &[String]) -> Option<ResolvedRate> {
        if let Some(rate) = resolve_in_map(&self.synced, candidates) {
            return Some(ResolvedRate {
                rate,
                source: RateSource::Synced,
            });
        }
        if let Some(rate) = resolve_in_map(self.embedded, candidates) {
            return Some(ResolvedRate {
                rate,
                source: RateSource::Embedded,
            });
        }
        None
    }

    pub fn estimate_cost(
        &self,
        model: &str,
        input: i64,
        output: i64,
        cache_read: i64,
        cache_write: i64,
    ) -> Option<f64> {
        let resolved = self.resolve(model)?;
        let rate = resolved.rate;
        let cached = cache_read.max(0).saturating_add(cache_write.max(0));
        let uncached_input = input.max(0).saturating_sub(cached).max(0) as f64;
        let cache_read_tokens = cache_read.max(0) as f64;
        let cache_write_tokens = cache_write.max(0) as f64;
        let output_tokens = output.max(0) as f64;

        let cache_read_rate = rate.cache_read_per_m.unwrap_or(rate.input_per_m);
        let cache_write_rate = rate.cache_write_per_m.unwrap_or(rate.input_per_m);

        let cost = (uncached_input * rate.input_per_m
            + cache_read_tokens * cache_read_rate
            + cache_write_tokens * cache_write_rate
            + output_tokens * rate.output_per_m)
            / 1_000_000.0;

        Some(cost)
    }

    pub fn catalog_items(
        &self,
        db_rows: &[ModelPricing],
        used_models: &[String],
    ) -> Vec<PricingItem> {
        let mut used_set = HashSet::new();
        let mut all_ids = BTreeSet::new();

        for m in used_models {
            let norm = normalize_model_id(m);
            if !norm.is_empty() {
                used_set.insert(norm.clone());
                all_ids.insert(norm);
            }
        }

        let mut custom_updated = HashMap::new();
        let mut synced_updated = HashMap::new();
        for row in db_rows {
            let norm = normalize_model_id(&row.model_id);
            all_ids.insert(norm.clone());
            match row.source {
                PricingSource::Custom => {
                    custom_updated.insert(norm, row.updated_at);
                }
                PricingSource::Synced => {
                    synced_updated.insert(norm, row.updated_at);
                }
            }
        }

        for key in self.embedded.keys() {
            all_ids.insert(key.clone());
        }

        all_ids
            .into_iter()
            .map(|model_id| {
                let in_use = used_set.contains(&model_id);
                let resolved = self.resolve(&model_id);
                let effective = resolved.map(|r| r.rate);
                let source = resolved.map(|r| r.source);
                let default_rate = if source == Some(RateSource::Custom) {
                    self.default_rate(&model_id).map(|r| r.rate)
                } else {
                    None
                };
                let updated_at = match source {
                    Some(RateSource::Custom) => custom_updated.get(&model_id).copied(),
                    Some(RateSource::Synced) => synced_updated.get(&model_id).copied(),
                    _ => None,
                };
                PricingItem {
                    model_id,
                    in_use,
                    effective,
                    source,
                    default_rate,
                    updated_at,
                }
            })
            .collect()
    }

    pub fn embedded_count(&self) -> usize {
        self.embedded.len()
    }

    pub fn synced_count(&self) -> usize {
        self.synced.len()
    }
}

fn resolve_in_map(map: &HashMap<String, Rate>, candidates: &[String]) -> Option<Rate> {
    candidates.iter().find_map(|c| map.get(c).copied())
}

fn lookup_candidates(raw: &str) -> Vec<String> {
    let norm = normalize_model_id(raw);
    if norm.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(6);
    push_unique(&mut out, norm.clone());

    // Step 2: strip trailing dated snapshot (-YYYY-MM-DD or -YYYYMMDD)
    let undated = strip_date_suffix(&norm);
    if undated != norm {
        push_unique(&mut out, undated.to_string());
    }

    // Step 3: strip provider/ prefix and normalize minor version . <-> -
    for variant in minor_version_variants(undated) {
        push_unique(&mut out, variant);
    }
    if let Some((_, bare)) = undated.split_once('/') {
        push_unique(&mut out, bare.to_string());
        for variant in minor_version_variants(bare) {
            push_unique(&mut out, variant);
        }
    }

    out
}

fn push_unique(out: &mut Vec<String>, val: String) {
    if !out.contains(&val) {
        out.push(val);
    }
}

fn strip_date_suffix(s: &str) -> &str {
    let b = s.as_bytes();
    // -YYYY-MM-DD (11 bytes)
    if b.len() > 11
        && b[b.len() - 11] == b'-'
        && b[b.len() - 10..b.len() - 6].iter().all(u8::is_ascii_digit)
        && b[b.len() - 6] == b'-'
        && b[b.len() - 5..b.len() - 3].iter().all(u8::is_ascii_digit)
        && b[b.len() - 3] == b'-'
        && b[b.len() - 2..].iter().all(u8::is_ascii_digit)
    {
        return &s[..b.len() - 11];
    }
    // -YYYYMMDD (9 bytes)
    if b.len() > 9 && b[b.len() - 9] == b'-' && b[b.len() - 8..].iter().all(u8::is_ascii_digit) {
        return &s[..b.len() - 9];
    }
    s
}

fn minor_version_variants(s: &str) -> [String; 2] {
    [
        swap_between_digits(s, '.', '-'),
        swap_between_digits(s, '-', '.'),
    ]
}

fn swap_between_digits(s: &str, from: char, to: char) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == from
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
        {
            out.push(to);
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncSourceStatus {
    pub ok: bool,
    pub count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncReport {
    pub models_dev: SyncSourceStatus,
    pub openrouter: SyncSourceStatus,
    pub total_synced: usize,
}

#[derive(Debug)]
pub enum SyncError {
    InProgress,
    AllSourcesFailed(String),
    Db(sqlx::Error),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InProgress => write!(f, "pricing sync is already in progress"),
            Self::AllSourcesFailed(msg) => write!(f, "all pricing sources failed: {msg}"),
            Self::Db(err) => write!(f, "database error during pricing sync: {err}"),
        }
    }
}

impl std::error::Error for SyncError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(err) => Some(err),
            _ => None,
        }
    }
}

impl From<sqlx::Error> for SyncError {
    fn from(err: sqlx::Error) -> Self {
        Self::Db(err)
    }
}

struct InFlightGuard(Arc<AtomicBool>);

impl InFlightGuard {
    fn acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(Arc::clone(flag)))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct PricingSync {
    in_flight: Arc<AtomicBool>,
    http: reqwest::Client,
    models_dev_url: String,
    openrouter_url: String,
}

impl Default for PricingSync {
    fn default() -> Self {
        let http = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::limited(3))
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            in_flight: Arc::new(AtomicBool::new(false)),
            http,
            models_dev_url: MODELS_DEV_URL.to_string(),
            openrouter_url: OPENROUTER_URL.to_string(),
        }
    }
}

impl PricingSync {
    pub fn with_urls(models_dev_url: String, openrouter_url: String) -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(3))
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            in_flight: Arc::new(AtomicBool::new(false)),
            http,
            models_dev_url,
            openrouter_url,
        }
    }

    pub async fn sync(&self, db: &PgPool) -> Result<SyncReport, SyncError> {
        let _guard = InFlightGuard::acquire(&self.in_flight).ok_or(SyncError::InProgress)?;

        let (md_res, or_res) = tokio::join!(
            fetch_and_parse(&self.http, &self.models_dev_url, parse_models_dev),
            fetch_and_parse(&self.http, &self.openrouter_url, parse_openrouter),
        );

        let (md_status, md_rows) = split_source_result(md_res);
        let (or_status, or_rows) = split_source_result(or_res);

        let total_synced = match (md_rows, or_rows) {
            (Some(md), Some(or)) => {
                // OpenRouter is authoritative for provider/model slugs when both provide the same key.
                let merged = dedup_inputs(md.into_iter().chain(or));
                adus_db::pricing::replace_synced(db, &merged).await?;
                merged.len()
            }
            (Some(rows), None) | (None, Some(rows)) => {
                let deduped = dedup_inputs(rows);
                adus_db::pricing::upsert_synced(db, &deduped).await?;
                deduped.len()
            }
            (None, None) => {
                let md_err = md_status.error.as_deref().unwrap_or("unknown error");
                let or_err = or_status.error.as_deref().unwrap_or("unknown error");
                return Err(SyncError::AllSourcesFailed(format!(
                    "models.dev: {md_err}; openrouter: {or_err}"
                )));
            }
        };

        Ok(SyncReport {
            models_dev: md_status,
            openrouter: or_status,
            total_synced,
        })
    }
}

fn split_source_result(
    res: Result<Vec<PricingInput>, String>,
) -> (SyncSourceStatus, Option<Vec<PricingInput>>) {
    match res {
        Ok(rows) => (
            SyncSourceStatus {
                ok: true,
                count: rows.len(),
                error: None,
            },
            Some(rows),
        ),
        Err(err) => (
            SyncSourceStatus {
                ok: false,
                count: 0,
                error: Some(err),
            },
            None,
        ),
    }
}

fn dedup_inputs(rows: impl IntoIterator<Item = PricingInput>) -> Vec<PricingInput> {
    let mut map = HashMap::new();
    for row in rows {
        map.insert(row.model_id.clone(), row);
    }
    map.into_values().collect()
}

async fn fetch_and_parse(
    http: &reqwest::Client,
    url: &str,
    parser: fn(&[u8]) -> Result<Vec<PricingInput>, String>,
) -> Result<Vec<PricingInput>, String> {
    let resp = http.get(url).send().await.map_err(|e| e.to_string())?;
    let bytes = read_capped(resp, MAX_BODY_BYTES).await?;
    parser(&bytes)
}

pub async fn read_capped(mut resp: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    if resp.content_length().is_some_and(|len| len > limit as u64) {
        return Err(format!("response body exceeds {limit} bytes"));
    }

    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if buf.len().saturating_add(chunk.len()) > limit {
            return Err(format!("response body exceeds {limit} bytes"));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

#[derive(Deserialize)]
struct ModelsDevProvider {
    #[serde(default)]
    models: BTreeMap<String, ModelsDevModel>,
}

#[derive(Deserialize)]
struct ModelsDevModel {
    cost: Option<ModelsDevCost>,
}

#[derive(Deserialize)]
struct ModelsDevCost {
    input: Option<f64>,
    output: Option<f64>,
    cache_read: Option<f64>,
    cache_write: Option<f64>,
}

struct ModelsDevCandidate {
    tier: u8,
    input: f64,
    output: f64,
    provider_id: String,
}

fn is_better_candidate(cand: &ModelsDevCandidate, existing: &ModelsDevCandidate) -> bool {
    cand.tier
        .cmp(&existing.tier)
        .then_with(|| (cand.input + cand.output).total_cmp(&(existing.input + existing.output)))
        .then_with(|| cand.input.total_cmp(&existing.input))
        .then_with(|| cand.output.total_cmp(&existing.output))
        .then_with(|| cand.provider_id.cmp(&existing.provider_id))
        == std::cmp::Ordering::Less
}

pub fn parse_models_dev(bytes: &[u8]) -> Result<Vec<PricingInput>, String> {
    let providers: BTreeMap<String, ModelsDevProvider> =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid models.dev JSON: {e}"))?;

    let mut entries: BTreeMap<String, (ModelsDevCandidate, PricingInput)> = BTreeMap::new();

    for (provider_id, provider) in providers {
        let provider_lower = provider_id.to_ascii_lowercase();
        let is_canonical = CANONICAL_PROVIDERS.contains(&provider_lower.as_str());
        for (model_key, model) in provider.models {
            let Some(cost) = model.cost else {
                continue;
            };
            let (Some(input), Some(output)) = (cost.input, cost.output) else {
                continue;
            };
            if !is_valid_rate(input) || !is_valid_rate(output) {
                continue;
            }
            if cost.cache_read.is_some_and(|v| !is_valid_rate(v))
                || cost.cache_write.is_some_and(|v| !is_valid_rate(v))
            {
                continue;
            }

            let model_id = normalize_model_id(&model_key);
            if model_id.is_empty() {
                continue;
            }

            let tier = if is_canonical {
                0
            } else if input > 0.0 || output > 0.0 || model_id.ends_with(":free") {
                1
            } else {
                2
            };
            let candidate = ModelsDevCandidate {
                tier,
                input,
                output,
                provider_id: provider_lower.clone(),
            };
            let input_row = PricingInput {
                model_id: model_id.clone(),
                input_per_m: input,
                output_per_m: output,
                cache_read_per_m: cost.cache_read,
                cache_write_per_m: cost.cache_write,
            };

            match entries.get(&model_id) {
                None => {
                    entries.insert(model_id, (candidate, input_row));
                }
                Some((existing, _)) if is_better_candidate(&candidate, existing) => {
                    entries.insert(model_id, (candidate, input_row));
                }
                _ => {}
            }
        }
    }

    if entries.is_empty() {
        return Err("models.dev returned 0 valid entries".to_string());
    }

    Ok(entries.into_values().map(|(_, v)| v).collect())
}

#[derive(Deserialize)]
struct OpenRouterResponse {
    data: Vec<OpenRouterModel>,
}

#[derive(Deserialize)]
struct OpenRouterModel {
    id: String,
    pricing: Option<OpenRouterPricing>,
}

#[derive(Deserialize)]
struct OpenRouterPricing {
    prompt: Option<serde_json::Value>,
    completion: Option<serde_json::Value>,
    input_cache_read: Option<serde_json::Value>,
    input_cache_write: Option<serde_json::Value>,
}

fn parse_per_token_to_per_m(val: &serde_json::Value) -> Option<f64> {
    let per_token = match val {
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok()?,
        serde_json::Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    if !per_token.is_finite() || per_token < 0.0 {
        return None;
    }
    let per_m = per_token * 1_000_000.0;
    is_valid_rate(per_m).then_some(per_m)
}

fn parse_optional_per_m(val: Option<&serde_json::Value>) -> Result<Option<f64>, ()> {
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => parse_per_token_to_per_m(v).map(Some).ok_or(()),
    }
}

pub fn parse_openrouter(bytes: &[u8]) -> Result<Vec<PricingInput>, String> {
    let resp: OpenRouterResponse =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid openrouter JSON: {e}"))?;

    let mut entries: HashMap<String, PricingInput> = HashMap::new();
    for model in resp.data {
        let Some(pricing) = model.pricing else {
            continue;
        };
        let Some(input_per_m) = pricing.prompt.as_ref().and_then(parse_per_token_to_per_m) else {
            continue;
        };
        let Some(output_per_m) = pricing
            .completion
            .as_ref()
            .and_then(parse_per_token_to_per_m)
        else {
            continue;
        };
        let Ok(cache_read_per_m) = parse_optional_per_m(pricing.input_cache_read.as_ref()) else {
            continue;
        };
        let Ok(cache_write_per_m) = parse_optional_per_m(pricing.input_cache_write.as_ref()) else {
            continue;
        };

        let model_id = normalize_model_id(&model.id);
        if model_id.is_empty() {
            continue;
        }

        entries.insert(
            model_id.clone(),
            PricingInput {
                model_id,
                input_per_m,
                output_per_m,
                cache_read_per_m,
                cache_write_per_m,
            },
        );
    }

    if entries.is_empty() {
        return Err("openrouter returned 0 valid entries".to_string());
    }

    Ok(entries.into_values().collect())
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use adus_db::pricing::{ModelPricing, PricingSource};

    fn db_row(
        model_id: &str,
        source: PricingSource,
        input_per_m: f64,
        output_per_m: f64,
        cache_read_per_m: Option<f64>,
        cache_write_per_m: Option<f64>,
    ) -> ModelPricing {
        ModelPricing {
            model_id: model_id.to_string(),
            source,
            input_per_m,
            output_per_m,
            cache_read_per_m,
            cache_write_per_m,
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn embedded_catalog_parses_and_stays_within_bounds() {
        let table = PricingTable::new(&[]);
        assert!(table.embedded_count() >= 15);
        assert_eq!(table.synced_count(), 0);

        let items = table.catalog_items(&[], &[]);
        assert_eq!(items.len(), table.embedded_count());
        for item in items {
            let rate = item.effective.expect("embedded item must have rate");
            assert!(rate.input_per_m.is_finite() && (0.0..=10_000.0).contains(&rate.input_per_m));
            assert!(rate.output_per_m.is_finite() && (0.0..=10_000.0).contains(&rate.output_per_m));
            if let Some(cr) = rate.cache_read_per_m {
                assert!(cr.is_finite() && (0.0..=10_000.0).contains(&cr));
            }
            if let Some(cw) = rate.cache_write_per_m {
                assert!(cw.is_finite() && (0.0..=10_000.0).contains(&cw));
            }
        }
    }

    #[test]
    fn precedence_and_normalization_and_free_suffix() {
        let rows = vec![
            db_row("gpt-5", PricingSource::Synced, 2.0, 12.0, None, None),
            db_row("gpt-5", PricingSource::Custom, 9.0, 19.0, None, None),
            db_row(
                "claude-sonnet-4-5",
                PricingSource::Synced,
                3.0,
                15.0,
                Some(0.3),
                Some(3.75),
            ),
            db_row(
                "qwen/qwen3-coder:free",
                PricingSource::Synced,
                0.0,
                0.0,
                None,
                None,
            ),
        ];
        let table = PricingTable::new(&rows);

        // Custom overrides synced and embedded
        let gpt5 = table.resolve("gpt-5").expect("gpt-5 should resolve");
        assert_eq!(gpt5.source, RateSource::Custom);
        assert_eq!(gpt5.rate.input_per_m, 9.0);

        // default_rate ignores custom and falls back to synced
        let gpt5_default = table.default_rate("gpt-5").expect("gpt-5 default");
        assert_eq!(gpt5_default.source, RateSource::Synced);
        assert_eq!(gpt5_default.rate.input_per_m, 2.0);

        // Normalization: models/ prefix, dated suffix, provider/ prefix, . <-> -
        let gem = table
            .resolve("  Models/Gemini-2.5-Pro ")
            .expect("gemini should resolve");
        assert_eq!(gem.source, RateSource::Embedded);

        let claude_dated = table
            .resolve("claude-sonnet-4-5-20250929")
            .expect("dated claude should resolve");
        assert_eq!(claude_dated.source, RateSource::Synced);
        assert_eq!(claude_dated.rate.input_per_m, 3.0);

        let gpt5_dated = table
            .resolve("openai/gpt-5-2025-08-07")
            .expect("provider/dated gpt-5 should resolve");
        assert_eq!(gpt5_dated.source, RateSource::Custom);
        assert_eq!(gpt5_dated.rate.input_per_m, 9.0);

        let claude_dot = table
            .resolve("anthropic/claude-sonnet-4.5")
            .expect("dot version should match dash version");
        assert_eq!(claude_dot.source, RateSource::Synced);

        // :free must never fall back to paid model
        assert!(table.resolve("anthropic/claude-sonnet-4.5:free").is_none());
        let free_model = table
            .resolve("qwen/qwen3-coder:free")
            .expect("explicit :free should resolve");
        assert_eq!(free_model.rate.input_per_m, 0.0);
    }

    #[test]
    fn cost_math_handles_cache_fallback_and_clamping() {
        let rows = vec![
            db_row(
                "with-cache",
                PricingSource::Custom,
                10.0,
                20.0,
                Some(1.0),
                Some(12.5),
            ),
            db_row(
                "no-cache-rates",
                PricingSource::Custom,
                10.0,
                20.0,
                None,
                None,
            ),
            db_row("free-local", PricingSource::Custom, 0.0, 0.0, None, None),
        ];
        let table = PricingTable::new(&rows);

        // 1M input (200k cache_read, 100k cache_write -> 700k uncached), 500k output
        let cost = table
            .estimate_cost("with-cache", 1_000_000, 500_000, 200_000, 100_000)
            .expect("priced");
        let expected = 0.7 * 10.0 + 0.2 * 1.0 + 0.1 * 12.5 + 0.5 * 20.0;
        assert!((cost - expected).abs() < 1e-9);

        // None cache rates fall back to input_per_m
        let fallback_cost = table
            .estimate_cost("no-cache-rates", 1_000_000, 500_000, 200_000, 100_000)
            .expect("priced");
        let expected_fallback = 1.0 * 10.0 + 0.5 * 20.0;
        assert!((fallback_cost - expected_fallback).abs() < 1e-9);

        // Cache overflow clamps uncached_input to 0
        let clamped_cost = table
            .estimate_cost("with-cache", 100_000, 0, 200_000, 100_000)
            .expect("priced");
        let expected_clamped = 0.2 * 1.0 + 0.1 * 12.5;
        assert!((clamped_cost - expected_clamped).abs() < 1e-9);

        // $0 model returns Some(0.0)
        assert_eq!(
            table.estimate_cost("free-local", 500_000, 250_000, 0, 0),
            Some(0.0)
        );
        // Unpriced model returns None
        assert_eq!(table.estimate_cost("unknown-model", 100, 50, 0, 0), None);
    }

    #[test]
    fn parsers_skip_invalid_entries_and_prefer_canonical_providers() {
        let models_dev_json = serde_json::json!({
            "third-party-proxy": {
                "models": {
                    "gpt-5": { "cost": { "input": 0.01, "output": 0.01 } },
                    "proxy-only": { "cost": { "input": 1.0, "output": 2.0 } },
                    "bad-neg": { "cost": { "input": -1.0, "output": 2.0 } },
                    "bad-huge": { "cost": { "input": 10001.0, "output": 2.0 } }
                }
            },
            "alpha-expensive": {
                "models": {
                    "deepseek-ai/deepseek-v4.1-flash-1017": { "cost": { "input": 0.20, "output": 0.80 } }
                }
            },
            "beta-free-preview": {
                "models": {
                    "deepseek-ai/deepseek-v4.1-flash-1017": { "cost": { "input": 0.0, "output": 0.0 } },
                    "deepseek-ai/deepseek-v4.1-flash-1017:free": { "cost": { "input": 0.0, "output": 0.0 } }
                }
            },
            "zeta-cheap": {
                "models": {
                    "deepseek-ai/deepseek-v4.1-flash-1017": {
                        "cost": { "input": 0.064, "output": 0.24, "cache_read": 0.0012 }
                    }
                }
            },
            "openai": {
                "models": {
                    "gpt-5": { "cost": { "input": 1.25, "output": 10.0, "cache_read": 0.125 } }
                }
            }
        });
        let parsed_md =
            parse_models_dev(models_dev_json.to_string().as_bytes()).expect("should parse");
        assert_eq!(parsed_md.len(), 4);
        let gpt5 = parsed_md
            .iter()
            .find(|r| r.model_id == "gpt-5")
            .expect("gpt-5 present");
        assert_eq!(gpt5.input_per_m, 1.25);
        assert_eq!(gpt5.cache_read_per_m, Some(0.125));

        let deepseek_paid = parsed_md
            .iter()
            .find(|r| r.model_id == "deepseek-ai/deepseek-v4.1-flash-1017")
            .expect("deepseek paid present");
        assert_eq!(deepseek_paid.input_per_m, 0.064);
        assert_eq!(deepseek_paid.output_per_m, 0.24);
        assert_eq!(deepseek_paid.cache_read_per_m, Some(0.0012));

        let deepseek_free = parsed_md
            .iter()
            .find(|r| r.model_id == "deepseek-ai/deepseek-v4.1-flash-1017:free")
            .expect("deepseek free present");
        assert_eq!(deepseek_free.input_per_m, 0.0);
        assert_eq!(deepseek_free.output_per_m, 0.0);

        let openrouter_json = serde_json::json!({
            "data": [
                {
                    "id": "anthropic/claude-sonnet-4.5",
                    "pricing": {
                        "prompt": "0.000003",
                        "completion": "0.000015",
                        "input_cache_read": "0.0000003",
                        "input_cache_write": "0.00000375"
                    }
                },
                {
                    "id": "meta-llama/llama-4-scout:free",
                    "pricing": {
                        "prompt": "0",
                        "completion": "0"
                    }
                },
                {
                    "id": "openrouter/auto",
                    "pricing": {
                        "prompt": "-1",
                        "completion": "-1"
                    }
                },
                {
                    "id": "too-expensive/model",
                    "pricing": {
                        "prompt": "0.02",
                        "completion": "0.02"
                    }
                }
            ]
        });
        let parsed_or =
            parse_openrouter(openrouter_json.to_string().as_bytes()).expect("should parse");
        assert_eq!(parsed_or.len(), 2);
        let claude = parsed_or
            .iter()
            .find(|r| r.model_id == "anthropic/claude-sonnet-4.5")
            .expect("claude present");
        assert!((claude.input_per_m - 3.0).abs() < 1e-9);
        assert!((claude.output_per_m - 15.0).abs() < 1e-9);
        assert!((claude.cache_read_per_m.unwrap() - 0.3).abs() < 1e-9);
        assert!((claude.cache_write_per_m.unwrap() - 3.75).abs() < 1e-9);

        let free = parsed_or
            .iter()
            .find(|r| r.model_id == "meta-llama/llama-4-scout:free")
            .expect("free slug preserved");
        assert_eq!(free.input_per_m, 0.0);
    }
}
