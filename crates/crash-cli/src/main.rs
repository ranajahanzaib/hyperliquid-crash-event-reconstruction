use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use duckdb::Connection;
use polars::prelude::{LazyFrame, PlRefPath, ScanArgsParquet};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};

const HF: &str = "https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir/resolve/main";

#[derive(Parser)]
#[command(
    name = "crash-cli",
    about = "Prepare and inspect the October 10, 2025 Hyperliquid reconstruction"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Inspect,
    Download,
    Normalize,
    Reconstruct,
    Analyze,
    Aggregate,
    Validate,
    Benchmark,
    Prepare,
}

#[derive(Serialize, serde::Deserialize)]
struct SourceManifest {
    source_url: String,
    revision: String,
    downloaded_at_utc: String,
    bytes: u64,
    sha256: String,
    row_count: Option<u64>,
    schema_fingerprint: Option<String>,
    observed_timestamp_range: Option<[String; 2]>,
    status: String,
}

fn root() -> PathBuf {
    std::env::var_os("CRASH_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data"))
}
fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn download(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    revision: &str,
) -> Result<SourceManifest> {
    if dest.exists() {
        let mut manifest = manifest_for(url, dest, "cached")?;
        manifest.revision = revision.to_string();
        return Ok(manifest);
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension("parquet.part");
    let mut offset = tmp.metadata().map(|m| m.len()).unwrap_or(0);
    let mut request = client.get(url);
    if offset > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let mut response = request
        .send()?
        .error_for_status()
        .with_context(|| format!("download {url}"))?;
    let resumed = offset > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    if !resumed {
        offset = 0;
    }
    let mut file = if resumed {
        fs::OpenOptions::new().append(true).open(&tmp)?
    } else {
        fs::File::create(&tmp)?
    };
    let mut hash = Sha256::new();
    let mut bytes = offset;
    let mut buf = [0u8; 1024 * 1024];
    if resumed {
        let mut prefix = fs::File::open(&tmp)?;
        let mut prefix_buf = [0u8; 1024 * 1024];
        loop {
            let n = prefix.read(&mut prefix_buf)?;
            if n == 0 {
                break;
            }
            hash.update(&prefix_buf[..n]);
        }
    }
    let mut next_progress = 64 * 1024 * 1024u64;
    loop {
        let n = response.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        hash.update(&buf[..n]);
        bytes += n as u64;
        if bytes >= next_progress {
            eprintln!(
                "{{\"phase\":\"download\",\"bytes\":{bytes},\"file\":\"{}\"}}",
                dest.display()
            );
            next_progress += 64 * 1024 * 1024;
        }
    }
    file.sync_all()?;
    fs::rename(tmp, dest)?;
    let sha = hex_digest(hash.finalize());
    Ok(SourceManifest {
        source_url: url.into(),
        revision: revision.into(),
        downloaded_at_utc: chrono::Utc::now().to_rfc3339(),
        bytes,
        sha256: sha,
        row_count: None,
        schema_fingerprint: None,
        observed_timestamp_range: None,
        status: "downloaded".into(),
    })
}
fn manifest_for(url: &str, path: &Path, status: &str) -> Result<SourceManifest> {
    let bytes = fs::metadata(path)?.len();
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut b = [0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n])
    }
    Ok(SourceManifest {
        source_url: url.into(),
        revision: "main (cached; revision in download manifest)".into(),
        downloaded_at_utc: chrono::Utc::now().to_rfc3339(),
        bytes,
        sha256: hex_digest(h.finalize()),
        row_count: None,
        schema_fingerprint: None,
        observed_timestamp_range: None,
        status: status.into(),
    })
}
fn save_manifest(m: &SourceManifest, name: &str) -> Result<()> {
    let p = root().join("manifests");
    fs::create_dir_all(&p)?;
    fs::write(p.join(name), serde_json::to_vec_pretty(m)?)?;
    Ok(())
}
fn mark_sources_processed() -> Result<()> {
    for name in ["crash_fills.json", "liquidations.json"] {
        let path = root().join("manifests").join(name);
        let mut manifest: SourceManifest = serde_json::from_slice(&fs::read(&path)?)?;
        manifest.status = "processed".into();
        save_manifest(&manifest, name)?;
    }
    Ok(())
}
fn download_sources() -> Result<()> {
    let d = root().join("raw");
    let client = reqwest::blocking::Client::builder()
        .user_agent("crash-reconstruction/0.1")
        .build()?;
    let repository: serde_json::Value = client
        .get("https://huggingface.co/api/datasets/Hydromancer/hyperliquid-reservoir")
        .send()?
        .error_for_status()?
        .json()?;
    let revision = repository
        .get("sha")
        .and_then(serde_json::Value::as_str)
        .context("dataset metadata did not provide a commit SHA")?;
    let sources = [
        (
            "crash_fills/fills_2025-10-10.parquet",
            "crash_fills/fills_2025-10-10.parquet",
            "crash_fills.json",
        ),
        (
            "liquidations/liquidations_2025-10.parquet",
            "liquidations/liquidations_2025-10.parquet",
            "liquidations.json",
        ),
    ];
    for (url, path, manifest) in sources {
        let dest = d.join(path);
        let manifest_path = root().join("manifests").join(manifest);
        if dest.exists() && manifest_path.exists() {
            println!("Cached {path}; preserving original source revision manifest");
            continue;
        }
        println!("Downloading {path} at revision {revision}");
        let pinned_url = format!(
            "https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir/resolve/{revision}/{url}"
        );
        let m = download(&client, &pinned_url, &dest, revision)?;
        println!("{} bytes · sha256 {}", m.bytes, m.sha256);
        save_manifest(&m, manifest)?;
    }
    Ok(())
}
fn query(conn: &Connection, sql: &str) -> Result<String> {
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
const QUALITY_METRICS_SQL: &str = "SELECT 'account_fills' metric,count(*)::VARCHAR value FROM account_fills UNION ALL SELECT 'market_executions',count(*)::VARCHAR FROM market_executions UNION ALL SELECT 'liquidation_fills',count(*)::VARCHAR FROM liquidation_fills UNION ALL SELECT 'markets',count(DISTINCT coin)::VARCHAR FROM account_fills UNION ALL SELECT 'unique_participants',count(DISTINCT address)::VARCHAR FROM account_fills UNION ALL SELECT 'market_execution_quote_notional_proxy',sum(abs(price*size))::VARCHAR FROM market_executions UNION ALL SELECT 'canonical_liquidation_notional_proxy',sum(abs(price*size))::VARCHAR FROM liquidation_fills UNION ALL SELECT 'flagged_liquidation_rows_crossed_true',count(*)::VARCHAR FROM crash_fill_liquidations WHERE crossed=true UNION ALL SELECT 'flagged_liquidation_rows_market_method',count(*)::VARCHAR FROM crash_fill_liquidations WHERE liquidation_method='market' UNION ALL SELECT 'flagged_liquidation_rows_backstop_method',count(*)::VARCHAR FROM crash_fill_liquidations WHERE liquidation_method='backstop' UNION ALL SELECT 'crossed_market_liquidation_notional_proxy',sum(abs(price*size))::VARCHAR FROM crash_fill_liquidations WHERE crossed=true AND liquidation_method='market' UNION ALL SELECT 'all_crossed_notional_proxy',sum(abs(price*size))::VARCHAR FROM account_fills WHERE crossed=true UNION ALL SELECT 'bad_prices',count(*)::VARCHAR FROM market_executions WHERE price<=0 UNION ALL SELECT 'bad_sizes',count(*)::VARCHAR FROM market_executions WHERE size<=0 UNION ALL SELECT 'missing_timestamps',count(*)::VARCHAR FROM account_fills WHERE timestamp IS NULL UNION ALL SELECT 'outside_event_window',count(*)::VARCHAR FROM account_fills WHERE timestamp<TIMESTAMPTZ '2025-10-10 00:00:00+00' OR timestamp>=TIMESTAMPTZ '2025-10-11 00:00:00+00' UNION ALL SELECT 'conflicting_trade_ids',count(*)::VARCHAR FROM execution_id_conflicts UNION ALL SELECT 'canonical_market_liquidations',count(*)::VARCHAR FROM liquidation_fills WHERE liquidation_method='market' UNION ALL SELECT 'canonical_backstop_liquidations',count(*)::VARCHAR FROM liquidation_fills WHERE liquidation_method='backstop' UNION ALL SELECT 'unknown_liquidation_method',count(*)::VARCHAR FROM liquidation_fills WHERE liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop') UNION ALL SELECT 'unknown_liquidation_position_side',count(*)::VARCHAR FROM liquidation_fills WHERE NOT regexp_matches(direction,'(Long|Short)$') UNION ALL SELECT 'flagged_crash_fill_liquidations',count(*)::VARCHAR FROM crash_fill_liquidations UNION ALL SELECT 'liquidation_row_count_difference',abs((SELECT count(*) FROM liquidation_fills)-(SELECT count(*) FROM crash_fill_liquidations))::VARCHAR UNION ALL SELECT 'candle_1s_volume_difference',abs((SELECT sum(quote_volume) FROM candles_1s)-(SELECT sum(abs(price*size)) FROM market_executions))::VARCHAR UNION ALL SELECT 'invalid_ohlc_1s',count(*)::VARCHAR FROM candles_1s WHERE low>high OR open<low OR open>high OR close<low";

fn materialize_quality_report(c: &Connection) -> Result<()> {
    c.execute_batch(&format!(
        "CREATE OR REPLACE TABLE data_quality_reports AS WITH metrics AS ({QUALITY_METRICS_SQL}) SELECT metric,value,CASE WHEN metric IN ('bad_prices','bad_sizes','missing_timestamps','outside_event_window','conflicting_trade_ids','invalid_ohlc_1s') AND try_cast(value AS DOUBLE)>0 THEN 'warning' WHEN metric IN ('bad_prices','bad_sizes','missing_timestamps','outside_event_window','conflicting_trade_ids','invalid_ohlc_1s') THEN 'pass' ELSE 'measured' END status,current_timestamp generated_at_utc FROM metrics"
    ))?;
    Ok(())
}

fn materialize_dataset_manifests(c: &Connection) -> Result<()> {
    let dir = root().join("manifests");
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

fn sql_text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn materialize_canonical_tables(c: &Connection) -> Result<()> {
    let statements = [
        (
            "markets",
            r#"
CREATE OR REPLACE TABLE markets AS
WITH source_rows AS (
  SELECT coin,count(*) account_fill_rows,count(DISTINCT address) participant_count
  FROM account_fills GROUP BY coin
), executions AS (
  SELECT coin,count(*) execution_count,min(epoch_ms(timestamp)) first_execution_ms,
         max(epoch_ms(timestamp)) last_execution_ms
  FROM market_executions GROUP BY coin
)
SELECT coalesce(s.coin,e.coin) market,coalesce(s.account_fill_rows,0) account_fill_rows,
       coalesce(e.execution_count,0) execution_count,coalesce(s.participant_count,0) participant_count,
       e.first_execution_ms,e.last_execution_ms
FROM source_rows s FULL OUTER JOIN executions e USING(coin);
"#,
        ),
        (
            "accounts",
            r#"

CREATE OR REPLACE TABLE accounts AS
SELECT lower(address) address,count(*) account_fill_rows,count(DISTINCT coin) markets,
       min(epoch_ms(timestamp)) first_observed_ms,max(epoch_ms(timestamp)) last_observed_ms
FROM account_fills GROUP BY lower(address);
"#,
        ),
        (
            "account_metrics",
            r#"

CREATE OR REPLACE TABLE account_metrics AS
WITH activity AS (
  SELECT lower(address) address,count(*) fill_rows,count(DISTINCT coin) markets,
         sum(abs(price*size)) account_side_turnover,sum(coalesce(realized_pnl,0)) realized_pnl,
         sum(coalesce(fee,0)) fees,avg(abs(price*size)) mean_fill_notional,
         quantile_cont(abs(price*size),0.5) p50_fill_notional,
         quantile_cont(abs(price*size),0.9) p90_fill_notional,
         quantile_cont(abs(price*size),0.99) p99_fill_notional,max(abs(price*size)) largest_fill_notional
  FROM account_fills GROUP BY lower(address)
), liqs AS (
  SELECT lower(address) address,count(*) liquidation_fills,sum(abs(price*size)) liquidation_notional
  FROM liquidation_fills GROUP BY lower(address)
)
SELECT a.*,coalesce(l.liquidation_fills,0) liquidation_fills,
       coalesce(l.liquidation_notional,0) liquidation_notional
FROM activity a LEFT JOIN liqs l USING(address);
"#,
        ),
        (
            "liquidation_metrics",
            r#"

CREATE OR REPLACE TABLE liquidation_metrics AS
WITH buckets AS (
  SELECT coin,epoch_ms(timestamp)-epoch_ms(timestamp)%300000 timestamp_ms,count(*) liquidation_fills,
         sum(abs(price*size)) notional,
         sum(CASE WHEN regexp_matches(direction,'Long$') THEN abs(price*size) ELSE 0 END) long_position_notional,
         sum(CASE WHEN regexp_matches(direction,'Short$') THEN abs(price*size) ELSE 0 END) short_position_notional,
         sum(CASE WHEN NOT coalesce(regexp_matches(direction,'(Long|Short)$'),false) THEN abs(price*size) ELSE 0 END) unknown_position_notional,
         sum(CASE WHEN liquidation_method='market' THEN abs(price*size) ELSE 0 END) market_notional,
         sum(CASE WHEN liquidation_method='backstop' THEN abs(price*size) ELSE 0 END) backstop_notional,
         sum(CASE WHEN liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop') THEN abs(price*size) ELSE 0 END) unknown_method_notional,
         max(abs(price*size)) largest_fill_notional
  FROM liquidation_fills GROUP BY coin,timestamp_ms
)
SELECT *,sum(notional) OVER(PARTITION BY coin ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) cumulative_notional
FROM buckets;
"#,
        ),
        (
            "trade_size_histograms",
            r#"

CREATE OR REPLACE TABLE trade_size_histograms AS SELECT * FROM market_trade_size_distribution;
"#,
        ),
    ];
    for (table, statement) in statements {
        c.execute_batch(statement)
            .with_context(|| format!("materialize canonical {table} table"))?;
    }
    materialize_quality_report(c).context("materialize data_quality_reports table")?;
    materialize_dataset_manifests(c).context("materialize dataset_manifests table")?;
    Ok(())
}

fn materialize_detection(c: &Connection) -> Result<()> {
    use crash_event_detection::{
        DetectionConfig, DetectionMode, EVENT_END_MS, EVENT_START_MS, detect,
        storage::load_observations,
    };
    let config = match std::env::var("CRASH_EVENT_DETECTION_CONFIG") {
        Ok(value) => serde_json::from_str::<DetectionConfig>(&value)
            .context("invalid CRASH_EVENT_DETECTION_CONFIG JSON")?,
        Err(std::env::VarError::NotPresent) => DetectionConfig::default(),
        Err(error) => return Err(error.into()),
    };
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

fn local_conn() -> Result<Connection> {
    let db = root().join("processed/crash.duckdb");
    fs::create_dir_all(db.parent().unwrap())?;
    Ok(Connection::open(db)?)
}
fn normalize() -> Result<()> {
    let raw = root().join("raw/crash_fills/fills_2025-10-10.parquet");
    let liq = root().join("raw/liquidations/liquidations_2025-10.parquet");
    if !raw.exists() || !liq.exists() {
        anyhow::bail!("missing required source; run `crash-cli download` first")
    }
    let conn = local_conn()?;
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
    println!(
        "Normalized account fills, crossed ordinary executions (one row per trade_id), and canonical October Hyperliquid liquidations. Crash-fill liquidation flags are retained separately for reconciliation."
    );
    Ok(())
}
fn reconstruct() -> Result<()> {
    let c = local_conn()?;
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
    println!("Reconstructed observed 1s, 5s, 15s, 30s, 1m, 5m, 15m, and 1h execution candles.");
    Ok(())
}

struct AnalysisConfig {
    rolling_windows: Vec<u64>,
    intervals: Vec<(String, u64)>,
    size_buckets: Vec<f64>,
}

fn analysis_configuration() -> Result<AnalysisConfig> {
    let windows = std::env::var("CRASH_ROLLING_WINDOWS_MINUTES")
        .unwrap_or_else(|_| "15,60".into())
        .split(',')
        .map(str::trim)
        .map(str::parse::<u64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if windows.is_empty()
        || windows
            .iter()
            .any(|minutes| *minutes < 5 || *minutes > 1_440 || minutes % 5 != 0)
        || windows.windows(2).any(|pair| pair[0] >= pair[1])
    {
        anyhow::bail!(
            "CRASH_ROLLING_WINDOWS_MINUTES must be strictly increasing, unique multiples of 5 between 5 and 1440"
        );
    }
    let intervals = std::env::var("CRASH_ANALYTICS_INTERVALS")
        .unwrap_or_else(|_| "5m,15m,1h".into())
        .split(',')
        .map(str::trim)
        .map(|value| match value {
            "1s" => Ok((value.to_string(), 1_000)),
            "5s" => Ok((value.to_string(), 5_000)),
            "15s" => Ok((value.to_string(), 15_000)),
            "30s" => Ok((value.to_string(), 30_000)),
            "1m" => Ok((value.to_string(), 60_000)),
            "5m" => Ok((value.to_string(), 300_000)),
            "15m" => Ok((value.to_string(), 900_000)),
            "1h" => Ok((value.to_string(), 3_600_000)),
            _ => anyhow::bail!("unsupported interval {value:?} in CRASH_ANALYTICS_INTERVALS"),
        })
        .collect::<Result<Vec<_>>>()?;
    if intervals.is_empty() || intervals.windows(2).any(|pair| pair[0].1 >= pair[1].1) {
        anyhow::bail!("CRASH_ANALYTICS_INTERVALS must be strictly increasing without duplicates");
    }
    let buckets = std::env::var("CRASH_TRADE_SIZE_BUCKETS")
        .unwrap_or_else(|_| "100,1000,10000,100000,1000000".into())
        .split(',')
        .map(str::trim)
        .map(str::parse::<f64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if buckets.is_empty()
        || buckets
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        || buckets.windows(2).any(|pair| pair[0] >= pair[1])
    {
        anyhow::bail!(
            "CRASH_TRADE_SIZE_BUCKETS must contain strictly increasing positive finite quote-notional limits"
        );
    }
    Ok(AnalysisConfig {
        rolling_windows: windows,
        intervals,
        size_buckets: buckets,
    })
}

fn analyze() -> Result<()> {
    let AnalysisConfig {
        rolling_windows,
        intervals,
        size_buckets,
    } = analysis_configuration()?;
    let c = local_conn()?;
    let interval_selects = intervals
        .iter()
        .map(|(interval, width)| format!("SELECT coin,'{interval}' bar_interval,{width} width,timestamp_ms,close FROM candles_{interval}"))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let analytics_sql = format!(
        r#"
CREATE OR REPLACE TABLE market_returns_5m AS
WITH lagged AS (
  SELECT coin,timestamp_ms,close,LAG(timestamp_ms) OVER(PARTITION BY coin ORDER BY timestamp_ms) previous_ms,
         LAG(close) OVER(PARTITION BY coin ORDER BY timestamp_ms) previous_close
  FROM candles_5m
)
SELECT coin,timestamp_ms,
       CASE WHEN timestamp_ms-previous_ms=300000 AND close>0 AND previous_close>0
            THEN ln(close/previous_close) END AS log_return
FROM lagged;

CREATE OR REPLACE TABLE market_aggressor_flow_5m AS
SELECT coin,epoch_ms(timestamp)-epoch_ms(timestamp)%300000 timestamp_ms,
       count(*) trade_count,
       sum(CASE WHEN upper(coalesce(side,''))='B' THEN abs(size) ELSE 0 END) buy_initiated_base_volume,
       sum(CASE WHEN upper(coalesce(side,''))='A' THEN abs(size) ELSE 0 END) sell_initiated_base_volume,
       sum(CASE WHEN upper(coalesce(side,''))='B' THEN abs(price*size) ELSE 0 END) buy_initiated_quote_notional,
       sum(CASE WHEN upper(coalesce(side,''))='A' THEN abs(price*size) ELSE 0 END) sell_initiated_quote_notional,
       sum(CASE WHEN upper(coalesce(side,'')) NOT IN ('A','B') THEN abs(size) ELSE 0 END) unclassified_base_volume,
       sum(CASE WHEN upper(coalesce(side,'')) NOT IN ('A','B') THEN abs(price*size) ELSE 0 END) unclassified_quote_notional
FROM market_executions GROUP BY coin,timestamp_ms;

CREATE OR REPLACE TABLE market_cvd_5m AS
WITH flow AS (
  SELECT coin,timestamp_ms,buy_initiated_base_volume-sell_initiated_base_volume net_aggressive_base_volume,
         buy_initiated_quote_notional-sell_initiated_quote_notional net_aggressive_quote_notional
  FROM market_aggressor_flow_5m
)
SELECT coin,timestamp_ms,net_aggressive_base_volume,net_aggressive_quote_notional,
       sum(net_aggressive_base_volume) OVER(PARTITION BY coin ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) cumulative_base_volume_delta,
       sum(net_aggressive_quote_notional) OVER(PARTITION BY coin ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) cumulative_quote_volume_delta
FROM flow;

CREATE OR REPLACE TABLE market_drawdown_5m AS
WITH running AS (
  SELECT coin,timestamp_ms,open,high,low,close,
         max(high) OVER(PARTITION BY coin ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) running_high,
         arg_max(timestamp_ms,high) OVER(PARTITION BY coin ORDER BY timestamp_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) peak_timestamp_ms,
         LAG(close,3) OVER(PARTITION BY coin ORDER BY timestamp_ms) close_15m_ago,
         LAG(timestamp_ms,3) OVER(PARTITION BY coin ORDER BY timestamp_ms) timestamp_15m_ago
  FROM candles_5m
)
SELECT coin,timestamp_ms,open,high,low,close,running_high,peak_timestamp_ms,
       (low/running_high-1)*100 AS drawdown_pct,
       CASE WHEN timestamp_ms-timestamp_15m_ago=900000 AND close_15m_ago>0
            THEN (close/close_15m_ago-1)*100 END AS price_change_15m_pct,
       CASE WHEN timestamp_ms-timestamp_15m_ago=900000 AND close_15m_ago>0
            THEN (close/close_15m_ago-1)*100 END AS decline_15m_pct
FROM running WHERE running_high>0 AND low>0;

CREATE OR REPLACE TABLE market_trade_size_summary AS
SELECT coin,count(*) trade_count,avg(abs(size)) mean_base_size,
       quantile_cont(abs(size),0.5) median_base_size,
       quantile_cont(abs(size),0.9) p90_base_size,
       quantile_cont(abs(size),0.99) p99_base_size,
       avg(abs(price*size)) mean_notional,
       quantile_cont(abs(price*size),0.5) median_notional,
       quantile_cont(abs(price*size),0.9) p90_notional,
       quantile_cont(abs(price*size),0.95) p95_notional,
       quantile_cont(abs(price*size),0.99) p99_notional,
       max(abs(price*size)) largest_notional
FROM market_executions GROUP BY coin;

CREATE OR REPLACE TABLE market_activity_1s AS
SELECT coin,timestamp_ms,trade_count AS trades_per_second,quote_volume,base_volume,vwap
FROM candles_1s;
CREATE OR REPLACE TABLE market_activity_1m AS
SELECT coin,timestamp_ms,trade_count AS trades_per_minute,quote_volume,base_volume,vwap
FROM candles_1m;

CREATE OR REPLACE TABLE market_execution_raw_side_flow AS
SELECT coin,coalesce(side,'unknown') raw_side,count(*) trade_count,
       sum(abs(price*size)) quote_notional
FROM market_executions GROUP BY coin,coalesce(side,'unknown');

CREATE OR REPLACE TABLE market_trade_size_ecdf AS
WITH frequencies AS (
  SELECT coin,abs(price*size) quote_notional,count(*) frequency
  FROM market_executions GROUP BY coin,abs(price*size)
), cumulative AS (
  SELECT coin,quote_notional,frequency,
         sum(frequency) OVER(PARTITION BY coin ORDER BY quote_notional ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) cumulative_trades,
         sum(frequency) OVER(PARTITION BY coin) total_trades
  FROM frequencies
)
SELECT coin,quote_notional,frequency,cumulative_trades,total_trades,
       cumulative_trades::DOUBLE/NULLIF(total_trades,0) cumulative_fraction
FROM cumulative;

CREATE OR REPLACE TABLE market_trade_size_log_histogram AS
WITH grouped AS (
  SELECT coin,CASE WHEN abs(price*size)=0 THEN -1 ELSE floor(log10(abs(price*size)))::INTEGER END log10_bucket,
         count(*) trade_count,sum(abs(price*size)) quote_notional
  FROM market_executions GROUP BY coin,CASE WHEN abs(price*size)=0 THEN -1 ELSE floor(log10(abs(price*size)))::INTEGER END
), totals AS (
  SELECT coin,sum(trade_count) total_trades,sum(quote_notional) total_notional FROM grouped GROUP BY coin
)
SELECT g.coin,g.log10_bucket,g.trade_count,g.quote_notional,
       g.trade_count::DOUBLE/NULLIF(t.total_trades,0) trade_fraction,
       g.quote_notional/NULLIF(t.total_notional,0) notional_fraction
FROM grouped g JOIN totals t USING(coin);

CREATE OR REPLACE TABLE market_recovery AS
WITH bounds AS (
  SELECT coin,first(close ORDER BY timestamp_ms) reference_price,
         min(low) event_low,arg_min(timestamp_ms,low) low_timestamp_ms,
         last(close ORDER BY timestamp_ms) final_close
  FROM candles_5m GROUP BY coin
), targets AS (
  SELECT *,CASE WHEN reference_price>event_low THEN event_low+(reference_price-event_low)*0.25 END target_25,
           CASE WHEN reference_price>event_low THEN event_low+(reference_price-event_low)*0.50 END target_50,
           CASE WHEN reference_price>event_low THEN event_low+(reference_price-event_low)*0.75 END target_75
  FROM bounds
), milestones AS (
  SELECT t.coin,
         min(c.timestamp_ms) FILTER(WHERE t.reference_price>t.event_low AND c.timestamp_ms>t.low_timestamp_ms AND c.close>=t.target_25) time_to_25pct_ms,
         min(c.timestamp_ms) FILTER(WHERE t.reference_price>t.event_low AND c.timestamp_ms>t.low_timestamp_ms AND c.close>=t.target_50) time_to_50pct_ms,
         min(c.timestamp_ms) FILTER(WHERE t.reference_price>t.event_low AND c.timestamp_ms>t.low_timestamp_ms AND c.close>=t.target_75) time_to_75pct_ms,
         min(c.timestamp_ms) FILTER(WHERE t.reference_price>t.event_low AND c.timestamp_ms>t.low_timestamp_ms AND c.close>=t.reference_price) time_to_full_recovery_ms
  FROM targets t JOIN candles_5m c USING(coin) GROUP BY t.coin
)
SELECT t.coin,t.reference_price,t.event_low,t.low_timestamp_ms,t.final_close,
       CASE WHEN t.reference_price>t.event_low THEN (t.reference_price-t.event_low)/t.reference_price*100 END max_observed_loss_pct,
       CASE WHEN t.reference_price>t.event_low THEN (t.final_close-t.event_low)/(t.reference_price-t.event_low)*100 END loss_recovered_pct,
       m.time_to_25pct_ms,(m.time_to_25pct_ms-t.low_timestamp_ms)/60000.0 minutes_to_25pct,
       m.time_to_50pct_ms,(m.time_to_50pct_ms-t.low_timestamp_ms)/60000.0 minutes_to_50pct,
       m.time_to_75pct_ms,(m.time_to_75pct_ms-t.low_timestamp_ms)/60000.0 minutes_to_75pct,
       m.time_to_full_recovery_ms,(m.time_to_full_recovery_ms-t.low_timestamp_ms)/60000.0 minutes_to_full_recovery,
       (t.reference_price>t.event_low AND m.time_to_full_recovery_ms IS NOT NULL) full_recovery_reached
FROM targets t JOIN milestones m USING(coin);

CREATE OR REPLACE TABLE market_volatility_summary AS
WITH all_bars AS (
  {interval_selects}
), lagged AS (
  SELECT *,lag(timestamp_ms) OVER(PARTITION BY coin,bar_interval ORDER BY timestamp_ms) previous_ms,
           lag(close) OVER(PARTITION BY coin,bar_interval ORDER BY timestamp_ms) previous_close
  FROM all_bars
), returns AS (
  SELECT coin,bar_interval,ln(close/previous_close) log_return
  FROM lagged WHERE timestamp_ms-previous_ms=width AND close>0 AND previous_close>0
)
SELECT coin,bar_interval AS interval,count(*) sample_size,stddev_samp(log_return) return_stddev,
       sqrt(sum(log_return*log_return)) realized_volatility,
       avg(abs(log_return)) mean_absolute_return
FROM returns GROUP BY coin,bar_interval;
"#
    );
    for (index, statement) in analytics_sql.split(';').enumerate() {
        if !statement.trim().is_empty() {
            c.execute_batch(statement)
                .with_context(|| format!("materialize analytical statement {}", index + 1))?;
        }
    }

    let unions: Vec<String> = rolling_windows.iter().map(|minutes| {
        let samples = minutes / 5;
        format!("SELECT coin,timestamp_ms,{minutes}::INTEGER window_minutes,count(log_return) OVER w sample_size,CASE WHEN count(log_return) OVER w={samples} THEN stddev_pop(log_return) OVER w END rolling_return_stddev,CASE WHEN count(log_return) OVER w={samples} THEN avg(abs(log_return)) OVER w END rolling_absolute_return,CASE WHEN count(log_return) OVER w={samples} THEN sqrt(sum(log_return*log_return) OVER w) END realized_volatility FROM market_returns_5m WINDOW w AS (PARTITION BY coin ORDER BY timestamp_ms ROWS BETWEEN {} PRECEDING AND CURRENT ROW)", samples.saturating_sub(1))
    }).collect();
    c.execute_batch(&format!(
        "CREATE OR REPLACE TABLE market_rolling_volatility AS {}",
        unions.join(" UNION ALL ")
    ))?;

    let case_expr =
        size_buckets
            .iter()
            .enumerate()
            .fold(String::from("CASE"), |mut sql, (index, limit)| {
                use std::fmt::Write as _;
                let _ = write!(sql, " WHEN quote_notional < {limit} THEN {index}");
                sql
            })
            + &format!(" ELSE {} END", size_buckets.len());
    use std::fmt::Write as _;
    let mut lower_bounds = String::from("CASE bucket_index WHEN 0 THEN 0.0");
    let mut upper_bounds = String::from("CASE");
    for (index, limit) in size_buckets.iter().enumerate() {
        use std::fmt::Write as _;
        let _ = write!(upper_bounds, " WHEN bucket_index={index} THEN {limit}");
        let _ = write!(lower_bounds, " WHEN {} THEN {limit}", index + 1);
    }
    let _ = write!(upper_bounds, " ELSE NULL END");
    let _ = write!(lower_bounds, " ELSE {} END", size_buckets.last().unwrap());
    c.execute_batch(&format!(r#"
CREATE OR REPLACE TABLE market_trade_size_distribution AS
WITH source AS (
  SELECT coin,abs(price*size) quote_notional FROM market_executions
), bucketed AS (
  SELECT coin,quote_notional,{case_expr} bucket_index FROM source
), grouped AS (
  SELECT coin,bucket_index,count(*) trade_count,sum(quote_notional) quote_notional
  FROM bucketed GROUP BY coin,bucket_index
), totals AS (
  SELECT coin,sum(trade_count) total_trades,sum(quote_notional) total_notional FROM grouped GROUP BY coin
)
SELECT g.coin,g.bucket_index,
       {lower_bounds} lower_bound,
       {upper_bounds} upper_bound,
       g.trade_count,g.quote_notional,
       g.trade_count::DOUBLE/NULLIF(t.total_trades,0) trade_fraction,
       g.quote_notional/NULLIF(t.total_notional,0) notional_fraction
FROM grouped g JOIN totals t USING(coin);
"#))?;

    c.execute_batch("CREATE OR REPLACE TABLE market_metrics AS WITH executions AS (SELECT coin,count(*) trade_count,sum(abs(price*size)) quote_volume,sum(size) base_volume,sum(abs(price*size))/NULLIF(sum(size),0) vwap,first(price ORDER BY timestamp,trade_id) open_price,last(price ORDER BY timestamp,trade_id) close_price,max(price) high_price,min(price) low_price,last(price ORDER BY timestamp,trade_id)-first(price ORDER BY timestamp,trade_id) absolute_price_change,(last(price ORDER BY timestamp,trade_id)/NULLIF(first(price ORDER BY timestamp,trade_id),0)-1)*100 percentage_price_change_pct,max(abs(price*size)) largest_execution,arg_min(epoch_ms(timestamp),price) time_of_observed_low_ms FROM market_executions GROUP BY coin), participants AS (SELECT coin,count(DISTINCT address) participants FROM account_fills GROUP BY coin), dd AS (SELECT coin,min(drawdown_pct) max_drawdown_pct,arg_min(timestamp_ms,drawdown_pct) time_of_max_drawdown_ms,min(decline_15m_pct) max_short_window_decline_15m_pct,arg_min(timestamp_ms,decline_15m_pct) time_of_max_short_window_decline_ms FROM market_drawdown_5m GROUP BY coin) SELECT e.*,p.participants,s.mean_base_size,s.median_base_size,s.p90_base_size,s.p99_base_size,s.mean_notional,s.median_notional,s.p90_notional,s.p95_notional,s.p99_notional,d.max_drawdown_pct,d.time_of_max_drawdown_ms,d.max_short_window_decline_15m_pct,d.time_of_max_short_window_decline_ms FROM executions e LEFT JOIN participants p USING(coin) LEFT JOIN market_trade_size_summary s USING(coin) LEFT JOIN dd d USING(coin)")?;
    materialize_canonical_tables(&c)?;
    materialize_detection(&c).context("materialize event detection")?;

    println!(
        "Computed market statistics, canonical market/account/liquidation tables, event phases and annotations, quality reports, source manifests, recovery, activity, volatility, aggressor flow/CVD, and configurable trade-size distributions."
    );
    Ok(())
}

fn aggregate() -> Result<()> {
    analyze()?;
    mark_sources_processed()?;
    let c = local_conn()?;
    materialize_dataset_manifests(&c)?;
    let dir = root().join("aggregates");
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
    println!(
        "Wrote queryable Parquet aggregate tables under {}",
        dir.display()
    );
    Ok(())
}
fn validate() -> Result<()> {
    let c = local_conn()?;
    materialize_quality_report(&c)?;
    let report = query(
        &c,
        "SELECT metric,value FROM data_quality_reports ORDER BY metric",
    )?;
    println!("{report}");
    let quality = root().join("quality");
    fs::create_dir_all(&quality)?;
    let mut metrics = serde_json::Map::new();
    for line in report.lines() {
        let mut p = line.splitn(2, '\t');
        if let (Some(k), Some(v)) = (p.next(), p.next()) {
            metrics.insert(k.to_string(), serde_json::Value::String(v.to_string()));
        }
    }
    fs::write(quality.join("validation.tsv"), &report)?;
    fs::write(
        quality.join("validation.json"),
        serde_json::to_vec_pretty(&metrics)?,
    )?;
    Ok(())
}
fn inspect() -> Result<()> {
    let c = Connection::open_in_memory()?;
    for (name, path, url, manifest) in [
        (
            "crash_fills",
            root().join("raw/crash_fills/fills_2025-10-10.parquet"),
            format!("{HF}/crash_fills/fills_2025-10-10.parquet"),
            "crash_fills.json",
        ),
        (
            "liquidations",
            root().join("raw/liquidations/liquidations_2025-10.parquet"),
            format!("{HF}/liquidations/liquidations_2025-10.parquet"),
            "liquidations.json",
        ),
    ] {
        if !path.exists() {
            anyhow::bail!("{name} source missing at {}; run download", path.display())
        }
        let p = path.to_string_lossy().replace('\'', "''");
        let schema = query(&c, &format!("DESCRIBE SELECT * FROM read_parquet('{p}')"))?;
        println!("{name} Parquet schema\n{schema}");
        // Inspect the source's physical Parquet types as well as DuckDB's
        // query-facing types. Polars preserves timestamp units in this schema.
        let polars_schema = LazyFrame::scan_parquet(
            PlRefPath::try_from_pathbuf(path.clone())?,
            ScanArgsParquet::default(),
        )?
        .collect_schema()?;
        let polars_schema_text = format!("{polars_schema:?}");
        println!("{name} Polars lazy schema\n{polars_schema_text}");
        println!(
            "{name} representative records\n{}",
            query(
                &c,
                &format!(
                    "SELECT coin,dex,price::VARCHAR,size::VARCHAR,side,timestamp::VARCHAR,direction,trade_id::VARCHAR,address,crossed::VARCHAR,is_liquidation::VARCHAR,liquidation_method FROM read_parquet('{p}') LIMIT 5"
                )
            )?
        );
        let info = query(
            &c,
            &format!(
                "SELECT count(*)::VARCHAR, min(timestamp)::VARCHAR, max(timestamp)::VARCHAR FROM read_parquet('{p}')"
            ),
        )?;
        let cols: Vec<_> = info.trim().split('\t').collect();
        let fingerprint = hex_digest(Sha256::digest(polars_schema_text.as_bytes()));
        let mp = root().join("manifests").join(manifest);
        let mut m = if mp.exists() {
            serde_json::from_slice::<SourceManifest>(&fs::read(&mp)?)?
        } else {
            manifest_for(&url, &path, "inspected")?
        };
        m.row_count = cols.first().and_then(|v| v.parse().ok());
        if cols.len() >= 3 {
            m.observed_timestamp_range = Some([cols[1].to_string(), cols[2].to_string()]);
        }
        m.schema_fingerprint = Some(fingerprint);
        m.status = "inspected".into();
        save_manifest(&m, manifest)?;
        println!("{name} rows and timestamp range: {}", info.trim());
    }
    Ok(())
}
fn benchmark() -> Result<()> {
    let db = root().join("processed/crash.duckdb");
    if !db.exists() {
        anyhow::bail!(
            "processed database missing at {}; run prepare first",
            db.display()
        )
    }
    let conn = Connection::open(&db)?;
    let queries = [
        (
            "account_fill_count",
            "SELECT count(*)::VARCHAR FROM account_fills",
        ),
        (
            "one_minute_candle_scan",
            "SELECT count(*)::VARCHAR,sum(quote_volume)::VARCHAR FROM candles_1m",
        ),
        (
            "liquidation_method_aggregation",
            "SELECT liquidation_method,count(*)::VARCHAR,sum(abs(price*size))::VARCHAR FROM liquidation_fills GROUP BY liquidation_method",
        ),
    ];
    let mut results = Vec::new();
    for (name, sql) in queries {
        let start = Instant::now();
        let output = query(&conn, sql)?;
        let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;
        println!(
            "{name}\t{elapsed_ms:.3} ms\t{}",
            output.trim().replace('\n', " | ")
        );
        results.push(json!({"name":name,"elapsed_ms":elapsed_ms,"result":output.trim()}));
    }
    let report = json!({
        "measured_at_utc": chrono::Utc::now().to_rfc3339(),
        "platform": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "database_bytes": fs::metadata(&db)?.len(),
        "source_revision": serde_json::from_slice::<SourceManifest>(&fs::read(root().join("manifests/crash_fills.json"))?)?.revision,
        "method":"single local run per query; cache state not controlled; not a comparative benchmark",
        "queries":results
    });
    let dir = root().join("quality");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("benchmark.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(())
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Inspect => inspect(),
        Command::Download => download_sources(),
        Command::Normalize => normalize(),
        Command::Reconstruct => reconstruct(),
        Command::Analyze => analyze(),
        Command::Aggregate => aggregate(),
        Command::Validate => validate(),
        Command::Benchmark => benchmark(),
        Command::Prepare => {
            download_sources()?;
            inspect()?;
            normalize()?;
            reconstruct()?;
            validate()?;
            aggregate()
        }
    }
}
