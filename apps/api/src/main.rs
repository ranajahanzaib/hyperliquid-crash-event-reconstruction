use axum::{
    Json, Router,
    extract::Query,
    http::{StatusCode, header::HeaderName},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use tokio::sync::Semaphore;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer},
};

mod analysis_handlers;
mod contract;
mod event_detection;
mod handlers;
mod market_handlers;
mod market_research;
mod openapi;
mod overview_dashboard;
mod pagination;
mod replay_handlers;
mod replay_workspace;
mod schemas;
mod trade_handlers;

#[derive(Clone)]
pub(crate) struct App {
    db: PathBuf,
    permits: Arc<Semaphore>,
    query_timeout: std::time::Duration,
}
#[derive(Deserialize)]
struct MarketQuery {
    limit: Option<usize>,
    sort: Option<String>,
}
#[derive(Deserialize)]
struct AccountQuery {
    limit: Option<usize>,
    offset: Option<usize>,
    prefix: Option<String>,
    sort: Option<String>,
    order: Option<String>,
    cursor: Option<String>,
}
pub(crate) fn connect(state: &App) -> duckdb::Result<contract::TimedConnection> {
    contract::connect(state)
}
pub(crate) fn data_error(e: impl std::fmt::Display) -> (StatusCode, Json<Value>) {
    if e.to_string().to_ascii_lowercase().contains("interrupt") {
        return (
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({"error":"Query exceeded the time limit","code":"query_timeout"})),
        );
    }
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(
            json!({"error":"analytical data unavailable","detail":e.to_string(),"coverage":"Run `cargo run --release -p crash-cli -- prepare` to build local aggregates."}),
        ),
    )
}
async fn health() -> Json<Value> {
    Json(json!({"status":"ok","service":"crash-api","version":"v1"}))
}
async fn metadata() -> Json<Value> {
    Json(
        json!({"product":"Crash Reconstruction","event":"Hyperliquid · October 10, 2025","timezone":"UTC","window":{"start":"2025-10-10T00:00:00Z","end":"2025-10-11T00:00:00Z","endExclusive":true},"price_basis":"observed executions; not mark price","historical_orderbook_available":false}),
    )
}
async fn overview(axum::extract::State(s): axum::extract::State<App>) -> impl IntoResponse {
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let raw = {
            let mut q = c.prepare("SELECT count(*),count(DISTINCT coin),sum(abs(price*size)),sum(size),count(DISTINCT address),min(timestamp)::VARCHAR,max(timestamp)::VARCHAR FROM account_fills")?;
            let mut rows = q.query([])?;
            let x = rows.next()?.unwrap();
            json!({"accountFills":x.get::<_,i64>(0)?,"markets":x.get::<_,i64>(1)?,"accountTurnover":x.get::<_,Option<f64>>(2)?,"baseVolume":x.get::<_,Option<f64>>(3)?,"participants":x.get::<_,i64>(4)?,"firstObserved":x.get::<_,String>(5)?,"lastObserved":x.get::<_,String>(6)?})
        };
        let exec = {
            let mut q = c.prepare(
                "SELECT count(*),sum(abs(price*size)),count(DISTINCT coin) FROM market_executions",
            )?;
            let mut rows = q.query([])?;
            let x = rows.next()?.unwrap();
            json!({"count":x.get::<_,i64>(0)?,"quoteNotional":x.get::<_,Option<f64>>(1)?,"markets":x.get::<_,i64>(2)?})
        };
        let liq = {
            let mut q = c.prepare("SELECT count(*),sum(abs(price*size)),count(DISTINCT address) FROM liquidation_fills")?;
            let mut rows = q.query([])?;
            let x = rows.next()?.unwrap();
            json!({"fills":x.get::<_,i64>(0)?,"notional":x.get::<_,Option<f64>>(1)?,"accounts":x.get::<_,i64>(2)?})
        };
        let peak = {
            let mut q = c.prepare("SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%60000,sum(abs(price*size)) FROM liquidation_fills GROUP BY 1 ORDER BY 2 DESC LIMIT 1")?;
            let mut rows = q.query([])?;
            if let Some(x) = rows.next()? {
                let timestamp_ms = x.get::<_, i64>(0)?;
                let timestamp =
                    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(timestamp_ms)
                        .map(|value| value.format("%Y-%m-%dT%H:%M:%SZ").to_string());
                json!({"timestamp":timestamp,"notional":x.get::<_,f64>(1)?})
            } else {
                Value::Null
            }
        };
        let candles = {
            let mut q = c.prepare("SELECT timestamp_ms,open,high,low,close,quote_volume,trade_count FROM candles_1m WHERE coin='BTC' ORDER BY timestamp_ms")?;
            let mut rows = q.query([])?;
            let mut out = Vec::new();
            while let Some(x) = rows.next()? {
                out.push(json!({"time":x.get::<_,i64>(0)?,"open":x.get::<_,f64>(1)?,"high":x.get::<_,f64>(2)?,"low":x.get::<_,f64>(3)?,"close":x.get::<_,f64>(4)?,"volume":x.get::<_,f64>(5)?,"trades":x.get::<_,i64>(6)?}));
            }
            out
        };
        Ok(
            json!({"raw":raw,"executions":exec,"liquidations":liq,"peakLiquidationMinute":peak,"btcCandles":candles,"provenance":"Locally processed Hugging Face Reservoir Parquet"}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}
async fn markets(
    axum::extract::State(s): axum::extract::State<App>,
    Query(p): Query<MarketQuery>,
) -> impl IntoResponse {
    let _permit = s.permits.acquire().await.unwrap();
    let sort = match p.sort.as_deref() {
        Some("volume") => "notional DESC",
        Some("drawdown") => "return_pct ASC",
        _ => "notional DESC",
    };
    let limit = p.limit.unwrap_or(182).clamp(1, 500);
    let sql = format!(
        "WITH e AS (SELECT coin,count(*) trades,sum(abs(price*size)) notional,first(price ORDER BY timestamp,trade_id) first_px,last(price ORDER BY timestamp,trade_id) last_px,min(price) low,max(price) high FROM market_executions GROUP BY coin), p AS (SELECT coin,count(DISTINCT address) accounts FROM account_fills GROUP BY coin), l AS (SELECT coin,count(*) liquidation_fills,sum(abs(price*size)) liquidation_notional FROM liquidation_fills GROUP BY coin) SELECT e.coin,e.trades,e.notional,coalesce(p.accounts,0),e.first_px,e.last_px,e.low,e.high,(e.last_px/e.first_px-1)*100 return_pct,coalesce(l.liquidation_fills,0),coalesce(l.liquidation_notional,0) FROM e LEFT JOIN p USING(coin) LEFT JOIN l USING(coin) ORDER BY {sort} LIMIT {limit}"
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        let mut q = c.prepare(&sql)?;
        let mut rows = q.query([])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let a: f64 = r.get(4)?;
            let b: f64 = r.get(5)?;
            out.push(json!({"market":r.get::<_,String>(0)?,"trades":r.get::<_,i64>(1)?,"quoteNotional":r.get::<_,f64>(2)?,"accounts":r.get::<_,i64>(3)?,"open":a,"close":b,"low":r.get::<_,f64>(6)?,"high":r.get::<_,f64>(7)?,"returnPct":(b/a-1.0)*100.0,"liquidations":r.get::<_,i64>(10)?,"liquidationNotional":r.get::<_,f64>(11)?,"sparkline":[]}));
        }
        let mut candle_query = c.prepare(
            "SELECT coin,timestamp_ms,close,high,low FROM candles_5m ORDER BY coin,timestamp_ms",
        )?;
        let mut candle_rows = candle_query.query([])?;
        let mut sparklines: HashMap<String, Vec<Value>> = HashMap::new();
        while let Some(r) = candle_rows.next()? {
            let market: String = r.get(0)?;
            sparklines.entry(market).or_default().push(json!({
                "timestampMs": r.get::<_, i64>(1)?, "close": r.get::<_, f64>(2)?,
                "high": r.get::<_, f64>(3)?, "low": r.get::<_, f64>(4)?
            }));
        }
        for row in &mut out {
            if let Some(market) = row["market"].as_str()
                && let Some(points) = sparklines.remove(market)
            {
                row["sparkline"] = json!(points);
            }
        }
        Ok(out)
    })();
    match result {
        Ok(v) => {
            Json(json!({"data":v,"units":{"quoteNotional":"USDC notional proxy"}})).into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}
async fn quality(axum::extract::State(s): axum::extract::State<App>) -> impl IntoResponse {
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let mut q = c.prepare("SELECT (SELECT count(*) FROM account_fills),(SELECT count(*) FROM market_executions),(SELECT count(*) FROM liquidation_fills),(SELECT count(*) FROM market_executions WHERE price<=0),(SELECT count(*) FROM execution_id_conflicts),(SELECT sum(abs(price*size)) FROM market_executions),(SELECT sum(abs(price*size)) FROM liquidation_fills),abs((SELECT count(*) FROM liquidation_fills)-(SELECT count(*) FROM crash_fill_liquidations)),(SELECT count(*) FROM liquidation_fills WHERE liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop')),(SELECT count(*) FROM liquidation_fills WHERE NOT regexp_matches(direction,'(Long|Short)$'))")?;
        let mut rows = q.query([])?;
        let x = rows.next()?.unwrap();
        let market_notional = x.get::<_, Option<f64>>(5)?;
        let published_reference = 34_800_000_000.0;
        let difference = market_notional.map(|v| v - published_reference);
        Ok(json!({
            "accountFillRows":x.get::<_,i64>(0)?,"canonicalExecutionRows":x.get::<_,i64>(1)?,"liquidationRows":x.get::<_,i64>(2)?,
            "nonpositiveExecutionPrices":x.get::<_,i64>(3)?,"tradeIdCollisions":x.get::<_,i64>(4)?,"marketExecutionNotional":market_notional,
            "canonicalLiquidationNotional":x.get::<_,Option<f64>>(6)?,"liquidationRowCountDifference":x.get::<_,i64>(7)?,
            "unknownLiquidationMethods":x.get::<_,i64>(8)?,"unknownLiquidationSides":x.get::<_,i64>(9)?,
            "publishedDailyNotionalReference":published_reference,"publishedReferenceDifference":difference,
            "publishedReferenceDifferencePct":difference.map(|v|v/published_reference*100.0),
            "deduplication":"crossed ordinary executions and market liquidation fills, one row per trade_id; backstop transfers excluded",
            "liquidationSource":"dedicated monthly source is canonical; crash-fill flags reconcile by row count"
        }))
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}
async fn accounts(
    axum::extract::State(s): axum::extract::State<App>,
    Query(p): Query<AccountQuery>,
) -> impl IntoResponse {
    let _permit = s.permits.acquire().await.unwrap();
    let prefix = p.prefix.unwrap_or_default().trim().to_ascii_lowercase();
    if !prefix.is_empty()
        && (prefix.len() < 3
            || prefix.len() > 42
            || !prefix.starts_with("0x")
            || !prefix[2..].chars().all(|c| c.is_ascii_hexdigit()))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"address prefix must be 0x followed by hexadecimal characters"})),
        )
            .into_response();
    }
    let filter = if prefix.is_empty() {
        "TRUE".to_string()
    } else {
        "a.address ILIKE ?".to_string()
    };
    let limit = p.limit.unwrap_or(50).clamp(1, 500);
    let offset = p.offset.unwrap_or(0);
    if offset > 100_000 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"offset exceeds the supported maximum"})),
        )
            .into_response();
    }
    let sort = match p.sort.as_deref() {
        Some("address") => "a.address",
        Some("fillRows") => "a.fill_count",
        Some("markets") => "a.markets",
        Some("realizedPnl") => "a.realized_pnl",
        Some("fees") => "a.fees",
        Some("liquidationFills") => "l.liquidation_fills",
        Some("liquidationNotional") => "l.liquidation_notional",
        _ => "a.turnover",
    };
    let order = match p.order.as_deref() {
        Some("asc") => "ASC",
        _ => "DESC",
    };
    let scope = format!("{prefix}:{sort}:{order}");
    let (page, cursor_clause, cursor_params) = match pagination::AccountPage::new(
        &scope,
        p.cursor.as_deref(),
        offset,
        sort,
        order == "ASC",
    ) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let sort_value = if sort == "a.address" {
        "0::DOUBLE".to_string()
    } else {
        format!("coalesce({sort},0)::DOUBLE")
    };
    let order_value = if sort == "a.address" {
        sort
    } else {
        &sort_value
    };
    let tie_breaker = if sort == "a.address" {
        ""
    } else {
        ",a.address ASC"
    };
    let mut query_params = Vec::new();
    if !prefix.is_empty() {
        query_params.push(duckdb::types::Value::Text(format!("{prefix}%")));
    }
    query_params.extend(cursor_params);
    let sql = format!(
        "WITH a AS (SELECT address,count(*) fill_count,count(DISTINCT coin) markets,sum(abs(price*size)) turnover,sum(coalesce(realized_pnl,0)) realized_pnl,sum(abs(coalesce(fee,0))) fees FROM account_fills GROUP BY address), l AS (SELECT address,count(*) liquidation_fills,sum(abs(price*size)) liquidation_notional FROM liquidation_fills GROUP BY address) SELECT a.address,a.fill_count,a.markets,a.turnover,a.realized_pnl,a.fees,coalesce(l.liquidation_fills,0),coalesce(l.liquidation_notional,0),{sort_value} FROM a LEFT JOIN l USING(address) WHERE {filter} {cursor_clause} ORDER BY {order_value} {order} {tie_breaker} LIMIT {} OFFSET {offset}",
        limit + 1
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        let mut q = c.prepare(&sql)?;
        let mut rows = q.query(duckdb::params_from_iter(query_params))?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(page.mark(r, json!({
                "address":r.get::<_,String>(0)?,"accountFillRows":r.get::<_,i64>(1)?,"markets":r.get::<_,i64>(2)?,
                "accountSideTurnover":r.get::<_,Option<f64>>(3)?,"realizedPnl":r.get::<_,Option<f64>>(4)?,"fees":r.get::<_,Option<f64>>(5)?,
                "liquidationFills":r.get::<_,i64>(6)?,"liquidationNotional":r.get::<_,f64>(7)?
            }))?);
        }
        Ok(out)
    })();
    match result {
        Ok(mut data) => {
            let (has_more, next_cursor) = page.finish(&mut data, limit);
            Json(json!({"data":data,"count":data.len(),"limit":limit,"offset":offset,"hasMore":has_more,"nextCursor":next_cursor,"sort":p.sort.unwrap_or_else(||"turnover".into()),"order":order.to_lowercase(),"warning":"Account-side turnover includes both sides of market executions; it is not unique market volume. Addresses are pseudonymous source identifiers."})).into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}
#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "tower_http=info,crash_api=info".into()),
        )
        .init();
    let root = crash_storage::data_root();
    let app = App {
        db: crash_storage::database_path(&root),
        permits: Arc::new(Semaphore::new(8)),
        query_timeout: std::time::Duration::from_secs(
            std::env::var("CRASH_API_QUERY_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(60)
                .clamp(1, 300),
        ),
    };
    let router = openapi::router()
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            contract::contract,
        ))
        .layer(CompressionLayer::new())
        .layer(cors_layer())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().level(tracing::Level::INFO))
                .on_response(DefaultOnResponse::new().level(tracing::Level::INFO)),
        )
        .with_state(app);
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let bind = std::env::var("CRASH_API_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = tokio::net::TcpListener::bind(format!("{bind}:{port}"))
        .await
        .unwrap();
    tracing::info!(address = %listener.local_addr().unwrap(), "API listening");
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown())
        .await
        .unwrap();
}

