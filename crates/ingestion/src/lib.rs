//! Download and inspect source Parquet files and record their provenance.
use anyhow::{Context, Result};
use crash_domain::SourceManifest;
use crash_storage::query;
use duckdb::Connection;
use polars::prelude::{LazyFrame, PlRefPath, ScanArgsParquet};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const HF: &str = "https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir/resolve/main";

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn download(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    revision: &str,
    report: &mut dyn FnMut(String),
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
            report(format!("Downloading {}: {bytes} bytes", dest.display()));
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
pub fn save_manifest(root: &Path, m: &SourceManifest, name: &str) -> Result<()> {
    let p = root.join("manifests");
    fs::create_dir_all(&p)?;
    fs::write(p.join(name), serde_json::to_vec_pretty(m)?)?;
    Ok(())
}
pub fn mark_sources_processed(root: &Path) -> Result<()> {
    for name in ["crash_fills.json", "liquidations.json"] {
        let path = root.join("manifests").join(name);
        let mut manifest: SourceManifest = serde_json::from_slice(&fs::read(&path)?)?;
        manifest.status = "processed".into();
        save_manifest(root, &manifest, name)?;
    }
    Ok(())
}
pub fn download_sources(root: &Path, report: &mut dyn FnMut(String)) -> Result<()> {
    let d = root.join("raw");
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
        let manifest_path = root.join("manifests").join(manifest);
        if dest.exists() && manifest_path.exists() {
            report(format!(
                "Cached {path}; preserving original source revision manifest"
            ));
            continue;
        }
        report(format!("Downloading {path} at revision {revision}"));
        let pinned_url = format!(
            "https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir/resolve/{revision}/{url}"
        );
        let m = download(&client, &pinned_url, &dest, revision, report)?;
        report(format!("{} bytes · sha256 {}", m.bytes, m.sha256));
        save_manifest(root, &m, manifest)?;
    }
    Ok(())
}
pub fn inspect(root: &Path, report: &mut dyn FnMut(String)) -> Result<()> {
    let c = Connection::open_in_memory()?;
    for (name, path, url, manifest) in [
        (
            "crash_fills",
            root.join("raw/crash_fills/fills_2025-10-10.parquet"),
            format!("{HF}/crash_fills/fills_2025-10-10.parquet"),
            "crash_fills.json",
        ),
        (
            "liquidations",
            root.join("raw/liquidations/liquidations_2025-10.parquet"),
            format!("{HF}/liquidations/liquidations_2025-10.parquet"),
            "liquidations.json",
        ),
    ] {
        if !path.exists() {
            anyhow::bail!("{name} source missing at {}; run download", path.display())
        }
        let p = path.to_string_lossy().replace('\'', "''");
        let schema = query(&c, &format!("DESCRIBE SELECT * FROM read_parquet('{p}')"))?;
        report(format!("{name} Parquet schema\n{schema}"));
        // Inspect the source's physical Parquet types as well as DuckDB's
        // query-facing types. Polars preserves timestamp units in this schema.
        let polars_schema = LazyFrame::scan_parquet(
            PlRefPath::try_from_pathbuf(path.clone())?,
            ScanArgsParquet::default(),
        )?
        .collect_schema()?;
        let polars_schema_text = format!("{polars_schema:?}");
        report(format!("{name} Polars lazy schema\n{polars_schema_text}"));
        let columns = if name == "crash_fills" {
            "coin,dex,price::VARCHAR,size::VARCHAR,side,timestamp::VARCHAR,direction,trade_id::VARCHAR,address,crossed::VARCHAR,is_liquidation::VARCHAR,liquidation_method"
        } else {
            "coin,dex,price::VARCHAR,size::VARCHAR,timestamp::VARCHAR,direction,trade_id::VARCHAR,address,liquidation_method"
        };
        report(format!(
            "{name} representative records\n{}",
            query(
                &c,
                &format!("SELECT {columns} FROM read_parquet('{p}') LIMIT 5")
            )?
        ));
        let info = query(
            &c,
            &format!(
                "SELECT count(*)::VARCHAR, min(timestamp)::VARCHAR, max(timestamp)::VARCHAR FROM read_parquet('{p}')"
            ),
        )?;
        let cols: Vec<_> = info.trim().split('\t').collect();
        let fingerprint = hex_digest(Sha256::digest(polars_schema_text.as_bytes()));
        let mp = root.join("manifests").join(manifest);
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
        save_manifest(root, &m, manifest)?;
        report(format!("{name} rows and timestamp range: {}", info.trim()));
    }
    Ok(())
}
