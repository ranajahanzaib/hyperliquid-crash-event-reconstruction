//! Execution-level trade-flow analytics over canonical market executions.
//!
//! The `side` field is returned as recorded; it is not interpreted as
//! aggressor flow because its source semantics are not established here.

use crate::{
    App, connect, data_error,
    pagination::{self, Page},
};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use duckdb::{Connection, Row, params_from_iter, types::Value as Db};
use serde::Deserialize;
use serde_json::{Value, json};

const BUCKET_MS: i64 = 300_000;
const MAX_LIMIT: usize = 500;
const MAX_OFFSET: usize = 100_000;

#[derive(Deserialize, Default)]
pub struct TradeFilter {
    market: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    side: Option<String>,
    min_notional: Option<f64>,
    max_notional: Option<f64>,
    limit: Option<usize>,
    offset: Option<usize>,
    cursor: Option<String>,
}

impl TradeFilter {
    fn clause(&self) -> Result<(String, Vec<Db>), Response> {
        let mut clauses = vec!["TRUE".to_string()];
        let mut params = Vec::new();
        if let Some(market) = &self.market {
            let market = market.trim();
            if market.is_empty()
                || market.len() > 64
                || !market
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
            {
                return Err(bad("market contains unsupported characters"));
            }
            clauses.push("coin = ?".into());
            params.push(Db::Text(market.to_string()));
        }
        if let (Some(from), Some(to)) = (self.from_ms, self.to_ms)
            && from >= to
        {
            return Err(bad("from_ms must be earlier than to_ms"));
        }
        if let Some(from) = self.from_ms {
            clauses.push("epoch_ms(timestamp) >= ?".into());
            params.push(Db::BigInt(from));
        }
        if let Some(to) = self.to_ms {
            clauses.push("epoch_ms(timestamp) < ?".into());
            params.push(Db::BigInt(to));
        }
        if let Some(side) = &self.side {
            let side = side.trim();
            if side.is_empty()
                || side.len() > 16
                || !side
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
            {
                return Err(bad("side must be a short raw source-side label"));
            }
            clauses.push("side = ?".into());
            params.push(Db::Text(side.to_string()));
        }
        for (bound, operator) in [(self.min_notional, ">="), (self.max_notional, "<=")] {
            if let Some(value) = bound {
                if !value.is_finite() || value < 0.0 {
                    return Err(bad("notional bounds must be finite and non-negative"));
                }
                clauses.push(format!("abs(price*size) {operator} ?"));
                params.push(Db::Double(value));
            }
        }
        if let (Some(min), Some(max)) = (self.min_notional, self.max_notional)
            && min > max
        {
            return Err(bad("min_notional must not exceed max_notional"));
        }
        Ok((clauses.join(" AND "), params))
    }

    fn limit(&self) -> usize {
        self.limit.unwrap_or(100).clamp(1, MAX_LIMIT)
    }

    fn offset(&self) -> usize {
        self.offset.unwrap_or(0).min(MAX_OFFSET)
    }
}

fn bad(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error": message}))).into_response()
}

fn query_rows(
    connection: &Connection,
    sql: &str,
    params: Vec<Db>,
    mut map: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.query(params_from_iter(params))?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        result.push(map(row)?);
    }
    Ok(result)
}

