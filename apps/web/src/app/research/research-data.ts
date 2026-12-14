export type MarketPoint = { timestampMs: number; close: number; high: number; low: number };
export type Market = { market: string; quoteNotional: number; trades: number; liquidationNotional: number; sparkline: MarketPoint[] };
export type FindingVisual =
  | { kind: "line"; values: number[]; label: string }
  | { kind: "bars"; items: { label: string; value: number }[]; format: "money" | "percent" }
  | { kind: "split"; leftLabel: string; leftValue: number; rightLabel: string; rightValue: number }
  | { kind: "scatter"; points: { x: number; y: number }[]; xLabel: string; yLabel: string }
  | { kind: "progress"; fraction: number }
  | { kind: "empty" };
export type Finding = {
  id: string;
  title: string;
  statistic: string;
  window: string;
  sampleSize: string;
  source: string;
  methodology: string;
  methodologyHref: string;
  caveat: string;
  visual: FindingVisual;
};

type Metadata = { window?: { start?: string; end?: string; endExclusive?: boolean } } | null;
type LiquidationSummary = { fills?: number; longNotional?: number | null; shortNotional?: number | null; topMarkets?: { market: string; fills: number; notional: number }[] } | null;
type Timeline = { data?: { timestampMs: number; notional: number; fills: number }[] } | null;
type Distribution = { summary?: { trades: number; notional: number | null }; buckets?: { bucket: string; trades: number; tradeShare: number }[] } | null;

const finite = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const money = (value: number) => `$${Math.abs(value).toLocaleString("en-US", { maximumFractionDigits: 0 })}`;
const percent = (value: number) => `${value.toFixed(2)}%`;
const timestamp = (value: number) => new Date(value).toISOString().replace("T", " ").slice(0, 16) + " UTC";
const unavailable = "Not available in the prepared data";

function configuredWindow(metadata: Metadata) {
  const start = metadata?.window?.start;
  const end = metadata?.window?.end;
  if (!start || !end) return "Configured event window unavailable";
  return `${start.slice(0, 16).replace("T", " ")} to ${end.slice(0, 16).replace("T", " ")} UTC (end exclusive)`;
}

function strongestPair(markets: Market[]) {
  let strongest: { left: Market; right: Market; correlation: number; times: number[]; leftReturns: Map<number, number>; rightReturns: Map<number, number> } | null = null;
  const candidates = markets.filter((market) => market.sparkline?.length > 1 && finite(market.quoteNotional))
    .sort((a, b) => b.quoteNotional - a.quoteNotional || a.market.localeCompare(b.market)).slice(0, 500);
  const returnSeries = candidates.map((market) => {
    const bars = [...market.sparkline].sort((a, b) => a.timestampMs - b.timestampMs);
    const values = new Map<number, number>();
    for (let index = 1; index < bars.length; index++) {
      const prior = bars[index - 1];
      const current = bars[index];
      if (current.timestampMs - prior.timestampMs === 300_000 && prior.close > 0 && current.close > 0) {
        values.set(current.timestampMs, (current.close / prior.close - 1) * 100);
      }
    }
    return { market, values };
  }).filter((series) => series.values.size >= 3);

  for (let i = 0; i < returnSeries.length; i++) {
    const left = returnSeries[i];
    for (let j = i + 1; j < returnSeries.length; j++) {
      const right = returnSeries[j];
      let count = 0;
      let sumX = 0;
      let sumY = 0;
      let sumXX = 0;
      let sumYY = 0;
      let sumXY = 0;
      const times: number[] = [];
      for (const [time, x] of left.values) {
        const y = right.values.get(time);
        if (y === undefined) continue;
        count++;
        sumX += x;
        sumY += y;
        sumXX += x * x;
        sumYY += y * y;
        sumXY += x * y;
        times.push(time);
      }
      if (count < 3) continue;
      const covariance = count * sumXY - sumX * sumY;
      const varianceX = count * sumXX - sumX * sumX;
      const varianceY = count * sumYY - sumY * sumY;
      const denominator = Math.sqrt(varianceX * varianceY);
      if (!denominator) continue;
      const correlation = covariance / denominator;
      if (!strongest || correlation > strongest.correlation) {
        strongest = { left: left.market, right: right.market, correlation, times, leftReturns: left.values, rightReturns: right.values };
      }
    }
  }
  if (!strongest) return null;
  const winner = strongest;
  return {
    left: winner.left,
    right: winner.right,
    correlation: winner.correlation,
    start: winner.times[0] - 300_000,
    end: winner.times.at(-1)!,
    pairs: winner.times.map((time) => ({ x: winner.leftReturns.get(time)!, y: winner.rightReturns.get(time)! })),
  };
}

