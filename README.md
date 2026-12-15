# Crash Reconstruction

An offline research application for reconstructing Hyperliquid perpetual market activity on **October 10, 2025**. The project downloads the two required Reservoir Parquet files, validates their schemas and row semantics, derives single-count executions and UTC-aligned candles, and serves the resulting DuckDB data through a read-only Rust API.

![Crash Reconstruction overview](docs/screenshots/overview.png)

## Feature gallery

Captured from the running local application against the prepared October 10, 2025 DuckDB dataset (`17,629,682` account-side records, `8,814,841` canonical executions, `394,452` canonical liquidation fills):

- **Point-in-time crash replay (`/replay`)** — Scrub or play back observed 1-minute BTC-PERP execution candles chronologically in UTC without exposing bars past the cursor:

  ![Crash replay at 21:56 UTC](docs/screenshots/replay.png)

- **Market explorer (`/markets`)** — Execution counts, quote notional proxies, participating accounts, and first-to-last observed returns across all `182` markets:

  ![Market explorer table](docs/screenshots/markets.png)

- **Liquidation analysis (`/liquidations`)** — Five-minute liquidation intensity, long vs. short position side breakdown, cumulative fill notional, market vs. backstop split, and fill-level concentration:

  ![Liquidation analysis](docs/screenshots/liquidations.png)

- **Participant investigation (`/accounts`)** — Pseudonymous account-side turnover, realized PnL, fees, and liquidation fill totals with prefix search:

  ![Participant investigation](docs/screenshots/accounts.png)

- **Dataset & data quality (`/data`)** — Row counts, invariant checks, and published-total reconciliation:

  ![Dataset and data quality](docs/screenshots/data-quality.png)

- **Responsive mobile layout** — Collapsible navigation drawer and mobile-adapted KPI grid:

  ![Crash Reconstruction mobile overview](docs/screenshots/overview-mobile.png)

## What is included

- A resumable Rust source downloader with pinned repository revision, checksums, manifests, and Polars Parquet schema inspection.
- DuckDB normalization that preserves account-side records, deduplicates crossed executions by `trade_id`, and retains canonical market and backstop liquidation fills separately.
- Execution-derived 1s, 5s, 15s, 30s, 1m, 5m, 15m, and 1h OHLCV candles. Missing intervals remain missing; prices are execution prices, not mark prices.
- A versioned, read-only Axum API for overview, market summaries, liquidation fills, participant summaries, and data-quality reconciliation.
- A dark, responsive Next.js research interface with overview, replay, market, liquidation, participant investigation, methodology, and data-quality pages. The replay reveals only bars through its current cursor.
- Rust unit tests and Playwright coverage for navigation, empty states, replay controls, methodology, and mobile navigation.

## Dataset and attribution

The app uses only the required files from [Hydromancer / hyperliquid-reservoir](https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir):

- `crash_fills/fills_2025-10-10.parquet`
- `liquidations/liquidations_2025-10.parquet`

The dataset page lists CC BY 4.0. Source field findings, counting rules, observed coverage, and the published-total reconciliation are documented in [dataset-schema.md](docs/dataset-schema.md). Raw files and generated databases are excluded from Git.

The upstream historical dataset remains subject to its own CC BY 4.0 terms; the software license does not replace or relicense that data.

## Requirements

- Rust stable
- Node.js 20+ and pnpm
- About 10 GB working space for the downloaded Parquet, local DuckDB, materialized Parquet, and build outputs

## Prepare and run

```bash
make setup
make data
make dev
```

The web app uses port 3000 and the API uses port 8080. The API binds to loopback by default; set `CRASH_API_BIND` only when another host or container must reach it. Set `CRASH_DATA_DIR` to move the local `data` directory. `make data` fetches only the two required source files and prepares all derived tables.

Individual pipeline stages are available:

```bash
cargo run --release -p crash-cli -- inspect
cargo run --release -p crash-cli -- download
cargo run --release -p crash-cli -- normalize
cargo run --release -p crash-cli -- reconstruct
cargo run --release -p crash-cli -- analyze
cargo run --release -p crash-cli -- aggregate
cargo run --release -p crash-cli -- validate
cargo run --release -p crash-cli -- benchmark
```

