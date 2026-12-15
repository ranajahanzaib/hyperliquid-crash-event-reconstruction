//! Aggregated event overview data from observed execution and liquidation tables.
use crate::{App, connect, data_error};
use axum::{
    Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use duckdb::{Connection, Row};
use serde::Deserialize;
use serde_json::{Value, json};

fn rows(
    c: &Connection,
    sql: &str,
    mut map: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut statement = c.prepare(sql)?;
    let mut rows = statement.query([])?;
    let mut values = Vec::new();
    while let Some(row) = rows.next()? {
        values.push(map(row)?);
    }
    Ok(values)
}

#[derive(Deserialize)]
pub struct SeriesQuery {
    market: String,
}

pub async fn series(State(state): State<App>, Query(query): Query<SeriesQuery>) -> Response {
    if query.market.is_empty()
        || query.market.len() > 64
        || !query
            .market
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":_/@.-".contains(c))
    {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"Invalid market."})),
        )
            .into_response();
    }
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Vec<Value>> {
        let c = connect(&state)?;
        let mut statement = c.prepare(
            "SELECT c.coin,c.timestamp_ms,c.close::DOUBLE,c.quote_volume::DOUBLE,v.realized_volatility::DOUBLE
             FROM candles_5m c LEFT JOIN market_rolling_volatility v
               ON c.coin=v.coin AND c.timestamp_ms=v.timestamp_ms AND v.window_minutes=15
             WHERE c.coin=? ORDER BY c.timestamp_ms",
        )?;
        let mut rows = statement.query([query.market])?;
        let mut values = Vec::new();
        while let Some(r) = rows.next()? {
            values.push(json!({"coin":r.get::<_,String>(0)?,"timestamp_ms":r.get::<_,i64>(1)?,
                "close":r.get::<_,f64>(2)?,"quote_volume":r.get::<_,f64>(3)?,"volatility":r.get::<_,Option<f64>>(4)?}));
        }
        Ok(values)
    })();
    match result {
        Ok(values) => Json(json!({"data":values})).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}

