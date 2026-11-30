pub mod admin;
pub mod ai;
pub mod connections;
pub mod memories;
pub mod plugins;
pub mod repositories;
pub mod reviews;
pub mod rules;
pub mod settings;
pub mod usage;
pub mod users;

use axum::Router;

use crate::state::AppState;

/// Semua route dashboard di bawah `/api/v1` (selain auth).
pub fn routes() -> Router<AppState> {
    Router::new()
        .merge(admin::routes())
        .merge(users::routes())
        .merge(ai::routes())
        .merge(settings::routes())
        .merge(usage::routes())
        .merge(connections::routes())
        .merge(repositories::routes())
        .merge(rules::routes())
        .merge(memories::routes())
        .merge(plugins::routes())
        .merge(reviews::routes())
}