pub async fn trades(State(state): State<App>, Query(filter): Query<TradeFilter>) -> Response {
    if filter.offset.unwrap_or(0) > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let (mut where_clause, mut params) = match filter.clause() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let limit = filter.limit();
    let scope_params = params.clone();
    let (page, clause) = match Page::new(
        "trades",
        &where_clause,
        &scope_params,
        filter.cursor.as_deref(),
        filter.offset(),
        &mut params,
    ) {
        Ok(value) => value,
        Err(e) => return e,
    };
    where_clause.push_str(&clause);
    params.push(Db::BigInt(limit as i64 + 1));
    params.push(Db::BigInt(filter.offset() as i64));
    let _permit = state.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT timestamp::VARCHAR,coin,side,price,size,abs(price*size),trade_id::VARCHAR,{} \
         FROM market_executions WHERE {where_clause} \
         ORDER BY {} LIMIT ? OFFSET ?",
        pagination::PROJECTION,
        pagination::ORDER
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let connection = connect(&state)?;
        query_rows(&connection, &sql, params, |row| {
            page.mark(
                row,
                7,
                json!(crate::schemas::TradeRecord {
                    timestamp: row.get(0)?,
                    market: row.get(1)?,
                    side: row.get(2)?,
                    price: row.get(3)?,
                    size: row.get(4)?,
                    notional: row.get(5)?,
                    trade_id: row.get(6)?,
                }),
            )
        })
    })();
    match result {
        Ok(mut data) => {
            let (has_more, next_cursor) = page.finish(&mut data, limit);
            let count = data.len();
            Json(json!({"data": data, "count": count, "limit": limit,
                "offset": filter.offset(), "hasMore": has_more, "nextCursor":next_cursor,
                "units": {"notional": "absolute price × size quote-asset proxy"},
                "sideSemantics": "Raw source-side labels are preserved and are not interpreted as aggressor classifications."}))
                .into_response()
        }
        Err(error) => data_error(error).into_response(),
    }
}

pub async fn distribution(State(state): State<App>, Query(filter): Query<TradeFilter>) -> Response {
    let (where_clause, params) = match filter.clause() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let _permit = state.permits.acquire().await.unwrap();
    let bins_sql = format!(
        "SELECT CASE WHEN n<100 THEN 0 WHEN n<1000 THEN 1 WHEN n<10000 THEN 2 \
         WHEN n<100000 THEN 3 WHEN n<1000000 THEN 4 ELSE 5 END bucket,count(*),sum(n) \
         FROM (SELECT abs(price*size) n FROM market_executions WHERE {where_clause}) \
         GROUP BY 1 ORDER BY 1"
    );
    let summary_sql = format!(
        "SELECT count(*),sum(n),max(n),quantile_cont(n,0.5),quantile_cont(n,0.9),quantile_cont(n,0.99) \
         FROM (SELECT abs(price*size) n FROM market_executions WHERE {where_clause})"
    );
    let result = (|| -> duckdb::Result<Value> {
        let connection = connect(&state)?;
        let found = query_rows(&connection, &bins_sql, params.clone(), |row| {
            Ok(json!([
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, f64>(2)?
            ]))
        })?;
        let summary = query_rows(&connection, &summary_sql, params, |row| {
            Ok(json!({
                "trades": row.get::<_, i64>(0)?, "notional": row.get::<_, Option<f64>>(1)?,
                "largest": row.get::<_, Option<f64>>(2)?,
                "percentiles": {"p50": row.get::<_, Option<f64>>(3)?, "p90": row.get::<_, Option<f64>>(4)?, "p99": row.get::<_, Option<f64>>(5)?}
            }))
        })?.into_iter().next().unwrap_or(Value::Null);
        let total_trades = summary["trades"].as_i64().unwrap_or(0) as f64;
        let total_notional = summary["notional"].as_f64().unwrap_or(0.0);
        let labels = [
            "Below $100",
            "$100–$1,000",
            "$1,000–$10,000",
            "$10,000–$100,000",
            "$100,000–$1 million",
            "$1 million and above",
        ];
        let buckets: Vec<Value> = labels.iter().enumerate().map(|(index, label)| {
            let (trades, notional) = found.iter().find(|item| item[0].as_i64() == Some(index as i64))
                .map(|item| (item[1].as_i64().unwrap_or(0), item[2].as_f64().unwrap_or(0.0)))
                .unwrap_or((0, 0.0));
            json!({"bucket": label, "trades": trades, "notional": notional,
                "tradeShare": if total_trades > 0.0 { trades as f64 / total_trades } else { 0.0 },
                "notionalShare": if total_notional > 0.0 { notional / total_notional } else { 0.0 }})
        }).collect();
        Ok(json!({"summary": summary, "buckets": buckets,
            "units": {"notional": "absolute price × size quote-asset proxy"},
            "warning": "Distribution and percentiles describe execution records, not unique participants or price impact."}))
    })();
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}

