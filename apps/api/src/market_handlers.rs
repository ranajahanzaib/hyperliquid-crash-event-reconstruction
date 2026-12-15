//! Per-market detail, candle, metric, execution, and liquidation endpoints.
use crate::{
    App, connect, data_error,
    pagination::{self, Page},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use duckdb::{Row, params_from_iter, types::Value as Db};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_LIMIT: usize = 500;
const MAX_OFFSET: usize = 100_000;

#[derive(Deserialize, Default)]
pub struct MarketParams {
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    interval: Option<String>,
    method: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    side: Option<String>,
    min_notional: Option<f64>,
    max_notional: Option<f64>,
    cursor: Option<String>,
}

fn bad(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error":message}))).into_response()
}
fn valid_market(market: &str) -> bool {
    !market.is_empty()
        && market.len() <= 64
        && market
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
}
fn time_filter(p: &MarketParams) -> Result<(String, Vec<Db>), Response> {
    if let (Some(a), Some(b)) = (p.from_ms, p.to_ms)
        && a >= b
    {
        return Err(bad("from_ms must be earlier than to_ms"));
    }
    let mut clauses = vec!["coin = ?".to_string()];
    let mut values = Vec::new();
    if let Some(a) = p.from_ms {
        clauses.push("epoch_ms(timestamp) >= ?".into());
        values.push(Db::BigInt(a));
    }
    if let Some(b) = p.to_ms {
        clauses.push("epoch_ms(timestamp) < ?".into());
        values.push(Db::BigInt(b));
    }
    Ok((clauses.join(" AND "), values))
}
fn rows(
    c: &duckdb::Connection,
    sql: &str,
    params: Vec<Db>,
    mut map: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut q = c.prepare(sql)?;
    let mut r = q.query(params_from_iter(params))?;
    let mut out = Vec::new();
    while let Some(row) = r.next()? {
        out.push(map(row)?);
    }
    Ok(out)
}
fn base_params(market: &str, p: &MarketParams) -> Result<(String, Vec<Db>), Response> {
    if !valid_market(market) {
        return Err(bad("market contains unsupported characters"));
    }
    let (w, mut args) = time_filter(p)?;
    args.insert(0, Db::Text(market.to_string()));
    Ok((w, args))
}

pub async fn detail(
    State(s): State<App>,
    Path(market): Path<String>,
    Query(p): Query<MarketParams>,
) -> Response {
    let (where_sql, args) = match base_params(&market, &p) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let e=rows(&c,&format!("SELECT count(*),sum(abs(price*size)),sum(size),first(price ORDER BY timestamp,trade_id),last(price ORDER BY timestamp,trade_id),min(price),max(price),min(timestamp)::VARCHAR,max(timestamp)::VARCHAR,count(DISTINCT address) FROM market_executions WHERE {where_sql}"),args.clone(),|r| Ok(json!({"trades":r.get::<_,i64>(0)?,"quoteNotional":r.get::<_,Option<f64>>(1)?,"baseVolume":r.get::<_,Option<f64>>(2)?,"open":r.get::<_,Option<f64>>(3)?,"close":r.get::<_,Option<f64>>(4)?,"low":r.get::<_,Option<f64>>(5)?,"high":r.get::<_,Option<f64>>(6)?,"firstObserved":r.get::<_,Option<String>>(7)?,"lastObserved":r.get::<_,Option<String>>(8)?,"accounts":r.get::<_,i64>(9)?})))?.into_iter().next().unwrap_or(Value::Null);
        let (liq_where, liq_args) =
            base_params(&market, &p).expect("validated market and time window");
        let l=rows(&c,&format!("SELECT count(*),sum(abs(price*size)),count(DISTINCT address) FROM liquidation_fills WHERE {liq_where}"),liq_args,|r| Ok(json!({"fills":r.get::<_,i64>(0)?,"notional":r.get::<_,Option<f64>>(1)?,"accounts":r.get::<_,i64>(2)?})))?.into_iter().next().unwrap_or(Value::Null);
        Ok(
            json!({"market":market,"executions":e,"liquidations":l,"units":{"quoteNotional":"absolute price × size proxy in USDC","baseVolume":"source size units"},"provenance":"Derived from canonical execution and liquidation fills; prices are observed executions, not mark prices."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn candles(
    State(s): State<App>,
    Path(market): Path<String>,
    Query(p): Query<MarketParams>,
) -> Response {
    if !valid_market(&market) {
        return bad("market contains unsupported characters");
    }
    let interval = p.interval.as_deref().unwrap_or("1m");
    let table = match interval {
        "1s" => "candles_1s",
        "5s" => "candles_5s",
        "15s" => "candles_15s",
        "30s" => "candles_30s",
        "1m" => "candles_1m",
        "5m" => "candles_5m",
        "15m" => "candles_15m",
        "1h" => "candles_1h",
        _ => return bad("interval must be one of 1s, 5s, 15s, 30s, 1m, 5m, 15m, 1h"),
    };
    if let (Some(a), Some(b)) = (p.from_ms, p.to_ms)
        && a >= b
    {
        return bad("from_ms must be earlier than to_ms");
    }
    let limit = p.limit.unwrap_or(500).clamp(1, MAX_LIMIT);
    let offset = p.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let mut conditions = vec!["coin=?".to_string()];
    let mut args = vec![Db::Text(market.clone())];
    if let Some(v) = p.from_ms {
        conditions.push("timestamp_ms>=?".into());
        args.push(Db::BigInt(v));
    }
    if let Some(v) = p.to_ms {
        conditions.push("timestamp_ms<?".into());
        args.push(Db::BigInt(v));
    }
    let scope = format!("candles:{market}:{table}:{:?}:{:?}", p.from_ms, p.to_ms);
    let (page, clause, cursor_params) =
        match pagination::TimePage::new(&scope, p.cursor.as_deref(), offset) {
            Ok(value) => value,
            Err(error) => return error,
        };
    args.extend(cursor_params);
    args.extend([Db::BigInt((limit + 1) as i64), Db::BigInt(offset as i64)]);
    let sql = format!(
        "SELECT timestamp_ms,open,high,low,close,base_volume,quote_volume,vwap,trade_count FROM {table} WHERE {} {clause} ORDER BY timestamp_ms LIMIT ? OFFSET ?",
        conditions.join(" AND "),
    );
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        rows(&c, &sql, args, |r| {
            page.mark(r,
                json!({"timestampMs":r.get::<_,i64>(0)?,"open":r.get::<_,f64>(1)?,"high":r.get::<_,f64>(2)?,"low":r.get::<_,f64>(3)?,"close":r.get::<_,f64>(4)?,"baseVolume":r.get::<_,f64>(5)?,"quoteVolume":r.get::<_,f64>(6)?,"vwap":r.get::<_,Option<f64>>(7)?,"trades":r.get::<_,i64>(8)?}),
            )
        })
    })();
    match result {
        Ok(mut data) => {
            let (has_more, next_cursor) = page.finish(&mut data, limit);
            Json(json!({"market":market,"interval":interval,"data":data,"count":data.len(),"limit":limit,"offset":offset,"hasMore":has_more,"nextCursor":next_cursor,"units":{"quoteVolume":"signed price × size sum, USDC proxy","baseVolume":"source size units"},"provenance":"OHLCV is reconstructed from observed executions; no historical mark-price or order-book candles are available."})).into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn metrics(
    State(s): State<App>,
    Path(market): Path<String>,
    Query(p): Query<MarketParams>,
) -> Response {
    if let (Some(a), Some(b)) = (p.from_ms, p.to_ms)
        && a >= b
    {
        return bad("from_ms must be earlier than to_ms");
    }
    let (where_sql, args) = match base_params(&market, &p) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let execution=rows(&c,&format!("SELECT count(*),sum(abs(price*size)),sum(size),sum(CASE WHEN side='B' THEN abs(price*size) ELSE 0 END),sum(CASE WHEN side='A' THEN abs(price*size) ELSE 0 END),count(DISTINCT address) FROM market_executions WHERE {where_sql}"),args,|r|Ok(json!({"trades":r.get::<_,i64>(0)?,"quoteNotional":r.get::<_,Option<f64>>(1)?,"baseVolume":r.get::<_,Option<f64>>(2)?,"rawSideBNotional":r.get::<_,Option<f64>>(3)?,"rawSideANotional":r.get::<_,Option<f64>>(4)?,"accounts":r.get::<_,i64>(5)?})))?.into_iter().next().unwrap_or(Value::Null);
        let (liq_where, liq_args) =
            base_params(&market, &p).expect("validated market and time window");
        let liquidation=rows(&c,&format!("SELECT count(*),sum(abs(price*size)),sum(CASE WHEN regexp_matches(direction,'Long$') THEN abs(price*size) ELSE 0 END),sum(CASE WHEN regexp_matches(direction,'Short$') THEN abs(price*size) ELSE 0 END),count(DISTINCT address) FROM liquidation_fills WHERE {liq_where}"),liq_args,|r|Ok(json!({"fills":r.get::<_,i64>(0)?,"notional":r.get::<_,Option<f64>>(1)?,"longPositionNotional":r.get::<_,Option<f64>>(2)?,"shortPositionNotional":r.get::<_,Option<f64>>(3)?,"accounts":r.get::<_,i64>(4)?})))?.into_iter().next().unwrap_or(Value::Null);
        Ok(
            json!({"market":market,"executions":execution,"liquidations":liquidation,"units":{"notional":"absolute price × size proxy in USDC","baseVolume":"source size units"},"sideSemantics":"Raw execution side labels are grouped as recorded, not interpreted as aggressor direction.","provenance":"Computed from canonical observed execution and liquidation fills in the requested UTC window."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn trades(
    State(s): State<App>,
    Path(market): Path<String>,
    Query(mut p): Query<MarketParams>,
) -> Response {
    if let Some(side) = p.side.as_ref()
        && (side.is_empty()
            || side.len() > 16
            || !side
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)))
    {
        return bad("side must be a short raw source-side label");
    }
    if let Some(n) = p.min_notional
        && (!n.is_finite() || n < 0.0)
    {
        return bad("min_notional must be finite and non-negative");
    }
    if let Some(n) = p.max_notional
        && (!n.is_finite() || n < 0.0)
    {
        return bad("max_notional must be finite and non-negative");
    }
    if let (Some(a), Some(b)) = (p.min_notional, p.max_notional)
        && a > b
    {
        return bad("min_notional must not exceed max_notional");
    }
    let (mut w, mut args) = match base_params(&market, &p) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Some(side) = p.side.take() {
        w.push_str(" AND side=?");
        args.push(Db::Text(side));
    }
    if let Some(n) = p.min_notional {
        w.push_str(" AND abs(price*size)>=?");
        args.push(Db::Double(n));
    }
    if let Some(n) = p.max_notional {
        w.push_str(" AND abs(price*size)<=?");
        args.push(Db::Double(n));
    }
    let limit = p.limit.unwrap_or(100).clamp(1, MAX_LIMIT);
    let offset = p.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let scope = args.clone();
    let (page, clause) = match Page::new(
        "market-trades",
        &w,
        &scope,
        p.cursor.as_deref(),
        offset,
        &mut args,
    ) {
        Ok(value) => value,
        Err(e) => return e,
    };
    w.push_str(&clause);
    args.extend([Db::BigInt((limit + 1) as i64), Db::BigInt(offset as i64)]);
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT timestamp::VARCHAR,coin,side,price,size,abs(price*size),trade_id::VARCHAR,{} FROM market_executions WHERE {w} ORDER BY {} LIMIT ? OFFSET ?",
        pagination::PROJECTION,
        pagination::ORDER
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        rows(&c, &sql, args, |r| {
            page.mark(r, 7, json!({"timestamp":r.get::<_,String>(0)?,"market":r.get::<_,String>(1)?,"side":r.get::<_,Option<String>>(2)?,"price":r.get::<_,f64>(3)?,"size":r.get::<_,f64>(4)?,"notional":r.get::<_,f64>(5)?,"tradeId":r.get::<_,String>(6)?}))
        })
    })();
    match result {
        Ok(mut data) => {
            let (has_more, next_cursor) = page.finish(&mut data, limit);
            Json(json!({"data":data,"count":data.len(),"limit":limit,"offset":offset,"hasMore":has_more,"nextCursor":next_cursor,"units":{"notional":"absolute price × size quote-asset proxy"},"sideSemantics":"Raw source-side labels are returned without aggressor interpretation."})).into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidations(
    State(s): State<App>,
    Path(market): Path<String>,
    Query(p): Query<MarketParams>,
) -> Response {
    if !valid_market(&market) {
        return bad("market contains unsupported characters");
    }
    if let (Some(a), Some(b)) = (p.from_ms, p.to_ms)
        && a >= b
    {
        return bad("from_ms must be earlier than to_ms");
    }
    if let Some(side) = p.side.as_deref()
        && !["long", "short", "unknown"].contains(&side.to_ascii_lowercase().as_str())
    {
        return bad("side must be long, short, or unknown");
    }
    if let Some(method) = p.method.as_deref()
        && !["market", "backstop", "unknown"].contains(&method.to_ascii_lowercase().as_str())
    {
        return bad("method must be market, backstop, or unknown");
    }
    for n in [p.min_notional, p.max_notional].into_iter().flatten() {
        if !n.is_finite() || n < 0.0 {
            return bad("notional bounds must be finite and non-negative");
        }
    }
    if let (Some(a), Some(b)) = (p.min_notional, p.max_notional)
        && a > b
    {
        return bad("min_notional must not exceed max_notional");
    }
    let limit = p.limit.unwrap_or(100).clamp(1, MAX_LIMIT);
    let offset = p.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let mut where_sql = "coin=?".to_string();
    let mut args = vec![Db::Text(market.clone())];
    if let Some(a) = p.from_ms {
        where_sql.push_str(" AND epoch_ms(timestamp)>=?");
        args.push(Db::BigInt(a));
    }
    if let Some(b) = p.to_ms {
        where_sql.push_str(" AND epoch_ms(timestamp)<?");
        args.push(Db::BigInt(b));
    }
    if let Some(side) = p.side.as_deref() {
        match side.to_ascii_lowercase().as_str() {
            "long" => where_sql.push_str(" AND regexp_matches(direction,'Long$')"),
            "short" => where_sql.push_str(" AND regexp_matches(direction,'Short$')"),
            "unknown" => where_sql.push_str(" AND NOT regexp_matches(direction,'(Long|Short)$')"),
            _ => unreachable!(),
        }
    }
    if let Some(method) = p.method.as_deref() {
        match method.to_ascii_lowercase().as_str() {
            "market" => where_sql.push_str(" AND liquidation_method='market'"),
            "backstop" => where_sql.push_str(" AND liquidation_method='backstop'"),
            "unknown" => where_sql.push_str(" AND (liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop'))"),
            _ => unreachable!(),
        }
    }
    if let Some(n) = p.min_notional {
        where_sql.push_str(" AND abs(price*size)>=?");
        args.push(Db::Double(n));
    }
    if let Some(n) = p.max_notional {
        where_sql.push_str(" AND abs(price*size)<=?");
        args.push(Db::Double(n));
    }
    let scope = args.clone();
    let (page, clause) = match Page::new(
        "market-liquidations",
        &where_sql,
        &scope,
        p.cursor.as_deref(),
        offset,
        &mut args,
    ) {
        Ok(value) => value,
        Err(e) => return e,
    };
    where_sql.push_str(&clause);
    args.extend([Db::BigInt((limit + 1) as i64), Db::BigInt(offset as i64)]);
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT timestamp::VARCHAR,coin,address,direction,liquidation_method,price,size,realized_pnl,trade_id::VARCHAR,{} FROM liquidation_fills WHERE {where_sql} ORDER BY {} LIMIT ? OFFSET ?",
        pagination::PROJECTION,
        pagination::ORDER
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        rows(&c, &sql, args, |r| {
            let price: f64 = r.get(5)?;
            let size: f64 = r.get(6)?;
            page.mark(r, 9, json!({"timestamp":r.get::<_,String>(0)?,"market":r.get::<_,String>(1)?,"account":r.get::<_,String>(2)?,"direction":r.get::<_,String>(3)?,"method":r.get::<_,Option<String>>(4)?,"price":price,"size":size,"notional":(price*size).abs(),"realizedPnl":r.get::<_,Option<f64>>(7)?,"tradeId":r.get::<_,String>(8)?}))
        })
    })();
    match result {
        Ok(mut data) => {
            let (has_more, next_cursor) = page.finish(&mut data, limit);
            Json(json!({"data":data,"count":data.len(),"limit":limit,"offset":offset,"hasMore":has_more,"nextCursor":next_cursor,"units":{"notional":"USDC proxy per fill"},"warning":"Rows are liquidation fills, not unique liquidation events."})).into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}
