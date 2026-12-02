use sqlx::PgPool;
use uuid::Uuid;

use crate::Result;

/// Cached requirements brief for a content hash, scoped by connection.
pub async fn get(
    pool: &PgPool,
    connection_id: Uuid,
    content_sha256: &str,
) -> Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT brief FROM requirement_briefs WHERE connection_id = $1 AND content_sha256 = $2",
    )
    .bind(connection_id)
    .bind(content_sha256)
    .fetch_optional(pool)
    .await
}

/// Stores a brief; the first writer wins on conflict.
pub async fn insert(
    pool: &PgPool,
    connection_id: Uuid,
    content_sha256: &str,
    brief: &str,
    model: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO requirement_briefs (connection_id, content_sha256, brief, model) \
         VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
    )
    .bind(connection_id)
    .bind(content_sha256)
    .bind(brief)
    .bind(model)
    .execute(pool)
    .await?;
    Ok(())
}