pub async fn flow(State(state): State<App>, Query(filter): Query<TradeFilter>) -> Response {
    let (where_clause, params) = match filter.clause() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let _permit = state.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%{BUCKET_MS},coalesce(side,'unknown'),count(*),sum(abs(price*size)) \
         FROM market_executions WHERE {where_clause} GROUP BY 1,2 ORDER BY 1,2"
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let connection = connect(&state)?;
        let mut buckets: Vec<Value> = Vec::new();
        for row in query_rows(&connection, &sql, params, |row| {
            Ok(json!({
                "timestampMs": row.get::<_, i64>(0)?, "side": row.get::<_, String>(1)?,
                "trades": row.get::<_, i64>(2)?, "notional": row.get::<_, f64>(3)?
            }))
        })? {
            let timestamp = row["timestampMs"].as_i64().unwrap_or_default();
            if buckets
                .last()
                .and_then(|bucket| bucket["timestampMs"].as_i64())
                != Some(timestamp)
            {
                buckets.push(json!({"timestampMs": timestamp, "sides": []}));
            }
            buckets.last_mut().unwrap()["sides"]
                .as_array_mut()
                .unwrap()
                .push(row);
        }
        Ok(buckets)
    })();
    match result {
        Ok(data) => Json(json!({"interval": "5m", "data": data,
            "sideSemantics": "Buckets retain raw source-side labels. No aggressor role is inferred.",
            "warning": "Empty five-minute intervals are omitted; trade counts are execution-level records."})).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}

#[derive(Clone, Copy)]
enum ThresholdMode {
    Fixed,
    MarketPercentile,
    GlobalPercentile,
    MedianMultiple,
}

impl ThresholdMode {
    fn parse(value: Option<&str>) -> Result<Self, Response> {
        match value {
            Some("fixed") => Ok(Self::Fixed),
            Some("market_percentile") => Ok(Self::MarketPercentile),
            Some("global_percentile") => Ok(Self::GlobalPercentile),
            Some("median_multiple") => Ok(Self::MedianMultiple),
            Some(_) => Err(bad(
                "threshold_mode must be fixed, market_percentile, global_percentile, or median_multiple",
            )),
            None => Err(bad("threshold_mode is required")),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::MarketPercentile => "market_percentile",
            Self::GlobalPercentile => "global_percentile",
            Self::MedianMultiple => "median_multiple",
        }
    }
}

#[derive(Deserialize, Default)]
pub struct LargeTradeQuery {
    market: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    side: Option<String>,
    min_notional: Option<f64>,
    max_notional: Option<f64>,
    limit: Option<usize>,
    offset: Option<usize>,
    cursor: Option<String>,
    threshold_mode: Option<String>,
    threshold_value: Option<f64>,
}

impl LargeTradeQuery {
    fn filter(&self) -> TradeFilter {
        TradeFilter {
            market: self.market.clone(),
            from_ms: self.from_ms,
            to_ms: self.to_ms,
            side: self.side.clone(),
            min_notional: self.min_notional,
            max_notional: self.max_notional,
            limit: self.limit,
            offset: self.offset,
            cursor: self.cursor.clone(),
        }
    }
}

