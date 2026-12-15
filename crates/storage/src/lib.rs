//! Shared DuckDB connections, manifests, and Parquet exports.
use anyhow::{Context, Result};
use crash_domain::SourceManifest;
use duckdb::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn query(conn: &Connection, sql: &str) -> Result<String> {
    let mut s = conn.prepare(sql)?;
    let mut rows = s.query([])?;
    let mut out = String::new();
    while let Some(r) = rows.next()? {
        let n = r.as_ref().column_count();
        for i in 0..n {
            if i > 0 {
                out.push('\t')
            }
            out.push_str(&r.get::<usize, String>(i).unwrap_or_else(|_| "NULL".into()));
        }
        out.push('\n')
    }
    Ok(out)
}
pub fn materialize_dataset_manifests(root: &Path, c: &Connection) -> Result<()> {
    let dir = root.join("manifests");
    let mut selects = Vec::new();
    if dir.exists() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let name = path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .context("manifest filename is not valid UTF-8")?
                    .to_owned();
                let manifest: SourceManifest = serde_json::from_slice(&fs::read(path)?)?;
                let maybe_text = |value: Option<String>| {
                    value
                        .map(|value| sql_text(&value))
                        .unwrap_or_else(|| "NULL".into())
                };
                let range = manifest
                    .observed_timestamp_range
                    .map(|range| {
                        format!(
                            "list_value({}, {})::VARCHAR[]",
                            sql_text(&range[0]),
                            sql_text(&range[1])
                        )
                    })
                    .unwrap_or_else(|| "NULL".into());
                selects.push(format!(
                    "SELECT {} manifest_file,{} source_url,{} revision,{} downloaded_at_utc,{}::UBIGINT bytes,{} sha256,{} schema_fingerprint,{}::UBIGINT row_count,{} observed_timestamp_range,{} status",
                    sql_text(&name),
                    sql_text(&manifest.source_url),
                    sql_text(&manifest.revision),
                    sql_text(&manifest.downloaded_at_utc),
                    manifest.bytes,
                    sql_text(&manifest.sha256),
                    maybe_text(manifest.schema_fingerprint),
                    manifest.row_count.map(|value| value.to_string()).unwrap_or_else(|| "NULL".into()),
                    range,
                    sql_text(&manifest.status)
                ));
            }
        }
    }
    if selects.is_empty() {
        c.execute_batch("CREATE OR REPLACE TABLE dataset_manifests AS SELECT CAST(NULL AS VARCHAR) manifest_file,CAST(NULL AS VARCHAR) source_url,CAST(NULL AS VARCHAR) revision,CAST(NULL AS VARCHAR) downloaded_at_utc,CAST(NULL AS UBIGINT) bytes,CAST(NULL AS VARCHAR) sha256,CAST(NULL AS UBIGINT) row_count,CAST(NULL AS VARCHAR) schema_fingerprint,CAST(NULL AS VARCHAR[]) observed_timestamp_range,CAST(NULL AS VARCHAR) status WHERE false")?;
    } else {
        c.execute_batch(&format!(
            "CREATE OR REPLACE TABLE dataset_manifests AS {}",
            selects.join(" UNION ALL ")
        ))?;
    }
    Ok(())
}

pub fn sql_text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn local_conn(root: &Path) -> Result<Connection> {
    let db = database_path(root);
    fs::create_dir_all(db.parent().unwrap())?;
    Ok(Connection::open(db)?)
}

pub fn export(root: &Path) -> Result<()> {
    let c = local_conn(root)?;
    materialize_dataset_manifests(root, &c)?;
    let dir = root.join("aggregates");
    fs::create_dir_all(&dir)?;
    for (table, file) in [
        ("account_fills", "account_fills.parquet"),
        ("market_executions", "market_executions.parquet"),
        ("liquidation_fills", "liquidation_fills.parquet"),
        ("candles_1s", "candles_1s.parquet"),
        ("candles_5s", "candles_5s.parquet"),
        ("candles_15s", "candles_15s.parquet"),
        ("candles_30s", "candles_30s.parquet"),
        ("candles_1m", "candles_1m.parquet"),
        ("candles_5m", "candles_5m.parquet"),
        ("candles_15m", "candles_15m.parquet"),
        ("candles_1h", "candles_1h.parquet"),
        ("market_metrics", "market_metrics.parquet"),
        ("markets", "markets.parquet"),
        ("accounts", "accounts.parquet"),
        ("liquidation_metrics", "liquidation_metrics.parquet"),
        ("replay_liquidations_1m", "replay_liquidations_1m.parquet"),
        ("replay_participants_1m", "replay_participants_1m.parquet"),
        (
            "replay_execution_tape_1m",
            "replay_execution_tape_1m.parquet",
        ),
        ("account_metrics", "account_metrics.parquet"),
        ("trade_size_histograms", "trade_size_histograms.parquet"),
        ("event_phases", "event_phases.parquet"),
        ("event_annotations", "event_annotations.parquet"),
        ("event_detection_signals", "event_detection_signals.parquet"),
        (
            "event_detection_metadata",
            "event_detection_metadata.parquet",
        ),
        ("data_quality_reports", "data_quality_reports.parquet"),
        ("dataset_manifests", "dataset_manifests.parquet"),
        ("market_drawdown_5m", "market_drawdown_5m.parquet"),
        ("market_recovery", "market_recovery.parquet"),
        ("market_returns_5m", "market_returns_5m.parquet"),
        (
            "market_aggressor_flow_5m",
            "market_aggressor_flow_5m.parquet",
        ),
        ("market_cvd_5m", "market_cvd_5m.parquet"),
        (
            "market_rolling_volatility",
            "market_rolling_volatility.parquet",
        ),
        (
            "market_volatility_summary",
            "market_volatility_summary.parquet",
        ),
        ("market_activity_1s", "market_activity_1s.parquet"),
        ("market_activity_1m", "market_activity_1m.parquet"),
        (
            "market_trade_size_summary",
            "market_trade_size_summary.parquet",
        ),
        (
            "market_trade_size_distribution",
            "market_trade_size_distribution.parquet",
        ),
        ("market_trade_size_ecdf", "market_trade_size_ecdf.parquet"),
        (
            "market_trade_size_log_histogram",
            "market_trade_size_log_histogram.parquet",
        ),
        (
            "market_execution_raw_side_flow",
            "market_execution_raw_side_flow.parquet",
        ),
    ] {
        let p = dir.join(file).to_string_lossy().replace('\'', "''");
        c.execute_batch(&format!(
            "COPY {table} TO '{p}' (FORMAT PARQUET, COMPRESSION ZSTD)"
        ))?;
    }
    Ok(())
}

/// Resolve the configured data root without requiring a particular working directory.
pub fn data_root() -> PathBuf {
    std::env::var_os("CRASH_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data"))
}

pub fn database_path(root: &Path) -> PathBuf {
    root.join("processed/crash.duckdb")
}

pub fn read_only(db: &Path) -> duckdb::Result<Connection> {
    let config = duckdb::Config::default().access_mode(duckdb::AccessMode::ReadOnly)?;
    Connection::open_with_flags(db, config)
}
