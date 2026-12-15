use duckdb::Connection;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

#[test]
fn replay_aggregates_preserve_observed_counts_and_timestamps() {
    let (data, db) = pipeline_fixture();
    drop(db);
    crash_analytics::analyze(&data.0).unwrap();
    let db = Connection::open(data.0.join("processed/crash.duckdb")).unwrap();
    let participants: i64 = db
        .query_row(
            "SELECT sum(new_participants)::BIGINT FROM replay_participants_1m",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let accounts: i64 = db
        .query_row("SELECT count(*) FROM accounts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(participants, accounts);
    let liquidations: f64 = db
        .query_row(
            "SELECT sum(notional)::DOUBLE FROM replay_liquidations_1m",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let source: f64 = db
        .query_row(
            "SELECT sum(abs(price*size))::DOUBLE FROM liquidation_fills",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!((liquidations - source).abs() < 0.000001);
    let misplaced: i64 = db.query_row(
        "SELECT count(*) FROM replay_execution_tape_1m WHERE timestamp_ms<bucket_ms OR timestamp_ms>=bucket_ms+60000",
        [], |r| r.get(0)
    ).unwrap();
    assert_eq!(misplaced, 0);
    let tape: i64 = db
        .query_row("SELECT count(*) FROM replay_execution_tape_1m", [], |r| {
            r.get(0)
        })
        .unwrap();
    let executions: i64 = db
        .query_row("SELECT count(*) FROM market_executions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tape, executions);
}

struct FixtureData(PathBuf);

impl Drop for FixtureData {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn pipeline_fixture() -> (FixtureData, Connection) {
    let nonce = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "crash-cli-integration-{}-{nonce}",
        std::process::id()
    ));
    let raw = root.join("raw/crash_fills");
    let liquidations = root.join("raw/liquidations");
    fs::create_dir_all(&raw).unwrap();
    fs::create_dir_all(&liquidations).unwrap();

    let fixture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let fills_csv = quote(fixture_dir.join("account_fills.csv").to_str().unwrap());
    let liquidations_csv = quote(fixture_dir.join("liquidations.csv").to_str().unwrap());
    let fills_parquet = quote(raw.join("fills_2025-10-10.parquet").to_str().unwrap());
    let liquidations_parquet = quote(
        liquidations
            .join("liquidations_2025-10.parquet")
            .to_str()
            .unwrap(),
    );
    let fixture_db = Connection::open_in_memory().unwrap();
    fixture_db
        .execute_batch(&format!(
            "COPY (SELECT * FROM read_csv_auto('{fills_csv}', types={{'address':'VARCHAR','tx_hash':'VARCHAR'}})) TO '{fills_parquet}' (FORMAT PARQUET);\
             COPY (SELECT * FROM read_csv_auto('{liquidations_csv}', types={{'address':'VARCHAR'}})) TO '{liquidations_parquet}' (FORMAT PARQUET);"
        ))
        .unwrap();
    drop(fixture_db);

    for command in ["normalize", "reconstruct"] {
        let output = Command::new(env!("CARGO_BIN_EXE_crash-cli"))
            .arg(command)
            .env("CRASH_DATA_DIR", &root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "crash-cli {command} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let database = Connection::open(root.join("processed/crash.duckdb")).unwrap();
    (FixtureData(root), database)
}

#[test]
fn preserves_both_account_sides_and_deduplicates_by_trade_id_not_transaction_hash() {
    let (_data, db) = pipeline_fixture();
    let account_rows: i64 = db
        .query_row("SELECT count(*) FROM account_fills", [], |row| row.get(0))
        .unwrap();
    let execution_rows: i64 = db
        .query_row("SELECT count(*) FROM market_executions", [], |row| {
            row.get(0)
        })
        .unwrap();
    let paired_source_rows: i64 = db
        .query_row(
            "SELECT count(*) FROM account_fills WHERE trade_id=100",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let paired_execution_rows: i64 = db
        .query_row(
            "SELECT count(*) FROM market_executions WHERE trade_id=100",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let shared_hash_executions: i64 = db
        .query_row(
            "SELECT count(*) FROM market_executions WHERE tx_hash='0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(account_rows, 8, "source-side rows must remain intact");
    assert_eq!(
        paired_source_rows, 2,
        "both counterparties must be preserved"
    );
    assert_eq!(paired_execution_rows, 1, "one execution must count once");
    assert_eq!(
        shared_hash_executions, 2,
        "distinct fills in one transaction must remain distinct"
    );
    assert_eq!(
        execution_rows, 6,
        "backstop transfers are not market executions"
    );
}

#[test]
fn retains_market_and_backstop_liquidations_and_surfaces_overlapping_source_rows() {
    let (_data, db) = pipeline_fixture();
    let canonical_rows: i64 = db
        .query_row("SELECT count(*) FROM liquidation_fills", [], |row| {
            row.get(0)
        })
        .unwrap();
    let market_rows: i64 = db
        .query_row(
            "SELECT count(*) FROM liquidation_fills WHERE liquidation_method='market'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let backstop_rows: i64 = db
        .query_row(
            "SELECT count(*) FROM liquidation_fills WHERE liquidation_method='backstop'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let overlap_rows: i64 = db
        .query_row(
            "SELECT count(*) FROM liquidation_fills WHERE trade_id=200",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let flagged_rows: i64 = db
        .query_row("SELECT count(*) FROM crash_fill_liquidations", [], |row| {
            row.get(0)
        })
        .unwrap();
    let unknown_directions: i64 = db
        .query_row(
            "SELECT count(*) FROM liquidation_fills WHERE NOT regexp_matches(direction,'(Long|Short)$')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let backstop_executions: i64 = db
        .query_row(
            "SELECT count(*) FROM market_executions WHERE trade_id=201",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(
        canonical_rows, 3,
        "only in-window Hyperliquid records are canonical"
    );
    assert_eq!(
        market_rows, 2,
        "market liquidations remain in the canonical table"
    );
    assert_eq!(
        backstop_rows, 1,
        "backstop liquidations remain in the canonical table"
    );
    assert_eq!(
        overlap_rows, 1,
        "the overlapping record is not double-counted from crash flags"
    );
    assert_eq!(
        flagged_rows, 2,
        "crash-fill flags remain available for reconciliation"
    );
    assert_eq!(
        unknown_directions, 1,
        "unrecognized liquidation directions remain visible"
    );
    assert_eq!(
        backstop_executions, 0,
        "backstop transfers are excluded from execution candles"
    );
}

#[test]
fn orders_same_timestamp_trades_and_preserves_gaps_and_sparse_markets() {
    let (_data, db) = pipeline_fixture();
    let (open, close, count): (f64, f64, i64) = db
        .query_row(
            "SELECT open,close,trade_count FROM candles_1s WHERE coin='BTC' AND timestamp_ms=?",
            [chrono::DateTime::parse_from_rfc3339("2025-10-10T00:00:00Z")
                .unwrap()
                .timestamp_millis()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let missing_bucket: i64 = db
        .query_row(
            "SELECT count(*) FROM candles_1s WHERE coin='BTC' AND timestamp_ms=?",
            [chrono::DateTime::parse_from_rfc3339("2025-10-10T00:00:01Z")
                .unwrap()
                .timestamp_millis()],
            |row| row.get(0),
        )
        .unwrap();
    let sparse_rows: i64 = db
        .query_row(
            "SELECT count(*) FROM candles_1s WHERE coin='SOL'",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!((open, close, count), (100.0, 101.0, 2));
    assert_eq!(
        missing_bucket, 0,
        "empty candle intervals must not be fabricated"
    );
    assert_eq!(
        sparse_rows, 1,
        "a sparse market keeps only its observed candle"
    );
}

#[test]
fn replay_tail_uses_only_observed_fills_when_data_ends_inside_an_unfinished_candle() {
    let (_data, db) = pipeline_fixture();
    let (timestamp, close, volume, count): (i64, f64, f64, i64) = db
        .query_row(
            "SELECT timestamp_ms,close,quote_volume,trade_count FROM candles_1m WHERE coin='BTC' ORDER BY timestamp_ms DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    let later_buckets: i64 = db
        .query_row(
            "SELECT count(*) FROM candles_1m WHERE coin='BTC' AND timestamp_ms>?",
            [timestamp],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(
        timestamp,
        chrono::DateTime::parse_from_rfc3339("2025-10-10T00:01:00Z")
            .unwrap()
            .timestamp_millis()
    );
    assert_eq!(
        close, 96.0,
        "the close comes from the final observed execution"
    );
    assert!(
        (volume - 9.6).abs() < 1e-9,
        "expected observed notional 9.6, got {volume}"
    );
    assert_eq!(
        count, 1,
        "the unfinished tail bucket contains only observed fills"
    );
    assert_eq!(
        later_buckets, 0,
        "no candles are extended past the final observation"
    );
}
