# Read-only API

The replay workspace advances on completed one-minute boundaries. Its client buffers aligned five-minute chunks and filters every panel to the shared clock. Jump targets use retrospective information and are labeled as such. The execution tape retains the latest 30 executions per minute. Participant increments count addresses by their first observed account fill. Run `crash-cli analyze` after upgrading a prepared database to materialize the replay tables.

The Axum service listens on port 8080 by default. All routes are under `/api/v1`. Responses are JSON; timestamps are UTC, execution notionals are quote-asset proxies, and liquidation rows refer to fills.

## API contracts

The machine-readable OpenAPI 3.1 document is available at `/api/v1/openapi.json`. The interactive endpoint explorer is at `/api/v1/docs`. Analytical JSON responses include `units`, `coverage`, and `provenance`. Coverage describes the requested or default event window unless a route provides more specific coverage. Observations can be sparse within that window.

For paginated routes, pass the returned `nextCursor` as `cursor` on the next request while keeping the other filters and sort order unchanged. A cursor cannot be combined with a nonzero offset. The page size can change between requests. A null `nextCursor` indicates the end of the result. Cursors are opaque and should not be modified. The trade, liquidation, market candle, account, account activity execution history, and replay routes support cursors. Arrow replay responses expose the cursor in `x-replay-next-cursor`.

Requests with both `from_ms` and `to_ms` must use an increasing window of at most 24 hours. Replay chunks have a five-minute maximum. Errors include `error`, `code`, `status`, and `message`. Invalid cursors return HTTP 400, and interrupted queries return HTTP 504.

The service supports gzip when requested with `Accept-Encoding: gzip`. Set `CRASH_API_CORS_ORIGINS` to a comma-separated list of allowed origins, or `*` for the default permissive policy. Set `CRASH_API_QUERY_TIMEOUT_SECS` to a value from 1 to 300 to control the query deadline. The default is 60 seconds. The server drains requests on interrupt or termination signals. Database connections are opened read-only.

Request traces are emitted at information level. Set `RUST_LOG` to customize logging.

