//! Optional plugins an admin switches on. The switch is stored in Postgres; install status is
//! runtime state of this process (`adus_plugins::registry::PluginRegistry`).

use adus_db::plugins::{self, PluginRow};
use adus_plugins::{
    catalog::PluginId,
    registry::{PluginRegistry, Trigger},
    status::PluginStatus,
};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AdminUser,
    error::{ApiError, ApiJson, ApiPath},
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/plugins", get(list))
        .route("/plugins/{id}", put(set_enabled))
}

#[derive(Serialize)]
struct PluginJson {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    enabled: bool,
    status: &'static str,
    /// The installed version, once the plugin is `ready`.
    version: Option<String>,
    /// Why the install failed; only for `failed`.
    error: Option<String>,
}

impl PluginJson {
    fn new(id: PluginId, enabled: bool, status: PluginStatus) -> PluginJson {
        let kind = status.kind();
        let (version, error) = match status {
            PluginStatus::Ready { version } => (Some(version), None),
            PluginStatus::Failed { reason } => (None, Some(reason)),
            PluginStatus::NotInstalled | PluginStatus::Installing => (None, None),
        };
        PluginJson {
            id: id.as_str(),
            name: id.name(),
            description: id.description(),
            enabled,
            status: kind,
            version,
            error,
        }
    }

    fn of(registry: &PluginRegistry, row: &PluginRow) -> Option<PluginJson> {
        let id = PluginId::parse(&row.id)?;
        Some(PluginJson::new(id, row.enabled, registry.status(id)))
    }
}

#[derive(Deserialize)]
struct SetEnabled {
    enabled: bool,
}

/// `GET /plugins`: every catalog entry the database knows, with this process's install status.
async fn list(
    _admin: AdminUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<PluginJson>>, ApiError> {
    let rows = plugins::list(&state.db)
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(
        rows.iter()
            .filter_map(|row| PluginJson::of(&state.plugins, row))
            .collect(),
    ))
}

/// `PUT /plugins/{id}`: turning a plugin on starts its install here when it is not ready;
/// turning it off only stores the switch (installed files stay on disk).
async fn set_enabled(
    _admin: AdminUser,
    State(state): State<AppState>,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<SetEnabled>,
) -> Result<Json<PluginJson>, ApiError> {
    let plugin = PluginId::parse(&id).ok_or_else(ApiError::not_found)?;
    let row = plugins::set_enabled(&state.db, plugin.as_str(), body.enabled)
        .await
        .map_err(|_| ApiError::internal())?
        .ok_or_else(ApiError::not_found)?;
    if row.enabled {
        state.plugins.reconcile(plugin, true, Trigger::Toggle);
    }
    Ok(Json(PluginJson::new(
        plugin,
        row.enabled,
        state.plugins.status(plugin),
    )))
}