function drawdown(markets: Market[]) {
  let deepest: { market: Market; drawdown: number; time: number; values: number[] } | null = null;
  for (const market of [...markets].sort((a, b) => a.market.localeCompare(b.market))) {
    let runningHigh = 0;
    const values: number[] = [];
    for (const point of market.sparkline ?? []) {
      if (!finite(point.high) || !finite(point.low) || point.high <= 0 || point.low <= 0) continue;
      runningHigh = Math.max(runningHigh, point.high);
      const value = (point.low / runningHigh - 1) * 100;
      values.push(value);
      if (!deepest || value < deepest.drawdown) deepest = { market, drawdown: value, time: point.timestampMs, values: [...values] };
    }
  }
  return deepest;
}

function fastestRecovery(markets: Market[]) {
  let fastest: { market: Market; minutes: number; bars: number; progress: number[]; lowTime: number; recoveryTime: number } | null = null;
  for (const market of [...markets].sort((a, b) => a.market.localeCompare(b.market))) {
    const bars = (market.sparkline ?? []).filter((bar) => finite(bar.close) && finite(bar.low) && bar.close > 0 && bar.low > 0).sort((a, b) => a.timestampMs - b.timestampMs);
    if (bars.length < 2) continue;
    const reference = bars[0].close;
    let lowIndex = 0;
    for (let i = 1; i < bars.length; i++) if (bars[i].low < bars[lowIndex].low) lowIndex = i;
    const low = bars[lowIndex].low;
    if (reference <= low) continue;
    const halfway = low + (reference - low) * 0.5;
    const recoveryIndex = bars.findIndex((bar, index) => index > lowIndex && bar.close >= halfway);
    if (recoveryIndex < 0) continue;
    const minutes = (bars[recoveryIndex].timestampMs - bars[lowIndex].timestampMs) / 60_000;
    if (!fastest || minutes < fastest.minutes) {
      const progress = bars.slice(lowIndex, recoveryIndex + 1).map((bar) => (bar.close - low) / (reference - low));
      fastest = { market, minutes, bars: recoveryIndex - lowIndex + 1, progress, lowTime: bars[lowIndex].timestampMs, recoveryTime: bars[recoveryIndex].timestampMs };
    }
  }
  return fastest;
}