`aggregate` runs `analyze` before exporting the canonical analytical tables and derived Parquet datasets under `data/aggregates/`, including market/account summaries, liquidation time series, event phases and annotations, validation metrics, and source manifests. Set `CRASH_ANALYTICS_INTERVALS` to an increasing subset of `1s,5s,15s,30s,1m,5m,15m,1h` (default `5m,15m,1h`) to configure volatility comparisons. Set `CRASH_ROLLING_WINDOWS_MINUTES` to comma-separated, increasing multiples of five between 5 and 1,440 (default `15,60`) to configure rolling return windows. Set `CRASH_TRADE_SIZE_BUCKETS` to comma-separated, increasing positive quote-notional upper bounds (default `100,1000,10000,100000,1000000`) to configure trade-size histograms. See [analytical methodology](docs/methodology.md) for table definitions and inclusion rules.

The event detector exports signals, phases, annotations and configuration during aggregation. Query `/api/v1/analysis/event-detection` for retrospective results or use `mode=point-in-time&as_of_ms=...` for completed observations only. Set `CRASH_EVENT_DETECTION_CONFIG` to a JSON object to override pipeline thresholds.

## Development checks

```bash
make test
make lint
make build
make benchmark
```

Playwright uses a separate standalone server and an unavailable API port so no-data states are deterministic. To run it locally, install Chromium with `pnpm --filter web exec playwright install chromium`, then use `pnpm --filter web test:e2e`.

## Docker

Build the API and frontend using Docker Compose:

```bash
make data
docker compose up --build
```

The API mounts the prepared `data` directory read-only. The app listens on 3000 and the API on 8080; both host ports are bound to `127.0.0.1` by default.

## Architecture

```text
Hugging Face Parquet
        │
        ▼
Rust CLI ── Polars schema inspection ── DuckDB normalization and aggregation
                                               │
                                               ▼
                                      Axum read-only API
                                               │
                                               ▼
                                   Next.js research interface
```

See [architecture](docs/architecture.md), [API](docs/api.md), [methodology](docs/methodology.md), and [limitations](docs/limitations.md).

## Project policies

See [contribution guidance](CONTRIBUTING.md), the [Code of Conduct](CODE_OF_CONDUCT.md), and the [security reporting policy](.github/SECURITY.md).

## Measured query timings

`make benchmark` runs a small set of local queries against the prepared database and writes machine-readable output to `data/quality/benchmark.json`. The measured run and its limitations are recorded in [benchmark-results.md](docs/benchmark-results.md). Each query is timed once, with cache state uncontrolled; these timings are a reproducibility aid, not a comparative performance claim.

## Reproducibility

The downloader pins a Hugging Face repository revision and records the source URL, retrieval time, file size, SHA-256, schema fingerprint, row count, observed timestamp range, and processing status in local manifests. The generated database and aggregate Parquet can be deleted and rebuilt by rerunning `make data`.

## License & Custom Work

[![Hire me](https://img.shields.io/badge/Open%20to%20work-work%40withrana.com-brightgreen)](mailto:work@withrana.com) [![LinkedIn](https://img.shields.io/badge/LinkedIn-workwithrana-0A66C2?style=flat&logo=linkedin&logoColor=white)](https://www.linkedin.com/in/workwithrana)
[![Upwork](https://img.shields.io/badge/Upwork-Hire%20Me-14A800?style=flat&logo=upwork&logoColor=white)](https://www.upwork.com/freelancers/~01bbcf6edb91a8df5f)
[![Contra](https://img.shields.io/badge/Contra-Hire%20Me-000000?style=flat)](https://contra.com/ranajahanzaib/)

**License:** MIT, see [LICENSE](LICENSE). Free for personal, academic, and commercial use.

**Author:** Rana Jahanzaib

**Need this built for your stack?** Email me what you're working on: work@withrana.com
