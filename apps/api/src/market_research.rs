//! Market-specific research series and rankings from canonical tables.
use crate::{App, connect, data_error};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use duckdb::{Connection, Row};
use serde_json::{Value, json};

fn query(
    connection: &Connection,
    sql: &str,
    market: &str,
    mut map: impl FnMut(&Row) -> duckdb::Result<Value>,
) -> duckdb::Result<Vec<Value>> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.query([market])?;
    let mut values = Vec::new();
    while let Some(row) = rows.next()? {
        values.push(map(row)?);
    }
    Ok(values)
}

pub async fn investigation(State(state): State<App>, Path(market): Path<String>) -> Response {
    if market.is_empty()
        || market.len() > 64
        || !market
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"Invalid market identifier"})),
        )
            .into_response();
    }
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let c = connect(&state)?;
        let series = query(
            &c,
            r#"
            WITH candles AS (
              SELECT *,sum(base_volume) OVER(ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) cumulative_base,
                     sum(quote_volume) OVER(ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) cumulative_quote
              FROM candles_5m WHERE coin=?
            ), volatility AS (
              SELECT coin,timestamp_ms,
                     max(realized_volatility) FILTER(WHERE window_minutes=15) vol15,
                     max(realized_volatility) FILTER(WHERE window_minutes=60) vol60
              FROM market_rolling_volatility GROUP BY coin,timestamp_ms
            )
            SELECT c.timestamp_ms,c.close,c.cumulative_base,c.cumulative_quote,
                   d.drawdown_pct,v.vol15,v.vol60,f.buy_initiated_quote_notional,
                   f.sell_initiated_quote_notional,f.unclassified_quote_notional,
                   cv.cumulative_quote_volume_delta,l.notional,l.long_position_notional,
                   l.short_position_notional,l.unknown_position_notional
            FROM candles c
            LEFT JOIN market_drawdown_5m d USING(coin,timestamp_ms)
            LEFT JOIN volatility v USING(coin,timestamp_ms)
            LEFT JOIN market_aggressor_flow_5m f USING(coin,timestamp_ms)
            LEFT JOIN market_cvd_5m cv USING(coin,timestamp_ms)
            LEFT JOIN liquidation_metrics l USING(coin,timestamp_ms)
            ORDER BY c.timestamp_ms
        "#,
            &market,
            |r| {
                Ok(json!({
                    "timestampMs":r.get::<_,i64>(0)?,"close":r.get::<_,f64>(1)?,
                    "cumulativeBaseVolume":r.get::<_,Option<f64>>(2)?,"cumulativeQuoteVolume":r.get::<_,Option<f64>>(3)?,
                    "drawdownPct":r.get::<_,Option<f64>>(4)?,"volatility15m":r.get::<_,Option<f64>>(5)?,
                    "volatility60m":r.get::<_,Option<f64>>(6)?,"buyNotional":r.get::<_,Option<f64>>(7)?,
                    "sellNotional":r.get::<_,Option<f64>>(8)?,"unclassifiedNotional":r.get::<_,Option<f64>>(9)?,
                    "cvdQuote":r.get::<_,Option<f64>>(10)?,"liquidationNotional":r.get::<_,Option<f64>>(11)?,
                    "longLiquidationNotional":r.get::<_,Option<f64>>(12)?,"shortLiquidationNotional":r.get::<_,Option<f64>>(13)?,
                    "unknownLiquidationNotional":r.get::<_,Option<f64>>(14)?
                }))
            },
        )?;
        let histogram = query(
            &c,
            "SELECT bucket_index,lower_bound,upper_bound,trade_count,quote_notional FROM market_trade_size_distribution WHERE coin=? ORDER BY bucket_index",
            &market,
            |r| {
                Ok(json!({
                    "index":r.get::<_,i32>(0)?,"lower":r.get::<_,f64>(1)?,"upper":r.get::<_,Option<f64>>(2)?,
                    "trades":r.get::<_,i64>(3)?,"notional":r.get::<_,f64>(4)?
                }))
            },
        )?;
        let recovery = query(
            &c,
            "SELECT reference_price,event_low,low_timestamp_ms,final_close,loss_recovered_pct,time_to_25pct_ms,time_to_50pct_ms,time_to_75pct_ms,time_to_full_recovery_ms FROM market_recovery WHERE coin=?",
            &market,
            |r| {
                Ok(json!({
                    "referencePrice":r.get::<_,Option<f64>>(0)?,"low":r.get::<_,Option<f64>>(1)?,
                    "lowTimestampMs":r.get::<_,Option<i64>>(2)?,"finalClose":r.get::<_,Option<f64>>(3)?,
                    "recoveredPct":r.get::<_,Option<f64>>(4)?,"time25":r.get::<_,Option<i64>>(5)?,
                    "time50":r.get::<_,Option<i64>>(6)?,"time75":r.get::<_,Option<i64>>(7)?,"time100":r.get::<_,Option<i64>>(8)?
                }))
            },
        )?;
        let trades = query(
            &c,
            "SELECT epoch_ms(timestamp),trade_id::VARCHAR,price,size,abs(price*size),side FROM market_executions WHERE coin=? ORDER BY abs(price*size) DESC, timestamp,trade_id LIMIT 20",
            &market,
            |r| {
                Ok(json!({
                    "timestampMs":r.get::<_,i64>(0)?,"tradeId":r.get::<_,String>(1)?,"price":r.get::<_,f64>(2)?,
                    "size":r.get::<_,f64>(3)?,"notional":r.get::<_,f64>(4)?,"side":r.get::<_,Option<String>>(5)?
                }))
            },
        )?;
        let liquidations = query(
            &c,
            "SELECT epoch_ms(timestamp),trade_id::VARCHAR,price,size,abs(price*size),direction,liquidation_method FROM liquidation_fills WHERE coin=? ORDER BY abs(price*size) DESC,timestamp,trade_id,address LIMIT 20",
            &market,
            |r| {
                Ok(json!({
                    "timestampMs":r.get::<_,i64>(0)?,"tradeId":r.get::<_,String>(1)?,"price":r.get::<_,f64>(2)?,
                    "size":r.get::<_,f64>(3)?,"notional":r.get::<_,f64>(4)?,"direction":r.get::<_,Option<String>>(5)?,
                    "method":r.get::<_,Option<String>>(6)?
                }))
            },
        )?;
        let participants = query(
            &c,
            "SELECT lower(address),count(*),sum(abs(price*size)),sum(coalesce(realized_pnl,0)) FROM account_fills WHERE coin=? GROUP BY lower(address) ORDER BY sum(abs(price*size)) DESC,lower(address) LIMIT 20",
            &market,
            |r| {
                Ok(json!({
                    "address":r.get::<_,String>(0)?,"fillRows":r.get::<_,i64>(1)?,
                    "turnover":r.get::<_,f64>(2)?,"realizedPnl":r.get::<_,f64>(3)?
                }))
            },
        )?;
        let markers = query(
            &c,
            "SELECT timestamp_ms,annotation_type FROM event_annotations WHERE (market=?1 OR scope='all-markets') AND annotation_type<>'liquidation-intensity' UNION ALL SELECT from_ms,'Phase: ' || phase FROM event_phases WHERE market=?1 ORDER BY 1 LIMIT 200",
            &market,
            |r| {
                Ok(json!({
                    "timestampMs":r.get::<_,i64>(0)?,"label":r.get::<_,String>(1)?
                }))
            },
        )?;
        Ok(json!({
            "market":market,"series":series,"histogram":histogram,"recovery":recovery.first(),
            "largestTrades":trades,"largestLiquidations":liquidations,"participants":participants,"markers":markers,
            "coverage":{"fromMs":1760054400000i64,"toMs":1760140800000i64,"toExclusive":true,"firstObservedMs":series.first().and_then(|v|v["timestampMs"].as_i64()),"lastObservedMs":series.last().and_then(|v|v["timestampMs"].as_i64())},
            "units":{"notional":"USDC price × size proxy","volume":"source base units","volatility":"realized log-return volatility","drawdown":"percent","timestamp":"UTC epoch milliseconds"},
            "provenance":"Observed canonical executions, dedicated liquidation fills and reconstructed five-minute candles. Participant turnover includes account-side fills. Unknown execution sides are excluded from CVD."
        }))
    })();
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}