fn cors_layer() -> CorsLayer {
    let origins = std::env::var("CRASH_API_CORS_ORIGINS").unwrap_or_else(|_| "*".into());
    let layer = if origins.trim() == "*" {
        CorsLayer::permissive()
    } else {
        let allowed = origins
            .split(',')
            .filter_map(|origin| origin.trim().parse::<axum::http::HeaderValue>().ok())
            .collect::<Vec<_>>();
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(allowed))
            .allow_methods([axum::http::Method::GET, axum::http::Method::OPTIONS])
            .allow_headers([axum::http::header::CONTENT_TYPE])
    };
    layer.expose_headers([
        HeaderName::from_static("x-replay-stream"),
        HeaderName::from_static("x-replay-from-ms"),
        HeaderName::from_static("x-replay-to-ms"),
        HeaderName::from_static("x-replay-limit"),
        HeaderName::from_static("x-replay-offset"),
        HeaderName::from_static("x-replay-has-more"),
        HeaderName::from_static("x-replay-next-offset"),
        HeaderName::from_static("x-replay-next-cursor"),
        HeaderName::from_static("x-replay-coverage"),
        HeaderName::from_static("x-replay-units"),
        HeaderName::from_static("x-replay-provenance"),
    ])
}

async fn shutdown() {
    let interrupt = async {
        tokio::signal::ctrl_c()
            .await
            .expect("install interrupt handler");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install termination handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! { _ = interrupt => {}, _ = terminate => {} }
}
