# Local query timings

Measured on **2026-12-04 12:05 UTC** with the prepared October 10 source revision `6b40203b4363771c26d4b1ecfda7dca92263e3d4`, on `macOS aarch64`. The DuckDB file was 5,728,645,120 bytes. Each query was run once; cache state and machine model were not controlled, so these timings are local observations rather than comparative performance claims.

| Query                                   |   Elapsed | Result                                                                              |
| --------------------------------------- | --------: | ----------------------------------------------------------------------------------- |
| Account-side fill count                 | 72.307 ms | 17,629,682 rows                                                                     |
| One-minute candle scan and notional sum | 25.688 ms | 225,926 candles across markets; $32,710,583,646.22 quote-notional proxy             |
| Liquidation method aggregation          | 70.736 ms | 52,915 backstop fills ($4,359,503,155.09); 341,537 market fills ($2,805,181,313.01) |

Reproduce with `make benchmark`. The exact elapsed values and query output are written to the ignored local file `data/quality/benchmark.json`.
