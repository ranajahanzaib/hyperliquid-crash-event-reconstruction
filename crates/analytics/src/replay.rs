//! Minute aggregates for the point-in-time replay workspace.
use anyhow::{Context, Result};
use duckdb::Connection;

pub fn materialize(c: &Connection) -> Result<()> {
    c.execute_batch(r#"
      CREATE OR REPLACE TABLE replay_liquidations_1m AS
      SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%60000 timestamp_ms,
        sum(abs(price*size))::DOUBLE notional,
        sum(CASE WHEN regexp_matches(direction,'Long$') THEN abs(price*size) ELSE 0 END)::DOUBLE long_notional,
        sum(CASE WHEN regexp_matches(direction,'Short$') THEN abs(price*size) ELSE 0 END)::DOUBLE short_notional,
        sum(CASE WHEN NOT coalesce(regexp_matches(direction,'(Long|Short)$'),false) THEN abs(price*size) ELSE 0 END)::DOUBLE unknown_notional,
        count(*) fills
      FROM liquidation_fills GROUP BY 1;
      CREATE OR REPLACE TABLE replay_participants_1m AS
      SELECT first_observed_ms-first_observed_ms%60000 timestamp_ms,count(*) new_participants
      FROM accounts WHERE address IS NOT NULL AND trim(address)<>'' GROUP BY 1;
      CREATE OR REPLACE TABLE replay_execution_tape_1m AS
      WITH grouped AS (
        SELECT epoch_ms(timestamp)-epoch_ms(timestamp)%60000 bucket_ms,
          arg_max(struct_pack(market := coin, timestamp_ms := epoch_ms(timestamp),
              trade_id := trade_id::VARCHAR, price := price::DOUBLE, size := size::DOUBLE,
              side := side::VARCHAR),
            struct_pack(ts := timestamp, id := trade_id::VARCHAR),30) entries
        FROM market_executions GROUP BY 1
      )
      SELECT bucket_ms,entry.market market,entry.timestamp_ms timestamp_ms,
        entry.trade_id trade_id,entry.price price,entry.size size,entry.side side
      FROM grouped,unnest(entries) AS t(entry);
    "#).context("materialize replay minute aggregates")?;
    Ok(())
}
