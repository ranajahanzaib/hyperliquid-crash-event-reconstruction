//! HTTP response contracts and bounded read-only database connections.
use crate::App;
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use duckdb::Connection;
use serde_json::{Value, json};
use std::{ops::Deref, sync::mpsc, time::Duration};

pub struct TimedConnection {
    connection: Connection,
    cancel: mpsc::Sender<()>,
}
impl Deref for TimedConnection {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        &self.connection
    }
}
impl Drop for TimedConnection {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
    }
}

pub fn connect(state: &App) -> duckdb::Result<TimedConnection> {
    let connection = crash_storage::read_only(&state.db)?;
    Ok(TimedConnection::new(connection, state.query_timeout))
}

impl TimedConnection {
    fn new(connection: Connection, timeout: Duration) -> Self {
        let interrupt = connection.interrupt_handle();
        let (cancel, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            if matches!(
                receiver.recv_timeout(timeout),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                loop {
                    interrupt.interrupt();
                    if !matches!(
                        receiver.recv_timeout(Duration::from_millis(50)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            }
        });
        TimedConnection { connection, cancel }
    }
}

pub fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(crate::schemas::ErrorBody {
            error: message.into(),
            code: code.into(),
            status: status.as_u16(),
            message: message.into(),
        }),
    )
        .into_response()
}

fn bound(query: Option<&str>, name: &str) -> Option<i64> {
    query?
        .split('&')
        .filter_map(|part| part.split_once('='))
        .find(|(key, _)| *key == name)
        .and_then(|(_, value)| value.parse().ok())
}

pub async fn contract(State(state): State<App>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let query = request.uri().query().map(str::to_owned);
    if path.starts_with("/api/v1/")
        && let (Some(from), Some(to)) = (
            bound(query.as_deref(), "from_ms"),
            bound(query.as_deref(), "to_ms"),
        )
        && (to <= from || i128::from(to) - i128::from(from) > 86_400_000)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_window",
            "Time bounds must be increasing and span at most 24 hours.",
        );
    }
    let response = match tokio::time::timeout(
        state.query_timeout + Duration::from_secs(1),
        next.run(request),
    )
    .await
    {
        Ok(response) => response,
        Err(_) => {
            return error_response(
                StatusCode::GATEWAY_TIMEOUT,
                "query_timeout",
                "The request exceeded the query time limit.",
            );
        }
    };
    if !path.starts_with("/api/v1/")
        || matches!(path.as_str(), "/api/v1/openapi.json" | "/api/v1/docs")
    {
        return response;
    }
    let status = response.status();
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !is_json && status.is_success() {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let bytes = match to_bytes(body, 64 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "response_too_large",
                "Response exceeded the supported size.",
            );
        }
    };
    let parsed = serde_json::from_slice::<Value>(&bytes);
    let mut value = match parsed {
        Ok(value) => value,
        Err(_) if status.is_client_error() || status.is_server_error() => {
            json!({"error": String::from_utf8_lossy(&bytes).trim()})
        }
        Err(_) => return Response::from_parts(parts, Body::from(bytes)),
    };
    if let Some(object) = value.as_object_mut() {
        if status.is_client_error() || status.is_server_error() {
            let message = object
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Request failed.")
                .to_owned();
            let code = match status {
                StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => "invalid_request",
                StatusCode::NOT_FOUND => "not_found",
                StatusCode::GATEWAY_TIMEOUT => "query_timeout",
                StatusCode::SERVICE_UNAVAILABLE => "data_unavailable",
                _ => "request_failed",
            };
            object.entry("error").or_insert_with(|| json!(message));
            object.entry("code").or_insert_with(|| json!(code));
            object.insert("status".into(), json!(status.as_u16()));
            object.insert("message".into(), json!(message));
        } else if !matches!(path.as_str(), "/api/v1/health" | "/api/v1/metadata") {
            object.entry("units").or_insert_with(|| {
                json!({
                    "timestamp":"UTC epoch milliseconds unless a field is a formatted timestamp",
                    "notional":"absolute price × size, quote-asset USDC proxy",
                    "price":"observed execution price in quote units",
                    "size":"source base-asset units",
                    "percentage":"percent where named pct or percentage"
                })
            });
            object.entry("coverage").or_insert_with(|| json!({
                "fromMs":bound(query.as_deref(), "from_ms").unwrap_or(crash_event_detection::EVENT_START_MS),
                "toMs":bound(query.as_deref(), "to_ms").unwrap_or(crash_event_detection::EVENT_END_MS),
                "toExclusive":true,"basis":"Requested or default event window. Observed coverage may be sparse."
            }));
            object.entry("provenance").or_insert_with(|| json!("Derived from locally processed Hyperliquid Reservoir executions and liquidation fills. Prices are observed executions, not mark prices."));
        }
    }
    parts.headers.remove(header::CONTENT_LENGTH);
    parts
        .headers
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    Response::from_parts(parts, Body::from(serde_json::to_vec(&value).unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_queries_are_interrupted() {
        let connection = TimedConnection::new(
            Connection::open_in_memory().unwrap(),
            Duration::from_millis(100),
        );
        let result = connection.query_row(
            "SELECT sum(sin(i)) FROM range(1000000000000) t(i)",
            [],
            |row| row.get::<_, f64>(0),
        );
        assert!(
            result
                .unwrap_err()
                .to_string()
                .to_ascii_lowercase()
                .contains("interrupt")
        );
    }
}
