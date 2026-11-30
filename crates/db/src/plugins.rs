//! Admin's on/off switch per optional plugin. Whether a plugin is installed is runtime state of
//! each process and is not stored here.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool};

use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct PluginRow {
    pub id: String,
    pub enabled: bool,
    pub updated_at: DateTime<Utc>,
}

pub async fn list(pool: &PgPool) -> Result<Vec<PluginRow>> {
    sqlx::query_as("SELECT id, enabled, updated_at FROM plugins ORDER BY id")
        .fetch_all(pool)
        .await
}

/// A plugin without a row counts as off.
pub async fn is_enabled(pool: &PgPool, id: &str) -> Result<bool> {
    let enabled: Option<bool> = sqlx::query_scalar("SELECT enabled FROM plugins WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(enabled.unwrap_or(false))
}

/// `None` when `id` has no row.
pub async fn set_enabled(pool: &PgPool, id: &str, enabled: bool) -> Result<Option<PluginRow>> {
    sqlx::query_as(
        "UPDATE plugins SET enabled = $2, updated_at = now() WHERE id = $1 \
         RETURNING id, enabled, updated_at",
    )
    .bind(id)
    .bind(enabled)
    .fetch_optional(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = "../../migrations")]
    async fn plugins_start_off_and_toggle(pool: PgPool) {
        assert!(!is_enabled(&pool, "codegraph").await.unwrap());
        assert!(!is_enabled(&pool, "nope").await.unwrap());

        let on = set_enabled(&pool, "codegraph", true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((on.id.as_str(), on.enabled), ("codegraph", true));
        assert!(is_enabled(&pool, "codegraph").await.unwrap());
        assert_eq!(list(&pool).await.unwrap(), vec![on]);

        let off = set_enabled(&pool, "codegraph", false)
            .await
            .unwrap()
            .unwrap();
        assert!(!off.enabled);
    }

    #[sqlx::test(migrations = "../../migrations")]
    async fn set_enabled_on_an_unknown_id_changes_nothing(pool: PgPool) {
        assert_eq!(set_enabled(&pool, "nope", true).await.unwrap(), None);
        assert_eq!(list(&pool).await.unwrap().len(), 1);
    }
}
