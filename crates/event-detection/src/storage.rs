//! Read completed canonical observations for the detector.
use crate::{DetectionConfig, Observation};
use anyhow::Result;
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

pub fn materialize(c: &Connection, config: DetectionConfig) -> Result<()> {
    use crate::{DetectionMode, EVENT_END_MS, EVENT_START_MS, detect};
    config.validate().map_err(anyhow::Error::msg)?;
    let observations = load_observations(c, EVENT_START_MS, EVENT_END_MS)?;
    let report = detect(
        &observations,
        config,
        DetectionMode::Retrospective,
        EVENT_END_MS,
    )
    .map_err(anyhow::Error::msg)?;
    let config_json = serde_json::to_string(&report.config)?;
    c.execute_batch(r#"
      CREATE OR REPLACE TABLE event_phases (
        event_id VARCHAR, market VARCHAR, phase VARCHAR, from_ms BIGINT, to_ms BIGINT,
        to_exclusive BOOLEAN, available_at_ms BIGINT, detection_mode VARCHAR);
      CREATE OR REPLACE TABLE event_annotations (
        annotation_type VARCHAR, timestamp_ms BIGINT, market VARCHAR, liquidation_fills BIGINT,
        notional DOUBLE, value DOUBLE, threshold DOUBLE, available_at_ms BIGINT,
        detection_mode VARCHAR, provenance VARCHAR, scope VARCHAR);
      CREATE OR REPLACE TABLE event_detection_signals (
        market VARCHAR, timestamp_ms BIGINT, available_at_ms BIGINT, phase_available_at_ms BIGINT,
        close DOUBLE, log_return DOUBLE, return_z DOUBLE, volume_z DOUBLE, liquidation_z DOUBLE,
        liquidation_notional DOUBLE, global_liquidation_z DOUBLE, global_liquidation_notional DOUBLE,
        drawdown_pct DOUBLE, sell_share DOUBLE, sell_accelerating BOOLEAN,
        change_point VARCHAR, change_point_stat DOUBLE, synchronized_markets BIGINT, observed_markets BIGINT, sync_fraction DOUBLE, phase VARCHAR);
      CREATE OR REPLACE TABLE event_detection_metadata (
        market VARCHAR, detection_mode VARCHAR, as_of_ms BIGINT, config_json VARCHAR, methodology VARCHAR);
      INSERT INTO event_annotations
      SELECT 'liquidation-intensity',timestamp_ms,coin,count(*),sum(abs(price*size)),
             sum(abs(price*size)),NULL,timestamp_ms+300000,'observed',
             'Canonical liquidation fills in this five-minute UTC bucket; descriptive, not causal.','market'
      FROM (SELECT *,epoch_ms(timestamp)-epoch_ms(timestamp)%300000 timestamp_ms FROM liquidation_fills)
      GROUP BY timestamp_ms,coin;
      BEGIN TRANSACTION;
    "#)?;
    {
        let mut phases =
            c.prepare("INSERT INTO event_phases VALUES ('october-10-2025',?,?,?,?,?,?,?)")?;
        for p in &report.phases {
            phases.execute(duckdb::params![
                report.config.market,
                p.phase.as_str(),
                p.from_ms,
                p.to_ms,
                p.to_exclusive,
                p.available_at_ms,
                report.mode.as_str()
            ])?;
        }
        let mut annotations =
            c.prepare("INSERT INTO event_annotations VALUES (?,?,?,NULL,NULL,?,?,?,?,?,?)")?;
        for a in &report.annotations {
            annotations.execute(duckdb::params![
                a.kind,
                a.timestamp_ms,
                (a.scope == "reference-market").then_some(report.config.market.as_str()),
                a.value,
                a.threshold,
                a.available_at_ms,
                report.mode.as_str(),
                a.provenance,
                a.scope
            ])?;
        }
        let mut signals = c.prepare(
            "INSERT INTO event_detection_signals VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )?;
        for s in &report.signals {
            signals.execute(duckdb::params![
                report.config.market,
                s.timestamp_ms,
                s.available_at_ms,
                s.phase_available_at_ms,
                s.close,
                s.log_return,
                s.return_z,
                s.volume_z,
                s.liquidation_z,
                s.liquidation_notional,
                s.global_liquidation_z,
                s.global_liquidation_notional,
                s.drawdown_pct,
                s.sell_share,
                s.sell_accelerating,
                s.change_point,
                s.change_point_stat,
                s.synchronized_markets as i64,
                s.observed_markets as i64,
                s.sync_fraction,
                s.phase.as_str()
            ])?;
        }
        c.execute(
            "INSERT INTO event_detection_metadata VALUES (?,?,?,?,?)",
            duckdb::params![
                report.config.market,
                report.mode.as_str(),
                report.as_of_ms,
                config_json,
                report.methodology
            ],
        )?;
    }
    c.execute_batch("COMMIT")?;
    Ok(())
}
