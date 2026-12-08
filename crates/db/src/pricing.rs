use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "pricing_source", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum PricingSource {
    Custom,
    Synced,
}

#[derive(Debug, Clone, FromRow)]
pub struct ModelPricing {
    pub model_id: String,
    pub source: PricingSource,
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_read_per_m: Option<f64>,
    pub cache_write_per_m: Option<f64>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct PricingInput {
    pub model_id: String,
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_read_per_m: Option<f64>,
    pub cache_write_per_m: Option<f64>,
}

const COLUMNS: &str = "model_id, source, input_per_m, output_per_m, \
                       cache_read_per_m, cache_write_per_m, updated_at";

pub async fn list(pool: &PgPool) -> Result<Vec<ModelPricing>> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM model_pricing ORDER BY model_id, source"
    ))
    .fetch_all(pool)
    .await
}

pub async fn upsert_custom(pool: &PgPool, input: &PricingInput) -> Result<ModelPricing> {
    sqlx::query_as(&format!(
        "INSERT INTO model_pricing \
         (model_id, source, input_per_m, output_per_m, cache_read_per_m, cache_write_per_m) \
         VALUES ($1, 'custom', $2, $3, $4, $5) \
         ON CONFLICT (model_id, source) DO UPDATE SET \
             input_per_m = EXCLUDED.input_per_m, \
             output_per_m = EXCLUDED.output_per_m, \
             cache_read_per_m = EXCLUDED.cache_read_per_m, \
             cache_write_per_m = EXCLUDED.cache_write_per_m, \
             updated_at = now() \
         RETURNING {COLUMNS}"
    ))
    .bind(&input.model_id)
    .bind(input.input_per_m)
    .bind(input.output_per_m)
    .bind(input.cache_read_per_m)
    .bind(input.cache_write_per_m)
    .fetch_one(pool)
    .await
}

pub async fn delete_custom(pool: &PgPool, model_id: &str) -> Result<bool> {
    let res = sqlx::query("DELETE FROM model_pricing WHERE model_id = $1 AND source = 'custom'")
        .bind(model_id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

async fn upsert_synced_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[PricingInput],
) -> Result<usize> {
    if rows.is_empty() {
        return Ok(0);
    }
    let model_ids: Vec<&str> = rows.iter().map(|r| r.model_id.as_str()).collect();
    let inputs: Vec<f64> = rows.iter().map(|r| r.input_per_m).collect();
    let outputs: Vec<f64> = rows.iter().map(|r| r.output_per_m).collect();
    let cache_reads: Vec<Option<f64>> = rows.iter().map(|r| r.cache_read_per_m).collect();
    let cache_writes: Vec<Option<f64>> = rows.iter().map(|r| r.cache_write_per_m).collect();

    let res = sqlx::query(
        "INSERT INTO model_pricing \
         (model_id, source, input_per_m, output_per_m, cache_read_per_m, cache_write_per_m) \
         SELECT model_id, 'synced'::pricing_source, input_per_m, output_per_m, \
                cache_read_per_m, cache_write_per_m \
         FROM UNNEST($1::text[], $2::double precision[], $3::double precision[], \
                     $4::double precision[], $5::double precision[]) \
              AS t(model_id, input_per_m, output_per_m, cache_read_per_m, cache_write_per_m) \
         ON CONFLICT (model_id, source) DO UPDATE SET \
             input_per_m = EXCLUDED.input_per_m, \
             output_per_m = EXCLUDED.output_per_m, \
             cache_read_per_m = EXCLUDED.cache_read_per_m, \
             cache_write_per_m = EXCLUDED.cache_write_per_m, \
             updated_at = now()",
    )
    .bind(&model_ids)
    .bind(&inputs)
    .bind(&outputs)
    .bind(&cache_reads)
    .bind(&cache_writes)
    .execute(&mut **tx)
    .await?;

    Ok(usize::try_from(res.rows_affected()).unwrap_or(rows.len()))
}

pub async fn replace_synced(pool: &PgPool, rows: &[PricingInput]) -> Result<usize> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM model_pricing WHERE source = 'synced'")
        .execute(&mut *tx)
        .await?;
    let count = upsert_synced_in_tx(&mut tx, rows).await?;
    tx.commit().await?;
    Ok(count)
}

pub async fn upsert_synced(pool: &PgPool, rows: &[PricingInput]) -> Result<usize> {
    if rows.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    let count = upsert_synced_in_tx(&mut tx, rows).await?;
    tx.commit().await?;
    Ok(count)
}

pub async fn last_synced_at(pool: &PgPool) -> Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar("SELECT MAX(updated_at) FROM model_pricing WHERE source = 'synced'")
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(model_id: &str, input_per_m: f64, output_per_m: f64) -> PricingInput {
        PricingInput {
            model_id: model_id.to_string(),
            input_per_m,
            output_per_m,
            cache_read_per_m: None,
            cache_write_per_m: None,
        }
    }

    #[sqlx::test(migrations = "../../migrations")]
    async fn custom_and_synced_are_isolated_and_replace_keeps_custom(pool: PgPool) {
        assert_eq!(last_synced_at(&pool).await.unwrap(), None);

        let custom = upsert_custom(&pool, &input("gpt-5", 1.25, 10.0))
            .await
            .unwrap();
        assert_eq!(custom.source, PricingSource::Custom);
        assert_eq!(custom.input_per_m, 1.25);

        let synced_count = upsert_synced(
            &pool,
            &[
                input("gpt-5", 9.9, 9.9),
                input("claude-sonnet-4-5", 3.0, 15.0),
            ],
        )
        .await
        .unwrap();
        assert_eq!(synced_count, 2);

        let replaced = replace_synced(&pool, &[input("gemini-2.5-pro", 1.25, 10.0)])
            .await
            .unwrap();
        assert_eq!(replaced, 1);

        let rows = list(&pool).await.unwrap();
        assert!(rows.iter().any(|r| {
            r.model_id == "gpt-5" && r.source == PricingSource::Custom && r.input_per_m == 1.25
        }));
        assert!(
            !rows.iter().any(|r| {
                r.model_id == "claude-sonnet-4-5" && r.source == PricingSource::Synced
            })
        );
        assert!(
            !rows
                .iter()
                .any(|r| r.model_id == "gpt-5" && r.source == PricingSource::Synced)
        );
        assert!(
            rows.iter()
                .any(|r| { r.model_id == "gemini-2.5-pro" && r.source == PricingSource::Synced })
        );
        assert!(last_synced_at(&pool).await.unwrap().is_some());

        upsert_synced(&pool, &[input("claude-sonnet-4-5", 3.0, 15.0)])
            .await
            .unwrap();
        let rows = list(&pool).await.unwrap();
        assert!(
            rows.iter()
                .any(|r| { r.model_id == "gemini-2.5-pro" && r.source == PricingSource::Synced })
        );
        assert!(
            rows.iter().any(|r| {
                r.model_id == "claude-sonnet-4-5" && r.source == PricingSource::Synced
            })
        );

        assert!(delete_custom(&pool, "gpt-5").await.unwrap());
        assert!(!delete_custom(&pool, "gpt-5").await.unwrap());
    }
}
