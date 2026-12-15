//! Completed-minute replay chunks and retrospective navigation targets.
use crate::{App, connect, data_error};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use crash_event_detection::{EVENT_END_MS, EVENT_START_MS};
use duckdb::{Connection, Row};
use serde::Deserialize;
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;
const CHUNK: i64 = 5 * MINUTE;

fn rows(
    c: &Connection,
    sql: &str,
    bounds: Option<(i64, i64)>,
    mut map: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut statement = c.prepare(sql)?;
    let mut result = match bounds {
        Some((from, to)) => statement.query([from, to])?,
        None => statement.query([])?,
    };
    let mut values = Vec::new();
    while let Some(row) = result.next()? {
        values.push(map(row)?);
    }
    Ok(values)
}

pub async fn manifest(State(state): State<App>) -> Response {
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&state)?;
        let markets = rows(
            &c,
            "SELECT DISTINCT coin FROM candles_1m ORDER BY coin",
            None,
            |r| Ok(json!(r.get::<_, String>(0)?)),
        )?;
        let phases = rows(
            &c,
            "SELECT phase,from_ms FROM event_phases ORDER BY from_ms",
            None,
            |r| Ok(json!({"phase":r.get::<_,String>(0)?,"timestampMs":r.get::<_,i64>(1)?})),
        )?;
        let peak = rows(
            &c,
            "SELECT timestamp_ms FROM replay_liquidations_1m ORDER BY notional DESC,timestamp_ms LIMIT 1",
            None,
            |r| Ok(json!(r.get::<_, i64>(0)?)),
        )?;
        let drawdowns = rows(
            &c,
            r#"
          WITH running AS (
            SELECT coin,timestamp_ms,low,max(high) OVER(PARTITION BY coin ORDER BY timestamp_ms
              ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) running_high FROM candles_1m
          ) SELECT coin,arg_min(timestamp_ms,low/running_high) FROM running
            WHERE running_high>0 GROUP BY coin ORDER BY coin
        "#,
            None,
            |r| Ok(json!({"market":r.get::<_,String>(0)?,"timestampMs":r.get::<_,i64>(1)?})),
        )?;
        Ok(
            json!({"fromMs":EVENT_START_MS,"toMs":EVENT_END_MS,"chunkMs":CHUNK,"stepMs":MINUTE,
            "markets":markets,"phases":phases,"peakLiquidationMs":peak.first(),"drawdowns":drawdowns,
            "provenance":"Observed executions and liquidation fills. Navigation targets use retrospective event extrema."}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}

#[derive(Deserialize)]
pub struct ChunkQuery {
    from_ms: i64,
}

pub async fn chunk(State(state): State<App>, Query(query): Query<ChunkQuery>) -> Response {
    let from = query.from_ms;
    if !(EVENT_START_MS..EVENT_END_MS).contains(&from) || (from - EVENT_START_MS) % CHUNK != 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"from_ms must be an aligned event chunk boundary."})),
        )
            .into_response();
    }
    let to = (from + CHUNK).min(EVENT_END_MS);
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&state)?;
        let candles = rows(
            &c,
            r#"SELECT coin,timestamp_ms,open::DOUBLE,high::DOUBLE,low::DOUBLE,close::DOUBLE,
            quote_volume::DOUBLE,trade_count FROM candles_1m WHERE timestamp_ms>=? AND timestamp_ms<? ORDER BY timestamp_ms,coin"#,
            Some((from, to)),
            |r| {
                Ok(
                    json!({"market":r.get::<_,String>(0)?,"timestampMs":r.get::<_,i64>(1)?,
                "open":r.get::<_,f64>(2)?,"high":r.get::<_,f64>(3)?,"low":r.get::<_,f64>(4)?,
                "close":r.get::<_,f64>(5)?,"volume":r.get::<_,f64>(6)?,"trades":r.get::<_,i64>(7)?}),
                )
            },
        )?;
        let liquidations = rows(&c, "SELECT timestamp_ms,notional,long_notional,short_notional,unknown_notional,fills
            FROM replay_liquidations_1m WHERE timestamp_ms>=? AND timestamp_ms<? ORDER BY timestamp_ms",
            Some((from,to)), |r| Ok(json!({"timestampMs":r.get::<_,i64>(0)?,"notional":r.get::<_,f64>(1)?,
                "long":r.get::<_,f64>(2)?,"short":r.get::<_,f64>(3)?,"unknown":r.get::<_,f64>(4)?,"fills":r.get::<_,i64>(5)?})))?;
        let participants = rows(
            &c,
            "SELECT timestamp_ms,new_participants FROM replay_participants_1m
            WHERE timestamp_ms>=? AND timestamp_ms<? ORDER BY timestamp_ms",
            Some((from, to)),
            |r| Ok(json!({"timestampMs":r.get::<_,i64>(0)?,"count":r.get::<_,i64>(1)?})),
        )?;
        let tape = rows(
            &c,
            "SELECT market,timestamp_ms,trade_id,price,size,side FROM replay_execution_tape_1m
            WHERE bucket_ms>=? AND bucket_ms<? ORDER BY timestamp_ms DESC,trade_id DESC",
            Some((from, to)),
            |r| {
                Ok(
                    json!({"market":r.get::<_,String>(0)?,"timestampMs":r.get::<_,i64>(1)?,
                "tradeId":r.get::<_,String>(2)?,"price":r.get::<_,f64>(3)?,"size":r.get::<_,f64>(4)?,"side":r.get::<_,Option<String>>(5)?}),
                )
            },
        )?;
        Ok(
            json!({"fromMs":from,"toMs":to,"candles":candles,"liquidations":liquidations,
            "participants":participants,"tape":tape}),
        )
    })();
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => data_error(e).into_response(),
    }
}
