//! Normalize source fills into canonical account, execution and liquidation tables.
use anyhow::Result;
use crash_storage::local_conn;
use std::path::Path;

pub fn normalize(root: &Path) -> Result<()> {
    let raw = root.join("raw/crash_fills/fills_2025-10-10.parquet");
    let liq = root.join("raw/liquidations/liquidations_2025-10.parquet");
    if !raw.exists() || !liq.exists() {
        anyhow::bail!("missing required source; run `crash-cli download` first")
    }
    let conn = local_conn(root)?;
    let p = raw.to_string_lossy().replace('\'', "''");
    let lp = liq.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!(r#"
      CREATE OR REPLACE VIEW raw_account_fills AS SELECT * FROM read_parquet('{p}');
      CREATE OR REPLACE TABLE account_fills AS SELECT * FROM raw_account_fills;
      CREATE OR REPLACE TABLE market_executions AS
        SELECT * EXCLUDE (row_num) FROM (
          SELECT *, row_number() OVER (PARTITION BY trade_id ORDER BY timestamp, address, order_id) row_num
          FROM raw_account_fills WHERE crossed = true AND (coalesce(is_liquidation,false) = false OR liquidation_method='market')
        ) WHERE row_num=1;
      CREATE OR REPLACE TABLE execution_id_conflicts AS
        SELECT trade_id, count(*) source_rows, count(DISTINCT (coin,timestamp,price,size,side)) payloads
        FROM raw_account_fills WHERE crossed=true AND (coalesce(is_liquidation,false)=false OR liquidation_method='market')
        GROUP BY trade_id HAVING count(DISTINCT (coin,timestamp,price,size,side,direction,coalesce(is_liquidation,false),liquidation_method)) > 1;
      CREATE OR REPLACE TABLE crash_fill_liquidations AS
        SELECT * FROM raw_account_fills WHERE coalesce(is_liquidation,false)=true;
      CREATE OR REPLACE TABLE liquidation_fills AS
        SELECT * FROM read_parquet('{lp}')
        WHERE dex='hyperliquid' AND timestamp >= TIMESTAMP '2025-10-10 00:00:00'
          AND timestamp < TIMESTAMP '2025-10-11 00:00:00';
    "#))?;
    Ok(())
}
