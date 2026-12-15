//! Reconstruct observed execution candles at supported intervals.
use anyhow::Result;
use crash_storage::local_conn;
use std::path::Path;

pub fn reconstruct(root: &Path) -> Result<()> {
    let c = local_conn(root)?;
    c.execute_batch(
        r#"
CREATE OR REPLACE TABLE candles_1s AS SELECT coin,timestamp_ms,
 first(price ORDER BY timestamp,trade_id) open, max(price) high,min(price) low,
 first(price ORDER BY timestamp DESC,trade_id DESC) close,
 sum(size) base_volume,sum(price*size) quote_volume,
 sum(price*size)/nullif(sum(size),0) vwap,count(*) trade_count
 FROM (SELECT *, epoch_ms(timestamp) - epoch_ms(timestamp)%1000 timestamp_ms FROM market_executions)
GROUP BY coin,timestamp_ms;
CREATE OR REPLACE TABLE candles_1m AS SELECT coin, bucket_ms timestamp_ms,
 first(open ORDER BY timestamp_ms) open,max(high) high,min(low) low,
 first(close ORDER BY timestamp_ms DESC) close,sum(base_volume) base_volume,
 sum(quote_volume) quote_volume,sum(trade_count) trade_count,
 sum(quote_volume)/nullif(sum(base_volume),0) vwap
FROM (SELECT *,timestamp_ms - timestamp_ms%60000 bucket_ms FROM candles_1s)
GROUP BY coin,bucket_ms;
"#,
    )?;
    for (name, ms) in [
        ("5s", 5_000i64),
        ("15s", 15_000),
        ("30s", 30_000),
        ("5m", 300_000),
        ("15m", 900_000),
        ("1h", 3_600_000),
    ] {
        c.execute_batch(&format!("CREATE OR REPLACE TABLE candles_{name} AS SELECT coin,bucket_ms timestamp_ms,first(price ORDER BY timestamp,trade_id) open,max(price) high,min(price) low,first(price ORDER BY timestamp DESC,trade_id DESC) close,sum(size) base_volume,sum(price*size) quote_volume,sum(price*size)/nullif(sum(size),0) vwap,count(*) trade_count FROM (SELECT *,epoch_ms(timestamp) timestamp_ms,epoch_ms(timestamp)-epoch_ms(timestamp)%{ms} bucket_ms FROM market_executions) GROUP BY coin,bucket_ms"))?;
    }
    Ok(())
}
