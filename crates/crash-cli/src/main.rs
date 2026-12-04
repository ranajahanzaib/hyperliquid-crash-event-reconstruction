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
fn aggregate() -> Result<()> {
    let c = local_conn()?;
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
    ] {
        let p = dir.join(file).to_string_lossy().replace('\'', "''");
        c.execute_batch(&format!(
            "COPY {table} TO '{p}' (FORMAT PARQUET, COMPRESSION ZSTD)"
        ))?;
    }
    mark_sources_processed()?;
    println!(
        "Wrote queryable Parquet aggregate tables under {}",
        dir.display()
    );
    Ok(())
}
fn validate() -> Result<()> {
    let c = local_conn()?;
    let report = query(
        &c,
        "SELECT 'account_fills' metric,count(*)::VARCHAR value FROM account_fills UNION ALL SELECT 'market_executions',count(*)::VARCHAR FROM market_executions UNION ALL SELECT 'liquidation_fills',count(*)::VARCHAR FROM liquidation_fills UNION ALL SELECT 'markets',count(DISTINCT coin)::VARCHAR FROM account_fills UNION ALL SELECT 'unique_participants',count(DISTINCT address)::VARCHAR FROM account_fills UNION ALL SELECT 'market_execution_quote_notional_proxy',sum(abs(price*size))::VARCHAR FROM market_executions UNION ALL SELECT 'canonical_liquidation_notional_proxy',sum(abs(price*size))::VARCHAR FROM liquidation_fills UNION ALL SELECT 'flagged_liquidation_rows_crossed_true',count(*)::VARCHAR FROM crash_fill_liquidations WHERE crossed=true UNION ALL SELECT 'flagged_liquidation_rows_market_method',count(*)::VARCHAR FROM crash_fill_liquidations WHERE liquidation_method='market' UNION ALL SELECT 'flagged_liquidation_rows_backstop_method',count(*)::VARCHAR FROM crash_fill_liquidations WHERE liquidation_method='backstop' UNION ALL SELECT 'crossed_market_liquidation_notional_proxy',sum(abs(price*size))::VARCHAR FROM crash_fill_liquidations WHERE crossed=true AND liquidation_method='market' UNION ALL SELECT 'all_crossed_notional_proxy',sum(abs(price*size))::VARCHAR FROM account_fills WHERE crossed=true UNION ALL SELECT 'bad_prices',count(*)::VARCHAR FROM market_executions WHERE price<=0 UNION ALL SELECT 'bad_sizes',count(*)::VARCHAR FROM market_executions WHERE size<=0 UNION ALL SELECT 'missing_timestamps',count(*)::VARCHAR FROM account_fills WHERE timestamp IS NULL UNION ALL SELECT 'outside_event_window',count(*)::VARCHAR FROM account_fills WHERE timestamp<TIMESTAMPTZ '2025-10-10 00:00:00+00' OR timestamp>=TIMESTAMPTZ '2025-10-11 00:00:00+00' UNION ALL SELECT 'conflicting_trade_ids',count(*)::VARCHAR FROM execution_id_conflicts UNION ALL SELECT 'canonical_market_liquidations',count(*)::VARCHAR FROM liquidation_fills WHERE liquidation_method='market' UNION ALL SELECT 'canonical_backstop_liquidations',count(*)::VARCHAR FROM liquidation_fills WHERE liquidation_method='backstop' UNION ALL SELECT 'unknown_liquidation_method',count(*)::VARCHAR FROM liquidation_fills WHERE liquidation_method IS NULL OR liquidation_method NOT IN ('market','backstop') UNION ALL SELECT 'unknown_liquidation_position_side',count(*)::VARCHAR FROM liquidation_fills WHERE NOT regexp_matches(direction,'(Long|Short)$') UNION ALL SELECT 'flagged_crash_fill_liquidations',count(*)::VARCHAR FROM crash_fill_liquidations UNION ALL SELECT 'liquidation_row_count_difference',abs((SELECT count(*) FROM liquidation_fills)-(SELECT count(*) FROM crash_fill_liquidations))::VARCHAR UNION ALL SELECT 'candle_1s_volume_difference',abs((SELECT sum(quote_volume) FROM candles_1s)-(SELECT sum(abs(price*size)) FROM market_executions))::VARCHAR UNION ALL SELECT 'invalid_ohlc_1s',count(*)::VARCHAR FROM candles_1s WHERE low>high OR open<low OR open>high OR close<low",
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
