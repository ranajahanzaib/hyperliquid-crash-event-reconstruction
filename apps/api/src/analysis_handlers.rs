//! Cross-market analysis and event metadata derived from observed source tables.
use crate::{App, connect, data_error};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use crash_analytics::market_series::{
    bars, by_market, correlation_coefficient, market_names, returns,
};
use duckdb::{Row, params_from_iter, types::Value as Db};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
};

const MAX_MARKETS: usize = 25;
const MAX_WINDOW_MS: i64 = 86_400_000;
const DEFAULT_FROM: i64 = 1_760_054_400_000;
const DEFAULT_TO: i64 = 1_760_140_800_000;

#[derive(Deserialize, Default)]
pub struct WindowQuery {
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    market: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize, Default)]
pub struct CompareQuery {
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    markets: Option<String>,
    interval: Option<String>,
    method: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct LagQuery {
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    market: Option<String>,
    other_market: Option<String>,
    interval: Option<String>,
    method: Option<String>,
    max_lag: Option<usize>,
}

#[derive(Deserialize, Default)]
pub struct SyncQuery {
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    interval: Option<String>,
    threshold_pct: Option<f64>,
}

fn bad(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error":message}))).into_response()
}
fn default_from() -> i64 {
    DEFAULT_FROM
}
fn default_to() -> i64 {
    DEFAULT_TO
}
fn window(from: Option<i64>, to: Option<i64>) -> Result<(i64, i64), Response> {
    let a = from.unwrap_or_else(default_from);
    let b = to.unwrap_or_else(default_to);
    if a >= b {
        return Err(bad("from_ms must be earlier than to_ms"));
    }
    if b.saturating_sub(a) > MAX_WINDOW_MS {
        return Err(bad("analysis window cannot exceed 86400000 ms"));
    }
    Ok((a, b))
}
fn interval(value: Option<&str>) -> Result<(&'static str, i64), Response> {
    match value.unwrap_or("5m") {
        "5m" => Ok(("5m", 300_000)),
        "15m" => Ok(("15m", 900_000)),
        "30m" => Ok(("30m", 1_800_000)),
        "1h" => Ok(("1h", 3_600_000)),
        _ => Err(bad("interval must be 5m, 15m, 30m, or 1h")),
    }
}
fn valid_market(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
}
fn query_rows(
    c: &duckdb::Connection,
    sql: &str,
    params: Vec<Db>,
    mut map: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut q = c.prepare(sql)?;
    let mut rows = q.query(params_from_iter(params))?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(map(row)?);
    }
    Ok(out)
}
fn method(value: Option<&str>) -> Result<bool, Response> {
    match value.unwrap_or("pearson") {
        "pearson" => Ok(false),
        "spearman" => Ok(true),
        _ => Err(bad("method must be pearson or spearman")),
    }
}
fn coverage_json(from: i64, to: i64) -> Value {
    json!({"fromMs":from,"toMs":to,"toExclusive":true,"priceBasis":"observed executions; not mark price","historicalOrderbookAvailable":false})
}

