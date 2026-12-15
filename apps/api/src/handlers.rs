//! Filterable liquidation endpoints and per-account investigation endpoints.
//!
//! All SQL is parameterized; user input is never interpolated into statements.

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
use duckdb::{Connection, Row, params_from_iter, types::Value as Db};
use serde::Deserialize;
use serde_json::{Value, json};

const BUCKET_MS: i64 = 300_000;
const MAX_LIMIT: usize = 500;
const MAX_OFFSET: usize = 100_000;

fn bad(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
}

fn clamp_limit(limit: Option<usize>, default: usize) -> usize {
    limit.unwrap_or(default).clamp(1, MAX_LIMIT)
}

fn run(
    c: &Connection,
    sql: &str,
    params: Vec<Db>,
    mut f: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut q = c.prepare(sql)?;
    let mut rows = q.query(params_from_iter(params))?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(f(r)?);
    }
    Ok(out)
}

fn valid_address(address: &str) -> bool {
    address.len() == 42
        && address.starts_with("0x")
        && address[2..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Shared filters for liquidation queries. Time bounds are epoch milliseconds
/// (UTC); `from_ms` is inclusive and `to_ms` is exclusive.
#[derive(Deserialize, Default)]
pub struct LiqFilter {
    market: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    side: Option<String>,
    method: Option<String>,
    min_notional: Option<f64>,
    max_notional: Option<f64>,
    account: Option<String>,
    limit: Option<usize>,
    cursor: Option<String>,
}

impl LiqFilter {
    fn clause(&self) -> Result<(String, Vec<Db>), Response> {
        let mut sql = vec!["TRUE".to_string()];
        let mut p = Vec::new();
        if let Some(m) = &self.market {
            let m = m.trim();
            if m.is_empty()
                || m.len() > 64
                || !m
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
            {
                return Err(bad("market contains unsupported characters"));
            }
            sql.push("coin = ?".into());
            p.push(Db::Text(m.to_string()));
        }
        if let (Some(a), Some(b)) = (self.from_ms, self.to_ms)
            && a >= b
        {
            return Err(bad("from_ms must be earlier than to_ms"));
        }
        if let Some(a) = self.from_ms {
            sql.push("epoch_ms(timestamp) >= ?".into());
            p.push(Db::BigInt(a));
        }
        if let Some(b) = self.to_ms {
            sql.push("epoch_ms(timestamp) < ?".into());
            p.push(Db::BigInt(b));
        }
        if let Some(side) = &self.side {
            sql.push(
                match side.to_ascii_lowercase().as_str() {
                    "long" => "regexp_matches(direction,'Long$')",
                    "short" => "regexp_matches(direction,'Short$')",
                    "unknown" => "NOT regexp_matches(direction,'(Long|Short)$')",
                    _ => return Err(bad("side must be long, short, or unknown")),
                }
                .into(),
            );
        }
        if let Some(method) = &self.method {
            sql.push(
                match method.to_ascii_lowercase().as_str() {
                    "market" => "liquidation_method = 'market'",
                    "backstop" => "liquidation_method = 'backstop'",
                    "unknown" => {
                        "(liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop'))"
                    }
                    _ => return Err(bad("method must be market, backstop, or unknown")),
                }
                .into(),
            );
        }
        for (bound, op) in [(self.min_notional, ">="), (self.max_notional, "<=")] {
            if let Some(v) = bound {
                if !v.is_finite() || v < 0.0 {
                    return Err(bad("notional bounds must be finite and non-negative"));
                }
                sql.push(format!("abs(price*size) {op} ?"));
                p.push(Db::Double(v));
            }
        }
        if let (Some(a), Some(b)) = (self.min_notional, self.max_notional)
            && a > b
        {
            return Err(bad("min_notional must not exceed max_notional"));
        }
        if let Some(a) = &self.account {
            let a = a.trim().to_ascii_lowercase();
            if !valid_address(&a) {
                return Err(bad("account must be a 0x-prefixed 42-character address"));
            }
            sql.push("lower(address) = ?".into());
            p.push(Db::Text(a));
        }
        Ok((sql.join(" AND "), p))
    }
}

pub async fn liquidations(State(s): State<App>, Query(f): Query<LiqFilter>) -> Response {
    let (mut wh, mut params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let limit = clamp_limit(f.limit, 100);
    let scope_params = params.clone();
    let (page, clause) = match Page::ranked(
        "liquidations",
        &wh,
        &scope_params,
        f.cursor.as_deref(),
        0,
        &mut params,
        "abs(price*size)::DOUBLE",
    ) {
        Ok(value) => value,
        Err(e) => return e,
    };
    wh.push_str(&clause);
    params.push(Db::BigInt((limit + 1) as i64));
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT timestamp::VARCHAR,coin,address,direction,liquidation_method,price,size,realized_pnl,trade_id,{},abs(price*size)::DOUBLE \
         FROM liquidation_fills WHERE {wh} ORDER BY abs(price*size)::DOUBLE DESC, {} LIMIT ?",
        pagination::PROJECTION,
        pagination::ORDER
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        run(&c, &sql, params, |r| {
            let price: f64 = r.get(5)?;
            let size: f64 = r.get(6)?;
            page.mark_ranked(
                r,
                9,
                json!(crate::schemas::LiquidationRecord {
                    timestamp: r.get(0)?,
                    market: r.get(1)?,
                    account: r.get(2)?,
                    direction: r.get(3)?,
                    method: r.get(4)?,
                    price,
                    size,
                    notional: (price * size).abs(),
                    realized_pnl: r.get(7)?,
                    trade_id: r.get::<_, u64>(8)?.to_string(),
                }),
                Some(r.get::<_, f64>(14)?),
            )
        })
    })();
    match result {
        Ok(mut v) => {
            let (has_more, next_cursor) = page.finish(&mut v, limit);
            Json(json!({
            "data": v, "count": v.len(), "limit":limit,"hasMore":has_more,"nextCursor":next_cursor,
            "units": {"notional": "USDC proxy per fill"},
            "warning": "Rows are liquidation fills, not unique liquidation events."
        }))
        .into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidation_timeline(State(s): State<App>, Query(f): Query<LiqFilter>) -> Response {
    let (wh, params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%{BUCKET_MS} AS bucket,\
         sum(abs(price*size)),\
         sum(CASE WHEN regexp_matches(direction,'Long$') THEN abs(price*size) ELSE 0 END),\
         sum(CASE WHEN regexp_matches(direction,'Short$') THEN abs(price*size) ELSE 0 END),count(*) \
         FROM liquidation_fills WHERE {wh} GROUP BY 1 ORDER BY 1"
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        let mut cumulative = 0.0;
        run(&c, &sql, params, |r| {
            let notional = r.get::<_, f64>(1)?;
            cumulative += notional;
            Ok(json!({
                "timestampMs": r.get::<_, i64>(0)?, "notional": notional,
                "longNotional": r.get::<_, f64>(2)?, "shortNotional": r.get::<_, f64>(3)?,
                "fills": r.get::<_, i64>(4)?, "cumulativeNotional": cumulative
            }))
        })
    })();
    match result {
        Ok(v) => Json(json!({
            "interval": "5m", "data": v,
            "units": {"notional": "USDC price × size proxy"},
            "warning": "Empty intervals are omitted; cumulative values include observed fills through each bucket."
        }))
        .into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidation_markets(State(s): State<App>, Query(f): Query<LiqFilter>) -> Response {
    let (wh, mut params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let limit = clamp_limit(f.limit, 50);
    params.push(Db::BigInt(limit as i64));
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "SELECT coin,count(*),sum(n),\
         sum(CASE WHEN regexp_matches(direction,'Long$') THEN n ELSE 0 END),\
         sum(CASE WHEN regexp_matches(direction,'Short$') THEN n ELSE 0 END),\
         count(DISTINCT address),sum(n)/sum(sum(n)) OVER () \
         FROM (SELECT coin,address,direction,abs(price*size) n FROM liquidation_fills WHERE {wh}) \
         GROUP BY coin ORDER BY 3 DESC, coin LIMIT ?"
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        run(&c, &sql, params, |r| {
            Ok(json!({
                "market": r.get::<_, String>(0)?, "fills": r.get::<_, i64>(1)?,
                "notional": r.get::<_, f64>(2)?, "longNotional": r.get::<_, f64>(3)?,
                "shortNotional": r.get::<_, f64>(4)?, "accounts": r.get::<_, i64>(5)?,
                "shareOfFilteredNotional": r.get::<_, f64>(6)?
            }))
        })
    })();
    match result {
        Ok(v) => Json(json!({
            "data": v, "count": v.len(),
            "units": {"notional": "USDC price × size proxy"},
            "warning": "Fill counts are not unique liquidation events; shares are relative to the filtered selection, not all markets."
        }))
        .into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidation_summary(State(s): State<App>, Query(f): Query<LiqFilter>) -> Response {
    let (wh, params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let summary = run(
            &c,
            &format!(
                "SELECT count(*),sum(abs(price*size)),count(DISTINCT address),count(DISTINCT coin),\
                 sum(CASE WHEN regexp_matches(direction,'Long$') THEN abs(price*size) ELSE 0 END),\
                 sum(CASE WHEN regexp_matches(direction,'Short$') THEN abs(price*size) ELSE 0 END),\
                 sum(CASE WHEN liquidation_method='market' THEN abs(price*size) ELSE 0 END),\
                 sum(CASE WHEN liquidation_method='backstop' THEN abs(price*size) ELSE 0 END),\
                 sum(CASE WHEN liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop') THEN abs(price*size) ELSE 0 END)\
                 FROM liquidation_fills WHERE {wh}"
            ),
            params.clone(),
            |r| Ok(json!({
                "fills": r.get::<_, i64>(0)?, "notional": r.get::<_, Option<f64>>(1)?,
                "accounts": r.get::<_, i64>(2)?, "markets": r.get::<_, i64>(3)?,
                "longNotional": r.get::<_, Option<f64>>(4)?, "shortNotional": r.get::<_, Option<f64>>(5)?,
                "marketNotional": r.get::<_, Option<f64>>(6)?, "backstopNotional": r.get::<_, Option<f64>>(7)?,
                "unknownMethodNotional": r.get::<_, Option<f64>>(8)?
            })),
        )?.into_iter().next().unwrap_or(Value::Null);
        let by_method = run(
            &c,
            &format!(
                "SELECT coalesce(liquidation_method,'unknown'),count(*),sum(abs(price*size)) FROM liquidation_fills WHERE {wh} GROUP BY 1 ORDER BY 3 DESC"
            ),
            params.clone(),
            |r| {
                Ok(
                    json!({"method": r.get::<_, String>(0)?, "fills": r.get::<_, i64>(1)?, "notional": r.get::<_, f64>(2)?}),
                )
            },
        )?;
        let top_markets = run(
            &c,
            &format!(
                "SELECT coin,count(*),sum(abs(price*size)) FROM liquidation_fills WHERE {wh} GROUP BY coin ORDER BY 3 DESC LIMIT 10"
            ),
            params.clone(),
            |r| {
                Ok(
                    json!({"market": r.get::<_, String>(0)?, "fills": r.get::<_, i64>(1)?, "notional": r.get::<_, f64>(2)?}),
                )
            },
        )?;
        let top_accounts = run(
            &c,
            &format!(
                "SELECT address,count(*),sum(abs(price*size)) FROM liquidation_fills WHERE {wh} GROUP BY address ORDER BY 3 DESC LIMIT 10"
            ),
            params,
            |r| {
                Ok(
                    json!({"address": r.get::<_, String>(0)?, "fills": r.get::<_, i64>(1)?, "notional": r.get::<_, f64>(2)?}),
                )
            },
        )?;
        let mut result = summary;
        result["byMethod"] = json!(by_method);
        result["topMarkets"] = json!(top_markets);
        result["topAccounts"] = json!(top_accounts);
        result["units"] = json!({"notional": "USDC price × size proxy"});
        result["sideSemantics"] =
            json!("Position direction suffix (Long/Short); unknown values remain unclassified.");
        result["warning"] = json!(
            "Fill counts are not unique liquidation events; concentration is descriptive and does not imply causation."
        );
        Ok(result)
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidation_heatmap(State(s): State<App>, Query(f): Query<LiqFilter>) -> Response {
    let (wh, params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "WITH top_markets AS (\
           SELECT coin,sum(abs(price*size)) AS n FROM liquidation_fills WHERE {wh} GROUP BY coin ORDER BY n DESC LIMIT 20\
         ), buckets AS (\
           SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%{BUCKET_MS} AS timestamp_ms,coin,\
                  sum(abs(price*size)) AS notional,count(*) AS fills\
           FROM liquidation_fills WHERE {wh} AND coin IN (SELECT coin FROM top_markets)\
           GROUP BY 1,2\
         ) SELECT timestamp_ms,coin,notional,fills FROM buckets ORDER BY timestamp_ms,coin"
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        run(&c, &sql, [params.clone(), params].concat(), |r| {
            Ok(json!({
                "timestampMs": r.get::<_, i64>(0)?, "market": r.get::<_, String>(1)?,
                "notional": r.get::<_, f64>(2)?, "fills": r.get::<_, i64>(3)?
            }))
        })
    })();
    match result {
        Ok(data) => Json(json!({"interval": "5m", "data": data, "marketLimit": 20,
            "warning": "Heatmap shows the 20 highest-notional markets within the filtered selection; empty intervals are omitted."})).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidation_impact(State(s): State<App>, Query(f): Query<LiqFilter>) -> Response {
    let (wh, params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let sql = format!(
        "WITH selected AS (\
           SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%{BUCKET_MS} AS bucket,coin,abs(price*size) AS n\
           FROM liquidation_fills WHERE {wh}\
         ), market_totals AS (SELECT coin,sum(n) AS n FROM selected GROUP BY coin ORDER BY n DESC LIMIT 20),\
         liq AS (SELECT bucket,coin,sum(n) AS notional,count(*) AS fills FROM selected\
           WHERE coin IN (SELECT coin FROM market_totals) GROUP BY 1,2),\
         prices AS (SELECT epoch_ms(e.timestamp)-epoch_ms(e.timestamp)%{BUCKET_MS} AS bucket,e.coin,\
           first(e.price ORDER BY e.timestamp,e.trade_id) AS open,\
           last(e.price ORDER BY e.timestamp,e.trade_id) AS close\
           FROM market_executions e JOIN (SELECT DISTINCT bucket,coin FROM liq) b\
           ON e.coin=b.coin AND epoch_ms(e.timestamp)-epoch_ms(e.timestamp)%{BUCKET_MS}=b.bucket\
           GROUP BY 1,2)\
         SELECT liq.bucket,liq.coin,liq.notional,liq.fills,prices.open,prices.close\
         FROM liq LEFT JOIN prices USING(bucket,coin) ORDER BY liq.bucket,liq.coin"
    );
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&s)?;
        run(&c, &sql, params, |r| {
            let open = r.get::<_, Option<f64>>(4)?;
            let close = r.get::<_, Option<f64>>(5)?;
            Ok(json!({
                "timestampMs": r.get::<_, i64>(0)?, "market": r.get::<_, String>(1)?,
                "notional": r.get::<_, f64>(2)?, "fills": r.get::<_, i64>(3)?,
                "open": open, "close": close,
                "priceChangePct": open.zip(close).filter(|(a, _)| *a != 0.0).map(|(a, b)| (b / a - 1.0) * 100.0)
            }))
        })
    })();
    match result {
        Ok(data) => Json(json!({"interval": "5m", "data": data,
            "warning": "Price change uses first and last observed market execution in each bucket. It is descriptive and does not imply liquidation caused the move."})).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn liquidation_distribution(
    State(s): State<App>,
    Query(f): Query<LiqFilter>,
) -> Response {
    let (wh, params) = match f.clause() {
        Ok(x) => x,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let bucket_sql = format!(
        "SELECT CASE WHEN n<100 THEN 0 WHEN n<1000 THEN 1 WHEN n<10000 THEN 2 \
         WHEN n<100000 THEN 3 WHEN n<1000000 THEN 4 ELSE 5 END b,count(*),sum(n) \
         FROM (SELECT abs(price*size) n FROM liquidation_fills WHERE {wh}) GROUP BY 1 ORDER BY 1"
    );
    let summary_sql = format!(
        "SELECT count(*),sum(n),max(n),quantile_cont(n,0.5),quantile_cont(n,0.9),quantile_cont(n,0.99) \
         FROM (SELECT abs(price*size) n FROM liquidation_fills WHERE {wh})"
    );
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let found = run(&c, &bucket_sql, params.clone(), |r| {
            Ok(json!([
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, f64>(2)?
            ]))
        })?;
        let summary = run(&c, &summary_sql, params, |r| {
            Ok(json!({
                "fills": r.get::<_, i64>(0)?, "notional": r.get::<_, Option<f64>>(1)?,
                "largest": r.get::<_, Option<f64>>(2)?,
                "percentiles": {
                    "p50": r.get::<_, Option<f64>>(3)?, "p90": r.get::<_, Option<f64>>(4)?,
                    "p99": r.get::<_, Option<f64>>(5)?
                }
            }))
        })?;
        let summary = summary.into_iter().next().unwrap_or(Value::Null);
        let total_fills = summary["fills"].as_i64().unwrap_or(0) as f64;
        let total_notional = summary["notional"].as_f64().unwrap_or(0.0);
        let labels = [
            "Below $100",
            "$100–$1,000",
            "$1,000–$10,000",
            "$10,000–$100,000",
            "$100,000–$1 million",
            "$1 million and above",
        ];
        let buckets: Vec<Value> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let (fills, notional) = found
                    .iter()
                    .find(|b| b[0].as_i64() == Some(i as i64))
                    .map(|b| (b[1].as_i64().unwrap_or(0), b[2].as_f64().unwrap_or(0.0)))
                    .unwrap_or((0, 0.0));
                json!({
                    "bucket": label, "fills": fills, "notional": notional,
                    "fillShare": if total_fills > 0.0 { fills as f64 / total_fills } else { 0.0 },
                    "notionalShare": if total_notional > 0.0 { notional / total_notional } else { 0.0 }
                })
            })
            .collect();
        Ok(json!({"summary": summary, "buckets": buckets}))
    })();
    match result {
        Ok(mut v) => {
            v["units"] = json!({"notional": "USDC price × size proxy per fill"});
            v["warning"] = json!(
                "Distribution is over liquidation fills, not unique liquidation events. Percentiles of the whole selection are retrospective measures."
            );
            Json(v).into_response()
        }
        Err(e) => data_error(e).into_response(),
    }
}

fn parse_address(address: &str) -> Result<String, Response> {
    let a = address.trim().to_ascii_lowercase();
    if valid_address(&a) {
        Ok(a)
    } else {
        Err(bad("address must be a 0x-prefixed 42-character address"))
    }
}

const ACCOUNT_WARNING: &str = "Account-side turnover includes both sides of market executions and is not unique market volume. \
Realized PnL and fees are totals of observed source rows, not complete profitability. Addresses are pseudonymous; no identity or intent is inferred.";

pub async fn account_detail(State(s): State<App>, Path(address): Path<String>) -> Response {
    let address = match parse_address(&address) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Option<Value>> {
        let c = connect(&s)?;
        let (fills, liq_fills) = futures_free(&c, &address)?;
        if fills == 0 && liq_fills == 0 {
            return Ok(None);
        }
        let a = &address;
        let activity = run(
            &c,
            "SELECT count(*),count(DISTINCT coin),min(timestamp)::VARCHAR,max(timestamp)::VARCHAR,\
             sum(abs(price*size)),sum(coalesce(realized_pnl,0)),sum(abs(coalesce(fee,0))),\
             max(abs(price*size)),count(*) FILTER (WHERE direction LIKE 'Open%'),\
             count(*) FILTER (WHERE direction LIKE 'Close%') \
             FROM account_fills WHERE lower(address)=?",
            vec![Db::Text(a.clone())],
            |r| {
                Ok(json!({
                    "fillRows": r.get::<_, i64>(0)?, "markets": r.get::<_, i64>(1)?,
                    "firstObserved": r.get::<_, Option<String>>(2)?,
                    "lastObserved": r.get::<_, Option<String>>(3)?,
                    "accountSideTurnover": r.get::<_, Option<f64>>(4)?,
                    "realizedPnl": r.get::<_, Option<f64>>(5)?, "fees": r.get::<_, Option<f64>>(6)?,
                    "largestFillNotional": r.get::<_, Option<f64>>(7)?,
                    "openingFillRows": r.get::<_, i64>(9 - 1)?,
                    "closingFillRows": r.get::<_, i64>(9)?
                }))
            },
        )?;
        let liq = run(
            &c,
            "SELECT count(*),sum(abs(price*size)),max(abs(price*size)) FROM liquidation_fills WHERE lower(address)=?",
            vec![Db::Text(a.clone())],
            |r| {
                Ok(json!({
                    "fills": r.get::<_, i64>(0)?, "notional": r.get::<_, Option<f64>>(1)?,
                    "largestFillNotional": r.get::<_, Option<f64>>(2)?
                }))
            },
        )?;
        Ok(Some(json!({
            "address": address, "activity": activity.first(), "liquidations": liq.first()
        })))
    })();
    match result {
        Ok(Some(mut v)) => {
            v["units"] = json!({"notional": "USDC price × size proxy"});
            v["warning"] = json!(ACCOUNT_WARNING);
            Json(v).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no observed records for this address in the event window"})),
        )
            .into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

fn futures_free(c: &Connection, address: &str) -> duckdb::Result<(i64, i64)> {
    let mut q = c.prepare(
        "SELECT (SELECT count(*) FROM account_fills WHERE lower(address)=?),\
         (SELECT count(*) FROM liquidation_fills WHERE lower(address)=?)",
    )?;
    let mut rows = q.query([address, address])?;
    let r = rows.next()?.unwrap();
    Ok((r.get(0)?, r.get(1)?))
}

#[derive(Deserialize, Default)]
pub struct ActivityQuery {
    limit: Option<usize>,
    offset: Option<usize>,
    cursor: Option<String>,
}

pub async fn account_activity(
    State(s): State<App>,
    Path(address): Path<String>,
    Query(p): Query<ActivityQuery>,
) -> Response {
    let address = match parse_address(&address) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let limit = clamp_limit(p.limit, 100);
    let offset = p.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let mut history_cursor_params = Vec::new();
    let (history_page, history_clause) = match Page::reverse(
        "account-activity",
        &address,
        p.cursor.as_deref(),
        offset,
        &mut history_cursor_params,
    ) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Option<Value>> {
        let c = connect(&s)?;
        let (fills, liq_fills) = futures_free(&c, &address)?;
        if fills == 0 && liq_fills == 0 {
            return Ok(None);
        }
        let a = || vec![Db::Text(address.clone())];
        let markets = run(
            &c,
            "SELECT coin,count(*),sum(abs(price*size)),sum(coalesce(realized_pnl,0)),sum(abs(coalesce(fee,0))) \
             FROM account_fills WHERE lower(address)=? GROUP BY coin ORDER BY 3 DESC, coin",
            a(),
            |r| {
                Ok(json!({
                    "market": r.get::<_, String>(0)?, "fillRows": r.get::<_, i64>(1)?,
                    "accountSideTurnover": r.get::<_, f64>(2)?, "realizedPnl": r.get::<_, f64>(3)?,
                    "fees": r.get::<_, f64>(4)?
                }))
            },
        )?;
        let directions = run(
            &c,
            "SELECT direction,count(*),sum(abs(price*size)) FROM account_fills \
             WHERE lower(address)=? GROUP BY 1 ORDER BY 2 DESC, 1",
            a(),
            |r| {
                Ok(json!({
                    "direction": r.get::<_, Option<String>>(0)?, "fillRows": r.get::<_, i64>(1)?,
                    "accountSideTurnover": r.get::<_, f64>(2)?
                }))
            },
        )?;
        let size_bins = run(
            &c,
            "SELECT CASE WHEN n<100 THEN 0 WHEN n<1000 THEN 1 WHEN n<10000 THEN 2 \
             WHEN n<100000 THEN 3 WHEN n<1000000 THEN 4 ELSE 5 END bucket,count(*),sum(n) \
             FROM (SELECT abs(price*size) n FROM account_fills WHERE lower(address)=?) GROUP BY 1 ORDER BY 1",
            a(),
            |r| {
                Ok(json!([
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, f64>(2)?
                ]))
            },
        )?;
        let size_summary = run(
            &c,
            "SELECT count(*),sum(n),max(n),quantile_cont(n,0.5),quantile_cont(n,0.9),quantile_cont(n,0.99) \
             FROM (SELECT abs(price*size) n FROM account_fills WHERE lower(address)=?)",
            a(),
            |r| Ok(json!({
                "fillRows": r.get::<_, i64>(0)?, "notional": r.get::<_, Option<f64>>(1)?,
                "largest": r.get::<_, Option<f64>>(2)?,
                "percentiles": {"p50": r.get::<_, Option<f64>>(3)?, "p90": r.get::<_, Option<f64>>(4)?, "p99": r.get::<_, Option<f64>>(5)?}
            })),
        )?.into_iter().next().unwrap_or(Value::Null);
        let total_size_rows = size_summary["fillRows"].as_i64().unwrap_or(0) as f64;
        let total_size_notional = size_summary["notional"].as_f64().unwrap_or(0.0);
        let size_labels = [
            "Below $100",
            "$100–$1,000",
            "$1,000–$10,000",
            "$10,000–$100,000",
            "$100,000–$1 million",
            "$1 million and above",
        ];
        let size_buckets: Vec<Value> = size_labels.iter().enumerate().map(|(i, label)| {
            let (fills, notional) = size_bins.iter().find(|b| b[0].as_i64() == Some(i as i64))
                .map(|b| (b[1].as_i64().unwrap_or(0), b[2].as_f64().unwrap_or(0.0)))
                .unwrap_or((0, 0.0));
            json!({"bucket": label, "fillRows": fills, "notional": notional,
                "fillShare": if total_size_rows > 0.0 { fills as f64 / total_size_rows } else { 0.0 },
                "notionalShare": if total_size_notional > 0.0 { notional / total_size_notional } else { 0.0 }})
        }).collect();
        let trade_size_distribution = json!({"summary": size_summary, "buckets": size_buckets,
            "warning": "Distribution counts source account-fill rows, including both sides of ordinary executions; it is not a unique trade distribution."});
        let position_direction_transitions = run(
            &c,
            "WITH ordered AS (SELECT timestamp,trade_id,direction,lag(direction) OVER (ORDER BY timestamp,trade_id) previous_direction,\
             row_number() OVER (ORDER BY timestamp,trade_id) sequence FROM account_fills WHERE lower(address)=?) \
             SELECT timestamp::VARCHAR,previous_direction,direction FROM ordered \
             WHERE sequence>1 AND previous_direction IS DISTINCT FROM direction ORDER BY timestamp,trade_id LIMIT 500",
            a(),
            |r| {
                Ok(json!({
                    "timestamp": r.get::<_, String>(0)?, "fromDirection": r.get::<_, Option<String>>(1)?,
                    "toDirection": r.get::<_, Option<String>>(2)?
                }))
            },
        )?;
        let mut cumulative = 0.0;
        let timeline = run(
            &c,
            &format!(
                "SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%{BUCKET_MS},count(*),\
                 sum(abs(price*size)),sum(coalesce(realized_pnl,0)) \
                 FROM account_fills WHERE lower(address)=? GROUP BY 1 ORDER BY 1"
            ),
            a(),
            |r| {
                let pnl = r.get::<_, f64>(3)?;
                cumulative += pnl;
                Ok(json!({
                    "timestampMs": r.get::<_, i64>(0)?, "fillRows": r.get::<_, i64>(1)?,
                    "accountSideTurnover": r.get::<_, f64>(2)?, "realizedPnl": pnl,
                    "cumulativeRealizedPnl": cumulative
                }))
            },
        )?;
        let mut params = a();
        params.extend(history_cursor_params);
        params.push(Db::BigInt(limit as i64 + 1));
        params.push(Db::BigInt(offset as i64));
        let mut history = run(
            &c,
            &format!(
                "SELECT timestamp::VARCHAR,coin,side,direction,price,size,realized_pnl,fee,crossed,trade_id,{} \
             FROM account_fills WHERE lower(address)=? {history_clause} ORDER BY epoch_us(timestamp) DESC,coin DESC,trade_id::VARCHAR DESC,coalesce(address,'') DESC,rowid DESC LIMIT ? OFFSET ?",
                pagination::PROJECTION
            ),
            params,
            |r| {
                let price: f64 = r.get(4)?;
                let size: f64 = r.get(5)?;
                history_page.mark(r, 10, json!({
                    "timestamp": r.get::<_, String>(0)?, "market": r.get::<_, String>(1)?,
                    "side": r.get::<_, Option<String>>(2)?, "direction": r.get::<_, Option<String>>(3)?,
                    "price": price, "size": size, "notional": (price * size).abs(),
                    "realizedPnl": r.get::<_, Option<f64>>(6)?, "fee": r.get::<_, Option<f64>>(7)?,
                    "crossed": r.get::<_, Option<bool>>(8)?,
                    "tradeId": r.get::<_, u64>(9)?.to_string()
                }))
            },
        )?;
        let (has_more, next_cursor) = history_page.finish(&mut history, limit);
        let mut lparams = a();
        lparams.push(Db::BigInt(limit as i64));
        let liquidations = run(
            &c,
            "SELECT timestamp::VARCHAR,coin,direction,liquidation_method,price,size,realized_pnl,trade_id \
             FROM liquidation_fills WHERE lower(address)=? ORDER BY timestamp DESC, trade_id DESC LIMIT ?",
            lparams,
            |r| {
                let price: f64 = r.get(4)?;
                let size: f64 = r.get(5)?;
                Ok(json!({
                    "timestamp": r.get::<_, String>(0)?, "market": r.get::<_, String>(1)?,
                    "direction": r.get::<_, String>(2)?,
                    "method": r.get::<_, Option<String>>(3)?, "price": price, "size": size,
                    "notional": (price * size).abs(), "realizedPnl": r.get::<_, Option<f64>>(6)?,
                    "tradeId": r.get::<_, u64>(7)?.to_string()
                }))
            },
        )?;
        Ok(Some(json!({
            "address": address, "marketBreakdown": markets, "directionBreakdown": directions,
            "tradeSizeDistribution": trade_size_distribution,
            "positionDirectionTransitions": position_direction_transitions,
            "realizedPnlTimeline": {"interval": "5m", "data": timeline},
            "executionHistory": {"data": history, "limit": limit, "offset": offset, "hasMore": has_more, "nextCursor":next_cursor},
            "liquidationHistory": liquidations
        })))
    })();
    match result {
        Ok(Some(mut v)) => {
            v["units"] = json!({"notional": "USDC price × size proxy", "realizedPnl": "USDC as reported by source rows"});
            v["warning"] = json!(ACCOUNT_WARNING);
            Json(v).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no observed records for this address in the event window"})),
        )
            .into_response(),
        Err(e) => data_error(e).into_response(),
    }
}
