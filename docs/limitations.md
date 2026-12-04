# Data coverage and limitations

- The reconstruction covers Hyperliquid perpetual executions during 2025-10-10 UTC, with an inclusive start and exclusive 2025-10-11 end.
- Candle prices are observed execution prices, not mark-price or oracle-price candles.
- The required crash configuration has no historical order book. No depth series is inferred from executions.
- Execution notional and arrival intensity are observed activity measures, not order-book liquidity measurements.
- A liquidation can span multiple fills. Fill counts are not unique event counts.
- The source does not provide continuous account balances or complete leverage and exposure histories.
- Public addresses are treated as participant identifiers. No identity or intent is inferred.
- Synchronized market movement and correlation do not establish contagion or causality.
- October 11 liquidation rows may be present in the monthly file, but execution price coverage ends at the event-day boundary. Out-of-window liquidations are excluded from event totals and must not be plotted against fabricated prices.
- The dataset snapshot and license can change; local manifests pin the retrieved revision and checksum.
