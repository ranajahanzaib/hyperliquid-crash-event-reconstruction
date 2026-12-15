use crate::{App, connect, data_error};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use crash_event_detection::{
    DetectionConfig, DetectionMode, EVENT_END_MS, EVENT_START_MS, detect,
    storage::load_observations,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetectionQuery {
    mode: Option<DetectionMode>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    as_of_ms: Option<i64>,
    market: Option<String>,
    lookback: Option<usize>,
    min_history: Option<usize>,
    return_z: Option<f64>,
    volume_z: Option<f64>,
    liquidation_z: Option<f64>,
    sync_drawdown_pct: Option<f64>,
    sync_fraction: Option<f64>,
    change_point_threshold: Option<f64>,
    change_point_drift: Option<f64>,
    sell_share: Option<f64>,
    sell_share_change: Option<f64>,
    stabilization_bars: Option<usize>,
    stabilization_return: Option<f64>,
    recovery_fraction: Option<f64>,
}

fn bad(message: impl AsRef<str>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":message.as_ref()})),
    )
        .into_response()
}

pub async fn detection(State(state): State<App>, Query(q): Query<DetectionQuery>) -> Response {
    let mode = q.mode.unwrap_or(DetectionMode::Retrospective);
    let from = q.from_ms.unwrap_or(EVENT_START_MS);
    let to = q.to_ms.unwrap_or(EVENT_END_MS);
    if from < EVENT_START_MS || to > EVENT_END_MS || from >= to {
        return bad("from_ms and to_ms must define a nonempty window inside the event day");
    }
    let cutoff = match (mode, q.as_of_ms) {
        (DetectionMode::PointInTime, Some(t)) if t > from && t <= to => t,
        (DetectionMode::PointInTime, _) => {
            return bad("point-in-time mode requires from_ms < as_of_ms <= to_ms");
        }
        (DetectionMode::Retrospective, Some(_)) => {
            return bad("as_of_ms is only accepted in point-in-time mode");
        }
        (DetectionMode::Retrospective, None) => to,
    };
    let mut config = DetectionConfig::default();
    if let Some(market) = q.market {
        config.market = market;
    }
    macro_rules! override_field {
        ($($field:ident),+ $(,)?) => { $(if let Some(value) = q.$field { config.$field = value; })+ };
    }
    override_field!(
        lookback,
        min_history,
        return_z,
        volume_z,
        liquidation_z,
        sync_drawdown_pct,
        sync_fraction,
        change_point_threshold,
        change_point_drift,
        sell_share,
        sell_share_change,
        stabilization_bars,
        stabilization_return,
        recovery_fraction
    );
    if let Err(error) = config.validate() {
        return bad(error);
    }
    let permit = state.permits.clone().acquire_owned().await.unwrap();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let c = connect(&state).map_err(|e| e.to_string())?;
        let observations = load_observations(&c, from, cutoff).map_err(|e| e.to_string())?;
        detect(&observations, config, mode, cutoff)
    })
    .await;
    match result {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(error)) => data_error(error).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":error.to_string()})),
        )
            .into_response(),
    }
}
