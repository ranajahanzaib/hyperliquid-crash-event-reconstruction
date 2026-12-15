# Architecture

## Workspace boundaries

| Crate | Responsibility |
| --- | --- |
| `crash-domain` | Shared domain types, calculations, and source manifest format |
| `crash-ingestion` | Source downloads, Parquet inspection, and manifest updates |
| `crash-normalization` | Canonical account fills, executions, and liquidations |
| `crash-reconstruction` | Observed execution candles at supported intervals |
| `crash-analytics` | Analytical tables, quality reports, market series, and statistics |
| `crash-event-detection` | Causal detection and its optional DuckDB adapter |
| `crash-storage` | Database connections, manifests, and Parquet exports |
| `crash-cli` | Command parsing, progress display, and pipeline orchestration |

The API uses the shared storage connection, market-series analytics, and event detector. The libraries accept a data root or database connection from their caller. The CLI resolves the configured data root and displays progress.

## Data flow

The `crash-ingestion` crate downloads only the crash-day fill file and October liquidation file from the pinned Reservoir revision. Partial downloads are retained for resume; finished files are hashed and never rewritten. `inspect` uses Polars lazy Parquet schema inspection and DuckDB row queries to record source coverage and a schema fingerprint.

The normalization crate stores account-side fills as-is, derives single-count crossed executions, identifies conflicting `trade_id` payloads, and keeps crash-file liquidation flags for reconciliation. Canonical liquidation rows come from the separate monthly source, filtered to Hyperliquid and October 10 UTC. Backstop rows remain in the liquidation table but are not treated as market executions.

DuckDB stores the local analytical tables. The reconstruction crate builds interval candles and the analytics crate materializes quantitative metrics for market statistics, 5-minute drawdowns, returns, aggressor flow and CVD, rolling and realized volatility, recovery milestones, observed-interval trading activity, execution-size distributions/ECDFs, and raw-side notional breakdowns. It also builds the canonical `markets`, `accounts`, `market_metrics`, `liquidation_metrics`, `account_metrics`, `trade_size_histograms`, `event_phases`, `event_annotations`, `data_quality_reports`, and `dataset_manifests` tables. Hyperliquid's crossed execution row identifies the taker, with `B` for buy and `A` for sell; unknown side labels remain separately classified. The pipeline exports queryable ZSTD Parquet files under `data/aggregates`. Validation writes TSV and JSON reports under `data/quality`. These generated files are ignored by Git.

The shared `crash-event-detection` crate computes causal signals and retrospective landmarks from completed five-minute observations. Its DuckDB adapter is used by the CLI and API, so both paths use the same input tables and detection rules. Aggregation stores the detector configuration, signals, phases, and provenance annotations; the API can recompute them with a point-in-time cutoff.

```text
Reservoir Parquet ──> crash-cli ──> local DuckDB ──> Axum API ──> Next.js App Router
                         │                │
                         └── Parquet ─────┴──> manifests and quality reports
```

## API and runtime

The API opens the database in DuckDB read-only mode and bounds simultaneous analytical requests with a semaphore. The frontend reads the API at request time; when the API or prepared database is unavailable, pages show an explicit empty state instead of substituting sample metrics. `CRASH_DATA_DIR` selects the local data root, and `CRASH_API_URL` selects the API origin for the web server.

## Time and price basis

Source times are UTC instants. Integer epoch milliseconds define UTC candle boundaries. API event timestamps are serialized in UTC. All reconstructed prices are executions from the fill source. There is no October 10 historical order-book or mark-price source in this pipeline.

## Operational boundaries

The project does not introduce an external database server, message broker, hosted analytics service, authentication, or trading actions. Raw source files and the generated local DuckDB/Parquet outputs are not checked into the repository. Docker Compose serves a read-only API over a mounted prepared data directory.