pub async fn large(State(state): State<App>, Query(query): Query<LargeTradeQuery>) -> Response {
    let mode = match ThresholdMode::parse(query.threshold_mode.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let value = match query.threshold_value {
        Some(value) if value.is_finite() => value,
        Some(_) => return bad("threshold_value must be finite"),
        None => return bad("threshold_value is required"),
    };
    let valid_value = match mode {
        ThresholdMode::Fixed => value >= 0.0,
        ThresholdMode::MarketPercentile | ThresholdMode::GlobalPercentile => {
            (0.0..=100.0).contains(&value)
        }
        ThresholdMode::MedianMultiple => value > 0.0,
    };
    if !valid_value {
        return bad(
            "threshold_value must be non-negative for fixed, 0..=100 for percentiles, and greater than zero for median_multiple",
        );
    }
    let filter = query.filter();
    let (where_clause, params) = match filter.clause() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let limit = filter.limit();
    let offset = filter.offset();
    if filter.offset.unwrap_or(0) > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let mut cursor_params = Vec::new();
    let scope = format!("{where_clause}:{}:{value}", mode.label());
    let (page, cursor_clause) = match Page::ranked(
        "large-trades",
        &scope,
        &params,
        filter.cursor.as_deref(),
        offset,
        &mut cursor_params,
        "notional",
    ) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let connection = connect(&state)?;
        let mut query_params = Vec::new();
        let (candidates, threshold) = match mode {
            ThresholdMode::MarketPercentile => {
                query_params.extend(params.clone());
                query_params.push(Db::Double(value / 100.0));
                (format!(
                    "WITH scoped AS (SELECT timestamp,coin,side,price,size,trade_id,address,rowid,abs(price*size)::DOUBLE notional FROM market_executions WHERE {where_clause}),
                     thresholds AS (SELECT coin,quantile_cont(notional,?) threshold FROM scoped GROUP BY coin),
                     candidates AS (SELECT s.*,t.threshold FROM scoped s JOIN thresholds t USING(coin) WHERE s.notional>=t.threshold)"
                ), None)
            }
            _ => {
                let threshold = match mode {
                    ThresholdMode::Fixed => Some(value),
                    ThresholdMode::GlobalPercentile | ThresholdMode::MedianMultiple => {
                        let sql = if matches!(mode, ThresholdMode::GlobalPercentile) {
                            format!(
                                "SELECT quantile_cont(abs(price*size),?) FROM market_executions WHERE {where_clause}"
                            )
                        } else {
                            format!(
                                "SELECT median(abs(price*size))*? FROM market_executions WHERE {where_clause}"
                            )
                        };
                        let mut p = vec![Db::Double(
                            if matches!(mode, ThresholdMode::GlobalPercentile) {
                                value / 100.0
                            } else {
                                value
                            },
                        )];
                        p.extend(params.clone());
                        query_rows(&connection, &sql, p, |r| {
                            Ok(json!(r.get::<_, Option<f64>>(0)?))
                        })?
                        .first()
                        .and_then(Value::as_f64)
                    }
                    ThresholdMode::MarketPercentile => unreachable!(),
                };
                let t = threshold.unwrap_or(f64::MAX);
                query_params.push(Db::Double(t));
                query_params.extend(params.clone());
                query_params.push(Db::Double(t));
                (format!("WITH candidates AS (SELECT timestamp,coin,side,price,size,trade_id,address,rowid,
                    abs(price*size)::DOUBLE notional,?::DOUBLE threshold FROM market_executions
                    WHERE {where_clause} AND abs(price*size)>=?)"), threshold)
            }
        };
        query_params.extend(cursor_params);
        query_params.extend([Db::BigInt((limit + 1) as i64), Db::BigInt(offset as i64)]);
        let sql = format!("{candidates} SELECT timestamp::VARCHAR,coin,side,price,size,notional,trade_id::VARCHAR,threshold,{},notional::DOUBLE
            FROM candidates WHERE TRUE {cursor_clause} ORDER BY notional DESC,{} LIMIT ? OFFSET ?", pagination::PROJECTION, pagination::ORDER);
        let mut data = query_rows(&connection, &sql, query_params, |row| {
            page.mark_ranked(
                row,
                8,
                json!({
                    "timestamp": row.get::<_, String>(0)?, "market": row.get::<_, String>(1)?,
                    "side": row.get::<_, Option<String>>(2)?, "price": row.get::<_, f64>(3)?,
                    "size": row.get::<_, f64>(4)?, "notional": row.get::<_, f64>(5)?,
                    "tradeId": row.get::<_, String>(6)?, "threshold": row.get::<_, f64>(7)?
                }),
                Some(row.get::<_, f64>(13)?),
            )
        })?;
        let (has_more, next_cursor) = page.finish(&mut data, limit);
        Ok(
            json!({"data":data,"count":data.len(),"limit":limit,"offset":offset,"hasMore":has_more,
            "nextCursor":next_cursor,"thresholdMode":mode.label(),"thresholdValue":value,"threshold":threshold,
            "units":{"notional":"absolute price × size quote-asset proxy"},
            "sideSemantics":"Raw source-side labels are preserved."}),
        )
    })();
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}
