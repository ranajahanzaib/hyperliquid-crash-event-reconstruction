# Reservoir source inspection

## Required files

The Hugging Face repository contains both requested configurations and the paths listed in the project brief. The local files were downloaded and inspected against repository revision `6b40203b4363771c26d4b1ecfda7dca92263e3d4`:

- `crash_fills/fills_2025-10-10.parquet` — 17,629,682 inspected account-side rows; 682,374,698 bytes. Observed timestamps range from `2025-10-10 00:00:00.017 UTC` to `2025-10-10 23:59:59.881 UTC`.
- `liquidations/liquidations_2025-10.parquet` — 853,453 inspected monthly liquidation rows across venues; 31,022,816 bytes. Source timestamps range from October 1 to October 31. Processing scopes this file to `dex = 'hyperliquid'` and the UTC event day.

The source card says ordinary trades appear twice, once per counterparty, and `crossed = true` selects one trade representation. It separately says to identify crash-fill liquidations through `is_liquidation = true`. The dedicated monthly liquidation data includes market and backstop rows, so liquidation processing does not filter on `crossed`.

## Published-total reconciliation

In the inspected snapshot, the dedicated Hyperliquid October 10 liquidation rows sum to **$7,164,684,468.10** at `price × size`, consistent with the source card's approximately $7.16B. The inspected day has 394,452 canonical liquidation fills, comprising 341,537 market and 52,915 backstop fills; the crash-fill liquidation flags reconcile to the same row count.

The `crossed = true` rows in this snapshot sum to **$32,710,583,646.22** at `price × size`, which differs from the dataset card's published **$34.8B** daily-total reference. The source card does not specify enough detail to reproduce that daily-total convention from the displayed summary alone. The application reports its reproducible crossed-execution calculation and records this discrepancy; it does not substitute the reference value.

## Source fields used

The published fill schema has 27 columns. The pipeline reads:

| Field                                                         | Purpose                                                                     |
| ------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `coin`, `dex`, `asset_class`                                  | Market and venue scope                                                      |
| `price`, `size`                                               | Execution price, base quantity, and quote notional                          |
| `side`, `direction`                                           | Execution side and position/liquidation context                             |
| `timestamp`                                                   | UTC chronology and bucket assignment                                        |
| `trade_id`, `order_id`, `tx_hash`                             | Execution identity/investigation; transaction hash is not a unique fill key |
| `address`, `crossed`                                          | Account activity and ordinary execution selection                           |
| `is_liquidation`, `liquidation_method`, `liquidation_mark_px` | Special-fill classification and mark-price context                          |
| `realized_pnl`, `fee`, `fee_token`, `start_position`          | Observed account-side values                                                |

Hydromancer's fill schema documents millisecond timestamp precision. Polars reads the Parquet logical type as `Datetime('μs', '+00:00')`, and DuckDB exposes it as `TIMESTAMP WITH TIME ZONE`; inspected values carry millisecond fractions (for example `.017`). The microsecond representation does not imply additional observed precision. Output buckets are UTC aligned.

## Identity and counting rules

- Local representative records confirmed matching trade IDs across account sides, with the crossed taker row marked `true` and the opposing row marked `false`. `trade_id` is the candidate pairing key. The pipeline retains crossed ordinary records and crossed market-liquidation fills, checks for incompatible economics under repeated IDs, and excludes backstop transfers from market executions.
- `tx_hash` is not used for deduplication.
- `account_fills` preserves source rows.
- `liquidation_fills` is sourced from the monthly liquidation configuration, scoped to Hyperliquid and October 10 UTC, retaining market and backstop methods regardless of `crossed`.
- Crash-fill `is_liquidation` rows are separately retained for reconciliation and are not added to canonical liquidation totals.

## Attribution

Dataset: [Hydromancer / hyperliquid-reservoir](https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir). Its Hugging Face dataset page lists CC BY 4.0. Local manifests record source URL, repository revision, retrieval time, byte count, checksum, schema fingerprint, row count, observed time range, and processing status. Raw data and generated databases are excluded from Git.

Published row counts and file sizes are reference metadata. Local processed results are derived from source files and are never hardcoded into the frontend.