export function buildFindings(input: {
  metadata: Metadata;
  markets: Market[] | null;
  liquidationSummary: LiquidationSummary;
  liquidationTimeline: Timeline;
  tradeDistribution: Distribution;
}): Finding[] {
  const markets = input.markets ?? [];
  const eventWindow = configuredWindow(input.metadata);
  const worst = drawdown(markets);
  const peakInterval = [...(input.liquidationTimeline?.data ?? [])].sort((a, b) => b.notional - a.notional || a.timestampMs - b.timestampMs)[0];
  const topMarkets = [...(input.liquidationSummary?.topMarkets ?? [])].sort((a, b) => b.notional - a.notional || a.market.localeCompare(b.market)).slice(0, 6);
  const topMarket = topMarkets[0];
  const topIntervals = [...(input.liquidationTimeline?.data ?? [])].sort((a, b) => b.notional - a.notional || a.timestampMs - b.timestampMs).slice(0, 8)
    .sort((a, b) => a.timestampMs - b.timestampMs);
  const synchronization = strongestPair(markets);
  const sizeBuckets = input.tradeDistribution?.buckets ?? [];
  const long = input.liquidationSummary?.longNotional ?? null;
  const short = input.liquidationSummary?.shortNotional ?? null;
  const totalSide = (long ?? 0) + (short ?? 0);
  const recovery = fastestRecovery(markets);

  return [
    {
      id: "drawdown", title: "Deepest observed drawdown",
      statistic: worst ? `${percent(worst.drawdown)} · ${worst.market.market}` : unavailable,
      window: worst && worst.market.sparkline.length ? `${timestamp(worst.market.sparkline[0].timestampMs)} to ${timestamp(worst.time)}` : eventWindow,
      sampleSize: worst ? `${worst.market.sparkline.length.toLocaleString()} five-minute candles · ${worst.market.market}` : "No market candle sample available",
      source: "market_executions.parquet → candles_5m",
      methodology: "Observed low / running observed high − 1; see returns and drawdown",
      methodologyHref: "/methodology#returns-drawdown-and-recovery",
      caveat: "Five-minute extrema do not reveal their order within a candle. Using its high before its low can overstate a within-bucket drawdown; this is not a mark-price or equity measure.",
      visual: worst ? { kind: "line", values: worst.values, label: "Running-high drawdown" } : { kind: "empty" },
    },
    {
      id: "peak-liquidation", title: "Most intense liquidation interval",
      statistic: peakInterval ? `${money(peakInterval.notional)} · ${timestamp(peakInterval.timestampMs)}` : unavailable,
      window: peakInterval ? `${timestamp(peakInterval.timestampMs)} to ${timestamp(peakInterval.timestampMs + 300_000)}` : eventWindow,
      sampleSize: peakInterval ? `${peakInterval.fills.toLocaleString()} liquidation fills in this five-minute bucket` : "No liquidation interval sample available",
      source: "liquidation_fills.parquet → five-minute UTC buckets",
      methodology: "Sum of absolute price × size by five-minute timestamp bucket; see liquidation aggregation",
      methodologyHref: "/methodology#liquidation-reconciliation",
      caveat: "Rows are liquidation fills, not unique liquidation events. Notional is a price × size proxy.",
      visual: topIntervals.length ? { kind: "bars", items: topIntervals.map((item) => ({ label: timestamp(item.timestampMs).slice(11, 16), value: item.notional })), format: "money" } : { kind: "empty" },
    },
    {
      id: "top-market", title: "Largest liquidation market",
      statistic: topMarket ? `${topMarket.market} · ${money(topMarket.notional)}` : unavailable,
      window: eventWindow,
      sampleSize: topMarket ? `${topMarket.fills.toLocaleString()} liquidation fills · ${input.liquidationSummary?.fills?.toLocaleString() ?? "—"} total fills` : "No market-level liquidation sample available",
      source: "liquidation_fills.parquet grouped by market",
      methodology: "Rank markets by the sum of absolute price × size; see liquidation aggregation",
      methodologyHref: "/methodology#liquidation-reconciliation",
      caveat: "Market concentration is descriptive and does not establish that liquidations caused price changes.",
      visual: topMarkets.length ? { kind: "bars", items: topMarkets.map((item) => ({ label: item.market, value: item.notional })), format: "money" } : { kind: "empty" },
    },
    {
      id: "synchronization", title: "Strongest positive synchronization",
      statistic: synchronization ? synchronization.correlation > 0
        ? `${synchronization.left.market} / ${synchronization.right.market} · r = ${synchronization.correlation.toFixed(3)}`
        : `No positive pair · highest r = ${synchronization.correlation.toFixed(3)} (${synchronization.left.market} / ${synchronization.right.market})`
        : unavailable,
      window: synchronization ? `${timestamp(synchronization.start)} to ${timestamp(synchronization.end)}` : eventWindow,
      sampleSize: synchronization ? `${synchronization.pairs.length.toLocaleString()} paired adjacent five-minute returns · ${markets.length.toLocaleString()} markets evaluated (API limit 500)` : "No pair has three or more paired adjacent returns",
      source: "market_executions.parquet → candles_5m",
      methodology: "Pearson correlation of close-to-close returns at matching adjacent five-minute timestamps",
      methodologyHref: "/methodology#cross-market-synchronization",
      caveat: "The comparison is limited to the first 500 markets returned by the API. The best pair may still have negative correlation; association does not imply transmission, lead-lag, or causation.",
      visual: synchronization ? { kind: "scatter", points: synchronization.pairs, xLabel: synchronization.left.market, yLabel: synchronization.right.market } : { kind: "empty" },
    },
    {
      id: "size-distribution", title: "Execution size distribution",
      statistic: input.tradeDistribution?.summary?.trades != null ? `${input.tradeDistribution.summary.trades.toLocaleString()} executions · ${money(input.tradeDistribution.summary.notional ?? 0)}` : unavailable,
      window: eventWindow,
      sampleSize: input.tradeDistribution?.summary ? `${input.tradeDistribution.summary.trades.toLocaleString()} canonical execution rows` : "No execution distribution sample available",
      source: "market_executions.parquet grouped by absolute price × size",
      methodology: "Fixed quote-notional buckets over canonical execution records; see trade-flow methodology",
      methodologyHref: "/methodology#trade-size-distribution",
      caveat: "Notional is a quote-asset proxy. Buckets describe execution records, not unique participants or price impact.",
      visual: sizeBuckets.length ? { kind: "bars", items: sizeBuckets.map((item) => ({ label: item.bucket, value: item.tradeShare })), format: "percent" } : { kind: "empty" },
    },
    {
      id: "liquidation-imbalance", title: "Long versus short liquidation notional",
      statistic: finite(long) && finite(short) && totalSide > 0 ? `${percent((long - short) / totalSide * 100)} net long-side share` : unavailable,
      window: eventWindow,
      sampleSize: input.liquidationSummary?.fills != null ? `${input.liquidationSummary.fills.toLocaleString()} liquidation fills` : "No liquidation summary sample available",
      source: "liquidation_fills.parquet grouped by direction suffix",
      methodology: "(long-side notional − short-side notional) / classified side notional; see position-side classification",
      methodologyHref: "/methodology#position-side-liquidations",
      caveat: "Long and short refer to source direction suffixes. Unknown directions are excluded from this two-sided comparison.",
      visual: finite(long) && finite(short) ? { kind: "split", leftLabel: "Long", leftValue: long, rightLabel: "Short", rightValue: short } : { kind: "empty" },
    },
    {
      id: "recovery", title: "Fastest observed half-recovery",
      statistic: recovery ? `${recovery.market.market} · ${recovery.minutes.toLocaleString(undefined, { maximumFractionDigits: 1 })} minutes` : markets.length ? "No market reached the half-recovery threshold" : unavailable,
      window: recovery ? `${timestamp(recovery.lowTime)} to ${timestamp(recovery.recoveryTime)}` : eventWindow,
      sampleSize: recovery ? `${recovery.bars.toLocaleString()} five-minute candles from observed low to threshold` : markets.length ? `${markets.length.toLocaleString()} markets with available candle data; none reached threshold` : "No market candle sample available",
      source: "market_executions.parquet → candles_5m",
      methodology: "Time from the lowest observed five-minute low to the first later close halfway back to the first observed close; see recovery",
      methodologyHref: "/methodology#returns-drawdown-and-recovery",
      caveat: "This is a within-window half-retracement measure, not a full return to prior highs. The five-minute bucket timestamps do not locate the trough or crossing more precisely; markets without a reached threshold are omitted.",
      visual: recovery ? { kind: "progress", fraction: Math.min(1, Math.max(0, recovery.progress.at(-1) ?? 0.5)) } : { kind: "empty" },
    },
  ];
}