pub async fn coverage(State(s): State<App>) -> Response {
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let rows = query_rows(
            &c,
            "SELECT 'accountFills' AS name,count(*),min(epoch_ms(timestamp)),max(epoch_ms(timestamp)) FROM account_fills UNION ALL SELECT 'marketExecutions',count(*),min(epoch_ms(timestamp)),max(epoch_ms(timestamp)) FROM market_executions UNION ALL SELECT 'liquidations',count(*),min(epoch_ms(timestamp)),max(epoch_ms(timestamp)) FROM liquidation_fills",
            vec![],
            |r| {
                Ok(
                    json!({"dataset":r.get::<_,String>(0)?,"rows":r.get::<_,i64>(1)?,"firstTimestampMs":r.get::<_,Option<i64>>(2)?,"lastTimestampMs":r.get::<_,Option<i64>>(3)?}),
                )
            },
        )?;
        let candles = query_rows(
            &c,
            "SELECT '1s' interval,count(*) rows,min(timestamp_ms) firstTimestampMs,max(timestamp_ms) lastTimestampMs FROM candles_1s UNION ALL SELECT '1m',count(*),min(timestamp_ms),max(timestamp_ms) FROM candles_1m UNION ALL SELECT '5m',count(*),min(timestamp_ms),max(timestamp_ms) FROM candles_5m",
            vec![],
            |r| {
                Ok(
                    json!({"interval":r.get::<_,String>(0)?,"rows":r.get::<_,i64>(1)?,"firstTimestampMs":r.get::<_,Option<i64>>(2)?,"lastTimestampMs":r.get::<_,Option<i64>>(3)?}),
                )
            },
        )?;
        Ok(
            json!({"eventWindow":coverage_json(DEFAULT_FROM,DEFAULT_TO),"datasets":rows,"candles":candles,"provenance":"Coverage is measured from local canonical DuckDB tables; empty ranges are not interpolated."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

fn btc_phases(c: &duckdb::Connection) -> duckdb::Result<Value> {
    let data = bars(c, "5m", DEFAULT_FROM, DEFAULT_TO, Some("BTC"))?;
    if data.len() < 2 {
        return Ok(json!({"event":Value::Null,"phases":[]}));
    }
    let first = data[0].timestamp_ms;
    let end = data.last().unwrap().timestamp_ms + 300_000;
    let mut peak = data[0].high;
    let mut peak_time = first;
    let mut worst = 0.0;
    let mut trough_time = first;
    let mut trough = data[0].low;
    for b in &data {
        if b.high > peak {
            peak = b.high;
            peak_time = b.timestamp_ms;
        }
        let dd = b.low / peak - 1.0;
        if dd < worst {
            worst = dd;
            trough_time = b.timestamp_ms;
            trough = b.low;
        }
    }
    let crash_end = (trough_time + 300_000).min(end);
    let phases = json!([{"phase":"pre-crash","fromMs":first,"toMs":peak_time,"toExclusive":true},{"phase":"crash","fromMs":peak_time,"toMs":crash_end,"toExclusive":true},{"phase":"post-trough","fromMs":crash_end,"toMs":end,"toExclusive":true}]);
    Ok(
        json!({"event":{"id":"october-10-2025","market":"BTC","peakTimestampMs":peak_time,"peakPrice":peak,"troughTimestampMs":trough_time,"troughPrice":trough,"peakToTroughDrawdownPct":worst*100.0,"coverage":{"fromMs":first,"toMs":end,"toExclusive":true}},"phases":phases}),
    )
}

fn attach_detected_phases(c: &duckdb::Connection, value: &mut Value) -> duckdb::Result<()> {
    let phases = query_rows(
        c,
        "SELECT market,phase,from_ms,to_ms,to_exclusive,available_at_ms,detection_mode FROM event_phases ORDER BY from_ms,to_ms",
        vec![],
        |r| {
            Ok(
                json!({"market":r.get::<_,String>(0)?,"phase":r.get::<_,String>(1)?,
            "fromMs":r.get::<_,i64>(2)?,"toMs":r.get::<_,i64>(3)?,"toExclusive":r.get::<_,bool>(4)?,
            "availableAtMs":r.get::<_,i64>(5)?,"mode":r.get::<_,String>(6)?}),
            )
        },
    )?;
    let metadata = query_rows(
        c,
        "SELECT market,detection_mode,as_of_ms,config_json,methodology FROM event_detection_metadata",
        vec![],
        |r| {
            let config: String = r.get(3)?;
            Ok(
                json!({"market":r.get::<_,String>(0)?,"mode":r.get::<_,String>(1)?,
                "asOfMs":r.get::<_,i64>(2)?,"config":serde_json::from_str::<Value>(&config).unwrap_or(Value::Null),
                "methodology":r.get::<_,String>(4)?}),
            )
        },
    )?;
    value["phases"] = json!(phases);
    value["detection"] = metadata.into_iter().next().unwrap_or(Value::Null);
    Ok(())
}

pub async fn events(State(s): State<App>) -> Response {
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let mut v = btc_phases(&c)?;
        attach_detected_phases(&c, &mut v)?;
        v["events"] = if v["event"].is_null() {
            json!([])
        } else {
            json!([v["event"].clone()])
        };
        v["coverage"] = coverage_json(DEFAULT_FROM, DEFAULT_TO);
        v["units"] = json!({"price":"observed execution quote-asset units","drawdown":"percent from running high"});
        v["provenance"] = json!(
            "BTC phase boundaries are descriptive and derived from observed five-minute execution candles."
        );
        Ok(v)
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}
pub async fn phases(State(s): State<App>) -> Response {
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let mut v = btc_phases(&c)?;
        attach_detected_phases(&c, &mut v)?;
        v["coverage"] = coverage_json(DEFAULT_FROM, DEFAULT_TO);
        v["units"] = json!({"timestamp":"UTC epoch milliseconds","price":"observed execution quote-asset units"});
        v["provenance"] = json!(
            "Phase boundaries use observed BTC five-minute candle highs and lows; they are retrospective descriptive intervals."
        );
        v["methodology"] = json!(crash_event_detection::METHODOLOGY);
        Ok(v)
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn annotations(State(s): State<App>, Query(q): Query<WindowQuery>) -> Response {
    let (from, to) = match window(q.from_ms, q.to_ms) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    if let Some(m) = q.market.as_deref()
        && !valid_market(m)
    {
        return bad("market contains unsupported characters");
    }
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let mut sql="SELECT annotation_type,timestamp_ms,market,liquidation_fills,notional,value,threshold,available_at_ms,detection_mode,provenance,scope FROM event_annotations WHERE timestamp_ms>=? AND timestamp_ms<?".to_string();
        let mut p = vec![Db::BigInt(from), Db::BigInt(to)];
        if let Some(m) = &q.market {
            sql.push_str(" AND market=?");
            p.push(Db::Text(m.clone()));
        }
        sql.push_str(" ORDER BY CASE WHEN annotation_type='liquidation-intensity' THEN 1 ELSE 0 END, CASE WHEN annotation_type='liquidation-intensity' THEN notional END DESC, timestamp_ms DESC,market LIMIT ?");
        p.push(Db::BigInt(limit as i64));
        let data = query_rows(&c, &sql, p, |r| {
            Ok(
                json!({"type":r.get::<_,String>(0)?,"timestampMs":r.get::<_,i64>(1)?,"market":r.get::<_,Option<String>>(2)?,
                    "fills":r.get::<_,Option<i64>>(3)?,"notional":r.get::<_,Option<f64>>(4)?,
                    "value":r.get::<_,Option<f64>>(5)?,"threshold":r.get::<_,Option<f64>>(6)?,
                    "availableAtMs":r.get::<_,i64>(7)?,"mode":r.get::<_,String>(8)?,"provenance":r.get::<_,String>(9)?,
                    "scope":r.get::<_,String>(10)?}),
            )
        })?;
        Ok(
            json!({"data":data,"count":data.len(),"coverage":coverage_json(from,to),"units":{"notional":"absolute price × size quote-asset proxy"},"provenance":"Canonical liquidation buckets and detector annotations; retrospective landmarks are available only at the end of the detection window."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn correlation(State(s): State<App>, Query(q): Query<CompareQuery>) -> Response {
    let (from, to) = match window(q.from_ms, q.to_ms) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (table, width) = match interval(q.interval.as_deref()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let spearman = match method(q.method.as_deref()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Some(requested) = q.markets.as_deref() {
        let names: Vec<_> = requested
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        if names.is_empty()
            || names.len() > MAX_MARKETS
            || names.iter().any(|name| !valid_market(name))
        {
            return bad("markets must contain 1 to 25 valid comma-separated market names");
        }
    }
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let names = market_names(&c, q.markets.as_deref(), MAX_MARKETS)?;
        if names.iter().any(|m| !valid_market(m)) {
            return Err(duckdb::Error::InvalidParameterName("invalid market".into()));
        }
        let data = bars(&c, table, from, to, None)?;
        let grouped = by_market(&data);
        let returns_by_market: HashMap<String, BTreeMap<i64, f64>> = names
            .iter()
            .map(|m| {
                (
                    m.clone(),
                    returns(grouped.get(m).map(Vec::as_slice).unwrap_or(&[]), width),
                )
            })
            .collect();
        let mut cells = Vec::new();
        for left in &names {
            for right in &names {
                let mut x = Vec::new();
                let mut y = Vec::new();
                for (t, a) in &returns_by_market[left] {
                    if *t < from || *t >= to {
                        continue;
                    }
                    if let Some(b) = returns_by_market[right].get(t) {
                        x.push(*a);
                        y.push(*b);
                    }
                }
                cells.push(json!({"left":left,"right":right,"correlation":if x.len()>=20{correlation_coefficient(&x,&y,spearman)}else{None},"pairedReturns":x.len()}));
            }
        }
        Ok(
            json!({"interval":table,"method":if spearman{"spearman"}else{"pearson"},"markets":names,"data":cells,"minimumPairs":20,"coverage":coverage_json(from,to),"units":{"return":"log return per interval","correlation":"unitless"},"provenance":"Matching adjacent returns from observed reconstructed candles; gaps are not filled. Correlation does not imply causation."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn lead_lag(State(s): State<App>, Query(q): Query<LagQuery>) -> Response {
    let (from, to) = match window(q.from_ms, q.to_ms) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (table, width) = match interval(q.interval.as_deref()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let spearman = match method(q.method.as_deref()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (Some(left), Some(right)) = (q.market.as_deref(), q.other_market.as_deref()) else {
        return bad("market and other_market are required");
    };
    if !valid_market(left) || !valid_market(right) || left == right {
        return bad("market and other_market must be distinct valid market names");
    }
    let max_lag = q.max_lag.unwrap_or(6).clamp(1, 12) as i64;
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let data = bars(
            &c,
            table,
            from.saturating_sub(width * 13),
            to.saturating_add(width * 13),
            None,
        )?;
        let grouped = by_market(&data);
        let x = returns(grouped.get(left).map(Vec::as_slice).unwrap_or(&[]), width);
        let y = returns(grouped.get(right).map(Vec::as_slice).unwrap_or(&[]), width);
        let mut lags = Vec::new();
        for lag in -max_lag..=max_lag {
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            for (t, v) in &x {
                if *t < from || *t >= to {
                    continue;
                }
                if let Some(other) = y.get(&(*t + lag * width)) {
                    xs.push(*v);
                    ys.push(*other);
                }
            }
            lags.push(json!({"lag":lag,"correlation":if xs.len()>=20{correlation_coefficient(&xs,&ys,spearman)}else{None},"pairedReturns":xs.len()}));
        }
        Ok(
            json!({"market":left,"otherMarket":right,"interval":table,"method":if spearman{"spearman"}else{"pearson"},"lagConvention":"positive lag means market returns are compared with later other-market returns","data":lags,"minimumPairs":20,"coverage":coverage_json(from,to),"units":{"return":"log return per interval","correlation":"unitless"},"provenance":"Exploratory association of matched observed log returns; estimates do not establish transmission or causality."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn drawdown(State(s): State<App>, Query(q): Query<WindowQuery>) -> Response {
    let (from, to) = match window(q.from_ms, q.to_ms) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Some(m) = q.market.as_deref()
        && !valid_market(m)
    {
        return bad("market contains unsupported characters");
    }
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let data = bars(&c, "5m", from, to, q.market.as_deref())?;
        let grouped = by_market(&data);
        let mut result = Vec::new();
        for (name, series) in grouped {
            let mut peak = 0.0_f64;
            let mut peak_time = 0;
            let mut worst = 0.0_f64;
            let mut trough_time = 0;
            let mut trough = 0.0;
            let mut path = Vec::new();
            for b in series {
                if b.high > peak {
                    peak = b.high;
                    peak_time = b.timestamp_ms;
                }
                if peak > 0.0 && b.low > 0.0 {
                    let dd = (b.low / peak - 1.0) * 100.0;
                    if dd < worst {
                        worst = dd;
                        trough_time = b.timestamp_ms;
                        trough = b.low;
                    }
                    path.push(json!({"timestampMs":b.timestamp_ms,"drawdownPct":dd}));
                }
            }
            result.push(json!({"market":name,"maxDrawdownPct":worst,"peakTimestampMs":peak_time,"troughTimestampMs":trough_time,"troughPrice":trough,"series":path}));
        }
        result.sort_by(|a, b| {
            a["maxDrawdownPct"]
                .as_f64()
                .unwrap_or(0.0)
                .total_cmp(&b["maxDrawdownPct"].as_f64().unwrap_or(0.0))
        });
        result.truncate(limit);
        Ok(
            json!({"data":result,"interval":"5m","coverage":coverage_json(from,to),"units":{"drawdown":"percent from running high","price":"observed execution quote-asset units"},"provenance":"Running-high drawdown from observed five-minute execution candles; no unobserved prices are interpolated."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn recovery(State(s): State<App>, Query(q): Query<WindowQuery>) -> Response {
    let (from, to) = match window(q.from_ms, q.to_ms) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Some(m) = q.market.as_deref()
        && !valid_market(m)
    {
        return bad("market contains unsupported characters");
    }
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let data = bars(&c, "5m", from, to, q.market.as_deref())?;
        let grouped = by_market(&data);
        let mut result = Vec::new();
        for (name, series) in grouped {
            if series.is_empty() {
                continue;
            }
            let reference = series[0].close;
            let (low_index, low) = series
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.low.total_cmp(&b.1.low))
                .unwrap();
            let levels = [25.0, 50.0, 75.0, 100.0];
            let milestones:Vec<Value>=levels.iter().map(|pct|{let target=low.low+(reference-low.low)*pct/100.0;let found=series.iter().enumerate().skip(low_index+1).find(|(_,bar)|bar.close>=target);json!({"recoveryPct":pct,"targetPrice":target,"timestampMs":found.map(|(_,b)|b.timestamp_ms),"reached":found.is_some()})}).collect();
            result.push(json!({"market":name,"referencePrice":reference,"observedLow":low.low,"lowTimestampMs":low.timestamp_ms,"milestones":milestones}));
        }
        result.sort_by(|a, b| a["market"].as_str().cmp(&b["market"].as_str()));
        result.truncate(limit);
        Ok(
            json!({"data":result,"interval":"5m","coverage":coverage_json(from,to),"units":{"price":"observed execution quote-asset units","timestamp":"UTC epoch milliseconds"},"provenance":"Milestones compare the first observed close with the lowest observed candle low; each milestone requires a later candle close. Unreached thresholds remain null."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn synchronization(State(s): State<App>, Query(q): Query<SyncQuery>) -> Response {
    let (from, to) = match window(q.from_ms, q.to_ms) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (table, width) = match interval(q.interval.as_deref()) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let threshold = q.threshold_pct.unwrap_or(-5.0);
    if !threshold.is_finite() || threshold > 0.0 || threshold < -100.0 {
        return bad("threshold_pct must be finite and between -100 and 0");
    }
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let data = bars(&c, table, from - width, to, None)?;
        let grouped = by_market(&data);
        let names: Vec<_> = grouped.keys().cloned().collect();
        let mut ret = HashMap::new();
        for name in &names {
            ret.insert(name.clone(), returns(grouped.get(name).unwrap(), width));
        }
        let mut buckets: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for (name, series) in &ret {
            for (time, value) in series {
                if *time >= from && *time < to && ((value.exp() - 1.0) * 100.0) <= threshold {
                    buckets.entry(*time).or_default().push(name.clone());
                }
            }
        }
        let data: Vec<Value> = buckets
            .into_iter()
            .map(|(time, mut markets)| {
                markets.sort();
                json!({"timestampMs":time,"decliningMarkets":markets.len(),"markets":markets})
            })
            .collect();
        let peak = data
            .iter()
            .max_by_key(|v| v["decliningMarkets"].as_u64().unwrap_or(0));
        Ok(
            json!({"interval":table,"thresholdPct":threshold,"marketsEvaluated":names.len(),"peakSynchronizedInterval":peak,"data":data,"coverage":coverage_json(from,to),"units":{"return":"percent per interval","threshold":"percent"},"provenance":"Counts markets whose observed interval return is at or below the selected threshold; synchronization is descriptive and does not establish causation."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn findings(State(s): State<App>) -> Response {
    let _permit = s.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&s)?;
        let peak_liq=query_rows(&c,"SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%300000,sum(abs(price*size)),count(*) FROM liquidation_fills GROUP BY 1 ORDER BY 2 DESC LIMIT 1",vec![],|r|Ok(json!({"timestampMs":r.get::<_,i64>(0)?,"notional":r.get::<_,f64>(1)?,"fills":r.get::<_,i64>(2)?})))?.into_iter().next();
        let sides=query_rows(&c,"SELECT sum(CASE WHEN regexp_matches(direction,'Long$') THEN abs(price*size) ELSE 0 END),sum(CASE WHEN regexp_matches(direction,'Short$') THEN abs(price*size) ELSE 0 END),count(*) FROM liquidation_fills",vec![],|r|Ok(json!({"longNotional":r.get::<_,Option<f64>>(0)?,"shortNotional":r.get::<_,Option<f64>>(1)?,"fills":r.get::<_,i64>(2)?})))?.into_iter().next();
        let largest=query_rows(&c,"SELECT coin,sum(abs(price*size)) FROM market_executions GROUP BY coin ORDER BY 2 DESC LIMIT 1",vec![],|r|Ok(json!({"market":r.get::<_,String>(0)?,"quoteNotional":r.get::<_,f64>(1)?})))?.into_iter().next();
        let phase = btc_phases(&c)?;
        Ok(
            json!({"findings":[{"id":"peak-liquidation-window","observation":peak_liq,"method":"Largest observed five-minute sum of absolute liquidation price × size."},{"id":"position-side-notional","observation":sides,"method":"Liquidation fill notional grouped by the source direction suffix; unknown sides are not assigned."},{"id":"highest-execution-notional-market","observation":largest,"method":"Largest event-window sum of absolute canonical execution price × size by market."},{"id":"btc-deepest-running-high-drawdown","observation":phase["event"],"method":"Minimum observed five-minute low relative to the running high."}],"coverage":coverage_json(DEFAULT_FROM,DEFAULT_TO),"provenance":"Findings are computed from local canonical execution, liquidation, and reconstructed candle tables; they are descriptive and do not imply causality."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

pub async fn manifests(State(s): State<App>) -> Response {
    let root =
        s.db.parent()
            .and_then(|p| p.parent())
            .unwrap_or_else(|| std::path::Path::new("data"));
    let dir = root.join("manifests");
    let files = ["crash_fills.json", "liquidations.json"];
    let mut data = Vec::new();
    for name in files {
        let path = dir.join(name);
        if path.exists() {
            match fs::read(&path).and_then(|bytes| {
                serde_json::from_slice::<Value>(&bytes).map_err(std::io::Error::other)
            }) {
                Ok(value) => data.push(value),
                Err(e) => return data_error(e).into_response(),
            }
        }
    }
    Json(json!({"data":data,"count":data.len(),"coverage":coverage_json(DEFAULT_FROM,DEFAULT_TO),"provenance":"Source manifests written by crash-cli during inspection and download."})).into_response()
}
