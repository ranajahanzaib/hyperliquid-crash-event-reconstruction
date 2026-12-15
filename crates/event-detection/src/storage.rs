//! Read completed canonical observations for the detector.
use crate::Observation;
use duckdb::{Connection, params};

pub fn load_observations(
    c: &Connection,
    from_ms: i64,
    cutoff_ms: i64,
) -> duckdb::Result<Vec<Observation>> {
    let mut statement = c.prepare(
        "SELECT c.coin,c.timestamp_ms,c.high,c.low,c.close,c.quote_volume,
                coalesce(l.notional,0),coalesce(g.notional,0),
                f.buy_initiated_quote_notional,f.sell_initiated_quote_notional
         FROM candles_5m c
         LEFT JOIN liquidation_metrics l ON l.coin=c.coin AND l.timestamp_ms=c.timestamp_ms
         LEFT JOIN (SELECT timestamp_ms,sum(notional) notional FROM liquidation_metrics GROUP BY timestamp_ms) g
           ON g.timestamp_ms=c.timestamp_ms
         LEFT JOIN market_aggressor_flow_5m f ON f.coin=c.coin AND f.timestamp_ms=c.timestamp_ms
         WHERE c.timestamp_ms>=? AND c.timestamp_ms+300000<=?
         ORDER BY c.timestamp_ms,c.coin"
    )?;
    let mut rows = statement.query(params![from_ms, cutoff_ms])?;
    let mut observations = Vec::new();
    while let Some(row) = rows.next()? {
        observations.push(Observation {
            market: row.get(0)?,
            timestamp_ms: row.get(1)?,
            high: row.get(2)?,
            low: row.get(3)?,
            close: row.get(4)?,
            quote_volume: row.get(5)?,
            liquidation_notional: row.get(6)?,
            global_liquidation_notional: row.get(7)?,
            buy_notional: row.get(8)?,
            sell_notional: row.get(9)?,
        });
    }
    Ok(observations)
}
