# Analytical methodology

## Source representations

`account_fills` preserves each account-side row. Its turnover is participant-side activity, not deduplicated market volume.

`market_executions` retains crossed ordinary trades and crossed market-liquidation fills, one record per `trade_id`. Market liquidations are exchange executions and belong in observed candles and execution notional. Backstop liquidations are position transfers rather than order-book trades; they remain in the canonical liquidation table but are excluded from market-execution candles. Transaction hashes are not execution keys. Identifier collisions must be surfaced as a data-quality condition.

`liquidation_fills` is the canonical liquidation view from the monthly configuration, scoped to Hyperliquid and the UTC event window. It deliberately retains backstop rows even when `crossed = false`. A row is a liquidation fill, not necessarily a unique liquidation event. Crash-fill liquidation flags are kept separately for reconciliation.

## Candles

Candles derive from single-count market executions, including market liquidation fills, and exclude backstop transfers. UTC-aligned buckets use stable timestamp and trade identifier ordering. Open and close are the first and last observed execution prices; high and low are observed extrema. Base volume is summed size, quote notional is `price × size`, VWAP is quote notional divided by base volume, and trade count is the canonical execution row count. Empty intervals remain absent. No interpolation or carry-forward is used. Execution prices are not mark prices.

One-second candles are built from executions; one-minute bars roll from those observed second bars. Other supported intervals are grouped directly from execution timestamps into UTC-aligned buckets, using first open, maximum high, minimum low, last close and summed volumes/counts. They never interpolate empty intervals.

## Quantitative measures

- Return: close-to-close percentage and log return on observed bars only.
- Drawdown: observed price divided by the running maximum observed price, minus one.
- Realized volatility: square root of summed squared observed log returns for a stated window; no annualization by default.
- Recovery: percentage of the decline from a specified pre-event reference to the observed low that has subsequently been retraced. Unreached milestones remain not reached, not zero.
- Liquidation notional: sum of absolute `price × size` per liquidation fill, grouped by method, market, and UTC time bucket.
- On Hyperliquid fill rows, `crossed = true` identifies the taker side; `B` denotes buy and `A` denotes sell, following the [Hyperliquid fill schema](https://hyperliquid.gitbook.io/Hyperliquid-docs/for-developers/api/info-endpoint). The normalized market execution table retains one crossed row per trade, so its side can be used for aggressor flow without counting both counterparties.

The analytics pipeline emits sparse observed-interval activity tables: missing seconds and minutes remain absent rather than being filled. Five-minute log returns are computed only across adjacent candles exactly 300,000 ms apart. Rolling standard deviation, mean absolute return, and realized volatility are emitted only when the configured window contains its full number of valid returns. Volatility is non-annualized. Recovery thresholds are measured from the first observed five-minute close to the observed event low, require a later close to reach each level, and remain null if unreached or the observed low does not fall below the reference close. Trade-size histogram bounds and rolling return windows are configurable through `CRASH_TRADE_SIZE_BUCKETS` and `CRASH_ROLLING_WINDOWS_MINUTES`.

`market_execution_raw_side_flow` preserves the source side value and notional by market. `market_aggressor_flow_5m` reports buy- and sell-initiated base volume and quote notional in sparse UTC five-minute buckets; unknown side labels are retained in unclassified totals. `market_cvd_5m` cumulatively sums signed buy-minus-sell volume from the start of each market's observed window, in both base units and quote-notional proxy. Market liquidation executions are included because they are crossed market executions. `market_trade_size_ecdf` groups equal notionals and reports their cumulative execution fraction; `market_trade_size_log_histogram` uses base-10 notional bins and assigns zero-notional records their own bucket.

## Canonical materialized tables

`markets` lists identifiers observed in account fills and canonical executions, with source-row counts, participant counts, and execution coverage bounds. It does not add exchange metadata that is absent from the source. `accounts` summarizes observed account-side rows, distinct markets, and first/last observed times. `account_metrics` adds account-side turnover, source-reported realized PnL and fees, fill-notional distribution statistics, and canonical liquidation fill totals; account-side turnover counts both counterparties and is not unique market volume.

`liquidation_metrics` contains sparse per-market five-minute liquidation-fill counts, absolute notional, long/short/unknown position-side and market/backstop/unknown method breakdowns, largest fill, and cumulative notional. Fills are not represented as unique liquidation events. `trade_size_histograms` exports the configured quote-notional histogram derived from deduplicated market executions. `event_phases` materializes the same retrospective BTC phase boundaries exposed by the API: first observed candle to the running high preceding the deepest drawdown, the trough candle, and the remaining observed window. `event_annotations` records each observed five-minute market liquidation bucket with its fill count, notional, and descriptive provenance; it makes no causal claim.

`data_quality_reports` stores the validation metric/value pairs, marks zero-required checks as `pass` or `warning`, and labels other values as `measured`. `dataset_manifests` mirrors available JSON source manifests, including their file names, pinned revision, digest, coverage metadata, and processing status. Both are materialized in DuckDB; aggregation exports them with the other tables as ZSTD Parquet.

## Event detection and replay

Retrospective event phases may be computed from observed returns, volume, and liquidation intensity. They are outputs of an explicit algorithm, not verified causal explanations. A point-in-time replay must recompute aggregates from observations at or before the replay timestamp; future trades, finalized candle extrema, and full-event statistics are excluded.

## Scope caveats

This covers one exchange's perpetual fills for one day. It does not include resting orders or historical order-book depth, continuous mark-price history, continuous account balances, complete historical leverage, unobserved orders, or verified causal attribution. Per-fill realized PnL and fees are observed records, not complete account profitability.
