use axum::{Json, Router, extract::State, routing::get};
use serde::Deserialize;

use crate::{auth::AdminUser, doctor::Report, error::ApiQuery, state::AppState};

pub fn routes() -> Router<AppState> {
    Router::new().route("/admin/doctor", get(run_doctor))
}

#[derive(Deserialize)]
struct DoctorQuery {
    /// `true` re-runs every check now instead of returning the cached report.
    #[serde(default)]
    fresh: bool,
}

/// Pengecekan yang sama dengan `adus doctor`; hanya membaca. Returns the cached report unless
/// `?fresh=true` or nothing is cached yet, in which case every check runs and the cache is replaced.
async fn run_doctor(
    _admin: AdminUser,
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<DoctorQuery>,
) -> Json<Report> {
    let cached = if query.fresh {
        None
    } else {
        state.doctor.get().await
    };
    match cached {
        Some(report) => Json(report),
        None => Json(state.doctor.refresh(&state).await),
    }
}