pub async fn dashboard(State(state): State<App>) -> Response {
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&state)?;
        let summary = rows(
            &c,
            r#"
          SELECT (SELECT sum(quote_volume)::DOUBLE FROM market_metrics) quote_volume,
                 (SELECT sum(trade_count)::BIGINT FROM market_metrics) executions,
                 (SELECT count(*) FROM accounts) participants,
                 (SELECT count(DISTINCT coin) FROM liquidation_metrics) affected_markets,
                 (SELECT sum(notional)::DOUBLE FROM liquidation_metrics) liquidation_notional
        "#,
            |r| {
                Ok(
                    json!({"quote_volume":r.get::<_,Option<f64>>(0)?,"executions":r.get::<_,Option<i64>>(1)?,
                "participants":r.get::<_,i64>(2)?,"affected_markets":r.get::<_,i64>(3)?,"liquidation_notional":r.get::<_,Option<f64>>(4)?}),
                )
            },
        )?;
        let markets = rows(
            &c,
            r#"
          SELECT coin,trade_count,quote_volume::DOUBLE,percentage_price_change_pct::DOUBLE,max_drawdown_pct::DOUBLE
          FROM market_metrics ORDER BY quote_volume DESC NULLS LAST,coin
        "#,
            |r| {
                Ok(
                    json!({"coin":r.get::<_,String>(0)?,"trade_count":r.get::<_,i64>(1)?,
                "quote_volume":r.get::<_,f64>(2)?,"percentage_price_change_pct":r.get::<_,Option<f64>>(3)?,"max_drawdown_pct":r.get::<_,Option<f64>>(4)?}),
                )
            },
        )?;
        let series = rows(
            &c,
            r#"
          WITH chosen AS (
            SELECT coin FROM market_metrics
            ORDER BY CASE WHEN coin IN ('BTC','ETH','SOL','HYPE') THEN 0 ELSE 1 END,quote_volume DESC,coin LIMIT 8
          ), volatility AS (
            SELECT coin,timestamp_ms,max(realized_volatility) FILTER(WHERE window_minutes=15) volatility
            FROM market_rolling_volatility GROUP BY coin,timestamp_ms
          )
          SELECT c.coin,c.timestamp_ms,c.close::DOUBLE,c.quote_volume::DOUBLE,v.volatility::DOUBLE
          FROM candles_5m c JOIN chosen USING(coin)
          LEFT JOIN volatility v USING(coin,timestamp_ms)
          ORDER BY c.coin,c.timestamp_ms
        "#,
            |r| {
                Ok(
                    json!({"coin":r.get::<_,String>(0)?,"timestamp_ms":r.get::<_,i64>(1)?,"close":r.get::<_,f64>(2)?,
                "quote_volume":r.get::<_,f64>(3)?,"volatility":r.get::<_,Option<f64>>(4)?}),
                )
            },
        )?;
        let activity = rows(
            &c,
            r#"
          WITH volume AS (SELECT timestamp_ms,sum(quote_volume)::DOUBLE volume FROM candles_5m GROUP BY timestamp_ms),
          liq AS (SELECT timestamp_ms,sum(notional) liquidation,sum(long_position_notional) long_notional,
                         sum(short_position_notional) short_notional,sum(unknown_position_notional) unknown_notional
                  FROM liquidation_metrics GROUP BY timestamp_ms)
          SELECT v.timestamp_ms,v.volume,coalesce(l.liquidation,0)::DOUBLE,coalesce(l.long_notional,0)::DOUBLE,
                 coalesce(l.short_notional,0)::DOUBLE,coalesce(l.unknown_notional,0)::DOUBLE
          FROM volume v LEFT JOIN liq l USING(timestamp_ms) ORDER BY v.timestamp_ms
        "#,
            |r| {
                Ok(
                    json!({"timestamp_ms":r.get::<_,i64>(0)?,"volume":r.get::<_,f64>(1)?,"liquidation":r.get::<_,f64>(2)?,
                "long_notional":r.get::<_,f64>(3)?,"short_notional":r.get::<_,f64>(4)?,"unknown_notional":r.get::<_,f64>(5)?}),
                )
            },
        )?;
        let heatmap = rows(
            &c,
            r#"
          WITH worst AS (SELECT coin FROM market_metrics WHERE max_drawdown_pct IS NOT NULL
                         ORDER BY max_drawdown_pct,coin LIMIT 12)
          SELECT d.coin,d.timestamp_ms,d.drawdown_pct::DOUBLE FROM market_drawdown_5m d
          JOIN worst USING(coin) ORDER BY d.coin,d.timestamp_ms
        "#,
            |r| {
                Ok(
                    json!({"coin":r.get::<_,String>(0)?,"timestamp_ms":r.get::<_,i64>(1)?,"drawdown_pct":r.get::<_,f64>(2)?}),
                )
            },
        )?;
        let trades = rows(
            &c,
            r#"
          SELECT coin,epoch_ms(timestamp),trade_id::VARCHAR,price::DOUBLE,size::DOUBLE,abs(price*size)::DOUBLE,side
          FROM market_executions ORDER BY abs(price*size) DESC,timestamp,trade_id LIMIT 10
        "#,
            |r| {
                Ok(
                    json!({"coin":r.get::<_,String>(0)?,"timestamp_ms":r.get::<_,i64>(1)?,"trade_id":r.get::<_,String>(2)?,
                "price":r.get::<_,f64>(3)?,"size":r.get::<_,f64>(4)?,"notional":r.get::<_,f64>(5)?,"side":r.get::<_,Option<String>>(6)?}),
                )
            },
        )?;
        let phases = rows(
            &c,
            "SELECT phase,market,from_ms,to_ms,available_at_ms FROM event_phases ORDER BY from_ms",
            |r| {
                Ok(
                    json!({"phase":r.get::<_,String>(0)?,"market":r.get::<_,String>(1)?,"from_ms":r.get::<_,i64>(2)?,
                "to_ms":r.get::<_,i64>(3)?,"available_at_ms":r.get::<_,i64>(4)?}),
                )
            },
        )?;
        let recovery = rows(
            &c,
            r#"
          SELECT r.coin,r.reference_price::DOUBLE,r.event_low::DOUBLE,r.final_close::DOUBLE,r.loss_recovered_pct::DOUBLE,r.full_recovery_reached
          FROM market_recovery r JOIN market_metrics m USING(coin)
          WHERE m.max_drawdown_pct IS NOT NULL ORDER BY m.max_drawdown_pct,r.coin LIMIT 10
        "#,
            |r| {
                Ok(
                    json!({"coin":r.get::<_,String>(0)?,"reference_price":r.get::<_,f64>(1)?,"event_low":r.get::<_,f64>(2)?,
                "final_close":r.get::<_,f64>(3)?,"loss_recovered_pct":r.get::<_,Option<f64>>(4)?,"full_recovery_reached":r.get::<_,bool>(5)?}),
                )
            },
        )?;
        Ok(json!({
          "summary":summary.first(),"markets":markets,"series":series,"activity":activity,
          "heatmap":heatmap,"largestTrades":trades,"phases":phases,"recovery":recovery,
          "coverage":{"firstMs":activity.first().and_then(|v|v["timestamp_ms"].as_i64()),
                      "lastMs":activity.last().and_then(|v|v["timestamp_ms"].as_i64()),"toExclusive":true},
          "provenance":"Canonical observed executions and dedicated liquidation fills. Prices are execution prices, not mark prices. Notional is a USDC proxy."
        }))
    })();
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}