| Method and path                               | Response                                                                                                       |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/health`                          | Process health                                                                                                 |
| `GET /api/v1/metadata`                        | Event window and price-basis metadata                                                                          |
| `GET /api/v1/coverage`                         | Local source and reconstructed-candle row counts and observed timestamp ranges |
| `GET /api/v1/events`                           | BTC event summary derived from the deepest observed running-high drawdown |
| `GET /api/v1/events/phases`                    | Materialized retrospective detector phases and configuration |
| `GET /api/v1/events/annotations?from_ms=...&to_ms=...` | Observed liquidation buckets and detector annotations, with optional market and time filters |
| `GET /api/v1/overview`                        | Derived execution/liquidation summaries and observed BTC one-minute bars                                       |
| `GET /api/v1/overview/dashboard`              | Event overview KPIs, five-minute price and activity series, rankings, phases, drawdowns, executions, and recovery |
| `GET /api/v1/overview/series?market=BTC`      | Five-minute observed close, volume, and 15-minute realized volatility for a selected market |
| `GET /api/v1/markets?limit=182&sort=volume`   | Market summaries, five-minute price sparkline, liquidation totals, capped to 500; `sort=drawdown` orders by return |
| `GET /api/v1/markets/{market}`                | Per-market observed execution and liquidation totals, optionally restricted to a UTC time window |
| `GET /api/v1/markets/{market}/candles?interval=1m&from_ms=...&to_ms=...&limit=500&offset=0` | Reconstructed OHLCV bars at `1s`, `5s`, `15s`, `30s`, `1m`, `5m`, `15m`, or `1h` |
| `GET /api/v1/markets/{market}/investigation` | Five-minute research series, volatility, flow, liquidation balance, recovery, size distribution, rankings, and event markers |
| `GET /api/v1/markets/{market}/metrics`         | Execution and liquidation counts, notional, volume, side breakdowns, and participants for a UTC time window |
| `GET /api/v1/markets/{market}/trades`          | Chronological market executions with optional time, raw-side, notional, and pagination filters |
| `GET /api/v1/markets/{market}/liquidations`    | Market liquidation fills with optional time, position-side, method, notional, and pagination filters |
| `GET /api/v1/replay/manifest`                   | Available replay streams, observed coverage, event window, formats, and chunk/page limits |
| `GET /api/v1/replay/workspace/manifest` | Workspace clock bounds, markets, and retrospective jump targets |
| `GET /api/v1/replay/workspace/chunk?from_ms=...` | Aligned five-minute chunk of minute candles, liquidation totals, new participants, and recent executions |
| `GET /api/v1/replay/chunk?stream=executions&from_ms=...&to_ms=...&format=json` | Bounded execution or liquidation records in JSON or Arrow IPC |
| `GET /api/v1/analysis/correlation?interval=5m&method=pearson` | Cross-market matching-return correlation matrix |
| `GET /api/v1/analysis/lead-lag?market=BTC&other_market=ETH` | Lagged correlation estimates between two markets |
| `GET /api/v1/analysis/drawdown`                 | Running-high drawdown profiles from observed five-minute candles |
| `GET /api/v1/analysis/recovery`                 | 25%, 50%, 75%, and full recovery milestones, including unreached levels |
| `GET /api/v1/analysis/synchronization`           | Markets whose interval returns cross a selected decline threshold |
| `GET /api/v1/analysis/event-detection`           | Detector signals, phases, annotations, thresholds, and methodology |
| `GET /api/v1/research/findings`                  | Computed event observations with calculation methods |
| `GET /api/v1/data/manifests`                     | Available local source manifests |
| `GET /api/v1/accounts?limit=50&offset=0&prefix=0xabc&sort=turnover&order=desc` | Sorted participant summaries with bounded pagination and optional address prefix |
| `GET /api/v1/trades?limit=100&offset=0`      | Chronological canonical market executions with quote-notional proxy and raw source side                       |
| `GET /api/v1/trades/distribution`            | Execution notional buckets and p50/p90/p99 percentiles                                                        |
| `GET /api/v1/trades/flow`                    | Sparse five-minute execution counts and notional by raw source-side label                                      |
| `GET /api/v1/trades/large?threshold_mode=fixed&threshold_value=1000000` | Executions above a configurable notional threshold                                                |
| `GET /api/v1/liquidations?limit=100`          | Largest canonical liquidation fills, capped to 500                                                             |
| `GET /api/v1/liquidations/summary`            | Event totals, long/short position-side notional, method breakdown, and top market/account concentration        |
| `GET /api/v1/liquidations/timeline`           | Sparse five-minute UTC liquidation buckets with long/short notional, fill counts, and cumulative notional      |
| `GET /api/v1/liquidations/heatmap`             | Five-minute notional by market for the 20 highest-notional markets in the selected records                    |
| `GET /api/v1/liquidations/impact`              | Five-minute liquidation notional and observed execution price change for the same market buckets              |
| `GET /api/v1/data/quality`                    | Runtime source and validation counts                                                                           |

Analytical routes return `503` with an explanation until local DuckDB tables exist. Invalid account prefixes return `400`. Account-side turnover includes both counterparties to market executions and is not unique market volume. `CRASH_DATA_DIR` selects the directory containing `processed/crash.duckdb`. The API is read-only and limits concurrent analytical requests.

The per-market routes accept inclusive `from_ms` and exclusive `to_ms` UTC epoch-millisecond bounds. Candle requests default to `interval=1m`, accept the intervals listed above, and support `limit` (maximum 500) and `offset` (maximum 100,000). Per-market trade requests accept `side` as the exact raw source label and `min_notional`/`max_notional`; liquidation requests accept `side=long|short|unknown`, `method=market|backstop|unknown`, and notional bounds. All returned prices come from observed executions; candles are not mark-price observations. The raw trade API preserves and filters the source side label, while the analytical pipeline uses the documented crossed-row side semantics for its aggressor-flow tables.

Replay chunks require `stream=executions|liquidations`, `from_ms`, and `to_ms`, with an inclusive start and exclusive end no more than 300,000 ms apart. Optional `market` filters a single market; `format=json|arrow` defaults to JSON. Pages default to 5,000 rows and are capped at 10,000, with `offset` capped at 1,000,000. JSON includes `hasMore` and `nextOffset`; Arrow uses the `application/vnd.apache.arrow.stream` content type and returns pagination, coverage, units, and provenance in `X-Replay-*` headers, which the API exposes to browser clients through CORS. The Arrow schema contains timestamp, market, trade ID, account, raw side, position direction, liquidation method, price, size, and quote-notional proxy fields. Both formats describe canonical observed fills and do not provide order-book history.

Analysis routes default to the configured 24-hour UTC event window and accept inclusive `from_ms` and exclusive `to_ms` bounds up to 24 hours. Correlation and lead-lag accept `interval=5m|15m|30m|1h` and `method=pearson|spearman`; correlation accepts up to 25 comma-separated markets, while lead-lag requires `market` and `other_market`. Estimates require at least 20 paired returns. Lead-lag `max_lag` is capped at 12 intervals. Synchronization accepts `threshold_pct` from -100 to 0 and defaults to -5. Drawdown and recovery optionally accept one `market` and cap returned markets with `limit` (maximum 500). Event annotations accept the same UTC window, optional market, and `limit` (maximum 500). Event phases and research findings are retrospective descriptions of observed records, not causal classifications. Correlation and synchronization are descriptive associations and do not establish transmission.

`/analysis/event-detection` accepts `mode=retrospective|point-in-time`, `from_ms`, `to_ms`, and `market` (default `BTC`). Point-in-time mode requires `from_ms < as_of_ms <= to_ms`; only completed five-minute buckets are read. Retrospective mode uses the requested window and rejects `as_of_ms`. Bounds must fall inside the event day. History starts at `from_ms`, so allow enough warmup for robust scores. The response includes signals, phase intervals, annotations, effective config, and methodology. Retrospective landmark availability is the window cutoff; use point-in-time mode for replay.

Optional detector parameters are `lookback`, `min_history`, `return_z`, `volume_z`, `liquidation_z`, `sync_drawdown_pct`, `sync_fraction`, `change_point_threshold`, `change_point_drift`, `sell_share`, `sell_share_change`, `stabilization_bars`, `stabilization_return`, and `recovery_fraction`. Invalid thresholds return `400`. The `/events/phases` and `/events/annotations` routes expose materialized retrospective results; annotation `availableAtMs` distinguishes observations from retrospective landmarks.

Liquidation list, summary, timeline, distribution, market-breakdown, heatmap, and impact routes accept shared filters: `market`, inclusive UTC `from_ms`, exclusive UTC `to_ms`, `side=long|short|unknown`, `method=market|backstop|unknown`, `min_notional`, `max_notional`, and a full `account` address. The list route also accepts `limit` (maximum 500). The summary and charts reflect the filtered selection. Impact price change is the first-to-last market execution return within each observed five-minute bucket; it is descriptive and does not infer causality.

Trade routes accept `market`, inclusive UTC `from_ms`, exclusive UTC `to_ms`, an exact raw `side` label, and `min_notional`/`max_notional` filters. `/trades` and `/trades/large` support `limit` (maximum 500) and `offset` (maximum 100,000). `/trades/large` requires `threshold_mode` and `threshold_value`: `fixed` uses an absolute quote-notional proxy; `market_percentile` selects that percentile separately within each market; `global_percentile` selects it across the filtered executions; and `median_multiple` multiplies the filtered median. Percentile values are 0–100; the median multiplier must be greater than zero. Raw `side` values remain unchanged in API responses; the analytical pipeline interprets the crossed execution side as the aggressor direction.

The account list accepts `limit` (maximum 500), `offset` (maximum 100,000), and sort keys `address`, `fillRows`, `markets`, `turnover`, `realizedPnl`, `fees`, `liquidationFills`, or `liquidationNotional`, with `order=asc|desc`. Account activity includes source-row trade-size distribution and up to 500 chronological position-direction transitions; those fields describe account-side records and do not imply unique market trades or account intent.

Position-side liquidation totals use the dataset's `direction` suffix. Unknown sides remain unclassified. Market and account concentration are descriptive of observed fill notional; the API does not infer event causality or group fills into unique liquidation events. The five-minute timeline omits empty intervals rather than interpolating them.

The overview dashboard initially returns up to eight market price series, prioritizing BTC, ETH, SOL, and HYPE before markets ranked by execution notional. Other markets load on selection through the series route. Up to eight markets can be displayed at once. Volatility is the 15-minute realized log-return measure. Drawdown heatmap rows cover the twelve markets with the deepest observed drawdowns. Coverage timestamps identify the first and last observed five-minute buckets.
