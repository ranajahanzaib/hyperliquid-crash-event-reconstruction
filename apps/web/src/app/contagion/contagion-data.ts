export type SourcePoint = { timestampMs: number; close: number; high: number; low: number };
export type Market = { market: string; quoteNotional: number; trades: number; liquidationNotional: number; sparkline: SourcePoint[] };
export type Bar = { time: number; close: number; high: number; low: number };
export type IntervalMinutes = 5 | 15 | 30 | 60;
export type WindowKey = "pre" | "crash" | "post";
export type CorrelationMethod = "pearson" | "spearman";
export type EventWindows = Record<WindowKey, { start: number; end: number }>;
export type CorrelationCell = { left: string; right: string; correlation: number | null; count: number };
export type MarketMetric = { market: string; returnPct: number; drawdownPct: number; volatility: number; lowTime: number; minutesToLow: number; low: number; volume: number };

export const INTERVALS: IntervalMinutes[] = [5, 15, 30, 60];
export const MINIMUM_LAG_SAMPLE = 20;
export const MINIMUM_MATRIX_SAMPLE = 20;
const intervalMs = (interval: IntervalMinutes) => interval * 60_000;
const finite = (value: number) => Number.isFinite(value);

export function aggregateMarkets(markets: Market[], interval: IntervalMinutes): Map<string, Bar[]> {
  const width = intervalMs(interval);
  const result = new Map<string, Bar[]>();
  for (const market of markets) {
    const grouped = new Map<number, SourcePoint[]>();
    for (const point of market.sparkline ?? []) {
      if (![point.timestampMs, point.close, point.high, point.low].every(finite) || point.close <= 0 || point.high <= 0 || point.low <= 0) continue;
      const start = Math.floor(point.timestampMs / width) * width;
      const points = grouped.get(start);
      if (points) points.push(point);
      else grouped.set(start, [point]);
    }
    const bars: Bar[] = [...grouped.entries()].sort(([a], [b]) => a - b).map(([time, points]) => {
      points.sort((a, b) => a.timestampMs - b.timestampMs);
      return { time, close: points.at(-1)!.close, high: Math.max(...points.map((point) => point.high)), low: Math.min(...points.map((point) => point.low)) };
    });
    result.set(market.market, bars);
  }
  return result;
}

export function detectEventWindows(series: Map<string, Bar[]>, interval: IntervalMinutes): EventWindows | null {
  const btc = series.get("BTC") ?? [];
  if (btc.length < 2) return null;
  let peak = -Infinity;
  let peakTime = btc[0].time;
  let worstDrawdown = 0;
  let troughTime = btc.at(-1)!.time;
  for (const bar of btc) {
    if (bar.high > peak) { peak = bar.high; peakTime = bar.time; }
    if (peak > 0) {
      const drawdown = bar.low / peak - 1;
      if (drawdown < worstDrawdown) { worstDrawdown = drawdown; troughTime = bar.time; }
    }
  }
  const first = btc[0].time;
  const lastEnd = btc.at(-1)!.time + intervalMs(interval);
  const peakStart = Math.max(first, peakTime);
  const troughEnd = Math.min(lastEnd, troughTime + intervalMs(interval));
  return {
    pre: { start: first, end: peakStart },
    crash: { start: peakStart, end: Math.min(lastEnd, Math.max(peakStart + intervalMs(interval), troughEnd)) },
    post: { start: troughEnd, end: lastEnd },
  };
}

export function observationTimes(series: Map<string, Bar[]>, interval: IntervalMinutes) {
  return [...new Set([...series.values()].flatMap((bars) => bars.map((bar) => bar.time + intervalMs(interval))))].sort((a, b) => a - b);
}

export function normalizedSeries(bars: Bar[], baseline: number, interval: IntervalMinutes, mode: "index" | "return") {
  const width = intervalMs(interval);
  const reference = [...bars].reverse().find((bar) => bar.time + width <= baseline);
  if (!reference || baseline - (reference.time + width) > width * 2) return null;
  const observations = bars.map((bar) => ({ time: bar.time + width, value: mode === "index" ? bar.close / reference.close * 100 : (bar.close / reference.close - 1) * 100 }));
  return { values: observations, referenceTime: reference.time + width, referencePrice: reference.close };
}

export function returnsByTime(bars: Bar[], interval: IntervalMinutes) {
  const width = intervalMs(interval);
  const values = new Map<number, number>();
  for (let index = 1; index < bars.length; index++) {
    const prior = bars[index - 1];
    const current = bars[index];
    if (current.time - prior.time === width && prior.close > 0 && current.close > 0) {
      values.set(current.time + width, Math.log(current.close / prior.close));
    }
  }
  return values;
}

function ranks(values: number[]) {
  const sorted = values.map((value, index) => ({ value, index })).sort((a, b) => a.value - b.value || a.index - b.index);
  const result = new Array<number>(values.length);
  let start = 0;
  while (start < sorted.length) {
    let end = start + 1;
    while (end < sorted.length && sorted[end].value === sorted[start].value) end++;
    const rank = (start + 1 + end) / 2;
    for (let index = start; index < end; index++) result[sorted[index].index] = rank;
    start = end;
  }
  return result;
}

function pearson(left: number[], right: number[]): number | null {
  if (left.length !== right.length || left.length < 2) return null;
  const meanLeft = left.reduce((sum, value) => sum + value, 0) / left.length;
  const meanRight = right.reduce((sum, value) => sum + value, 0) / right.length;
  let covariance = 0;
  let varianceLeft = 0;
  let varianceRight = 0;
  for (let index = 0; index < left.length; index++) {
    const x = left[index] - meanLeft;
    const y = right[index] - meanRight;
    covariance += x * y;
    varianceLeft += x * x;
    varianceRight += y * y;
  }
  const denominator = Math.sqrt(varianceLeft * varianceRight);
  return denominator ? covariance / denominator : null;
}

export function correlation(left: number[], right: number[], method: CorrelationMethod) {
  if (left.length < 2 || left.length !== right.length) return null;
  return method === "spearman" ? pearson(ranks(left), ranks(right)) : pearson(left, right);
}

export function correlationMatrix(markets: string[], series: Map<string, Bar[]>, interval: IntervalMinutes, window: { start: number; end: number }, method: CorrelationMethod): CorrelationCell[] {
  const returns = new Map(markets.map((market) => [market, returnsByTime(series.get(market) ?? [], interval)]));
  const cells: CorrelationCell[] = [];
  for (const left of markets) for (const right of markets) {
    const leftValues: number[] = [];
    const rightValues: number[] = [];
    const rightSeries = returns.get(right)!;
    for (const [time, value] of returns.get(left)!) {
      const other = rightSeries.get(time);
      if (time >= window.start && time < window.end && other !== undefined) { leftValues.push(value); rightValues.push(other); }
    }
    cells.push({ left, right, correlation: leftValues.length >= MINIMUM_MATRIX_SAMPLE ? correlation(leftValues, rightValues, method) : null, count: leftValues.length });
  }
  return cells;
}

export function lagCorrelations(left: string, right: string, series: Map<string, Bar[]>, interval: IntervalMinutes, window: { start: number; end: number }, method: CorrelationMethod, maxLag = 6) {
  const leftReturns = returnsByTime(series.get(left) ?? [], interval);
  const rightReturns = returnsByTime(series.get(right) ?? [], interval);
  return Array.from({ length: maxLag * 2 + 1 }, (_, index) => index - maxLag).map((lag) => {
    const x: number[] = [];
    const y: number[] = [];
    for (const [time, value] of leftReturns) {
      const shifted = time + lag * intervalMs(interval);
      const other = rightReturns.get(shifted);
      if (time >= window.start && time < window.end && other !== undefined) { x.push(value); y.push(other); }
    }
    const coefficient = correlation(x, y, method);
    let confidence: [number, number] | null = null;
    if (coefficient !== null && x.length >= MINIMUM_LAG_SAMPLE && Math.abs(coefficient) < 0.999) {
      const z = Math.atanh(coefficient);
      const error = 1.96 / Math.sqrt(x.length - 3);
      confidence = [Math.tanh(z - error), Math.tanh(z + error)];
    }
    return { lag, correlation: x.length >= MINIMUM_LAG_SAMPLE ? coefficient : null, count: x.length, confidence };
  });
}

export function marketMetrics(markets: Market[], series: Map<string, Bar[]>, interval: IntervalMinutes, window: { start: number; end: number }): MarketMetric[] {
  return markets.flatMap((market) => {
    const bars = (series.get(market.market) ?? []).filter((bar) => bar.time >= window.start && bar.time < window.end);
    if (bars.length < 2) return [];
    const peak = Math.max(...bars.map((bar) => bar.high));
    const lowBar = bars.reduce((worst, bar) => bar.low < worst.low ? bar : worst, bars[0]);
    const startPrice = bars[0].close;
    const endPrice = bars.at(-1)!.close;
    const returns = bars.slice(1).map((bar, index) => Math.log(bar.close / bars[index].close)).filter(finite);
    const volatility = Math.sqrt(returns.reduce((sum, value) => sum + value * value, 0));
    return [{ market: market.market, returnPct: (endPrice / startPrice - 1) * 100, drawdownPct: (lowBar.low / peak - 1) * 100, volatility, lowTime: lowBar.time, minutesToLow: Math.max(0, (lowBar.time - bars[0].time) / 60_000), low: lowBar.low, volume: market.quoteNotional }];
  });
}

export function clusterMarkets(metrics: MarketMetric[]) {
  if (metrics.length < 3) return [];
  const features = metrics.map((item) => [item.returnPct, item.drawdownPct, item.volatility]);
  const means = features[0].map((_, column) => features.reduce((sum, row) => sum + row[column], 0) / features.length);
  const scales = features[0].map((_, column) => Math.sqrt(features.reduce((sum, row) => sum + (row[column] - means[column]) ** 2, 0) / features.length) || 1);
  const normalized = features.map((row) => row.map((value, index) => (value - means[index]) / scales[index]));
  const order = metrics.map((item, index) => ({ name: item.market, index })).sort((a, b) => a.name.localeCompare(b.name));
  let centers = [order[0].index, order[Math.floor((order.length - 1) / 2)].index, order.at(-1)!.index].map((index) => [...normalized[index]]);
  let assignments = new Array<number>(metrics.length).fill(-1);
  for (let iteration = 0; iteration < 12; iteration++) {
    assignments = normalized.map((row) => {
      const distances = centers.map((center) => row.reduce((sum, value, index) => sum + (value - center[index]) ** 2, 0));
      return distances.indexOf(Math.min(...distances));
    });
    centers = centers.map((center, cluster) => {
      const rows = normalized.filter((_, index) => assignments[index] === cluster);
      return rows.length ? center.map((_, column) => rows.reduce((sum, row) => sum + row[column], 0) / rows.length) : center;
    });
  }
  return metrics.map((metric, index) => ({ ...metric, cluster: assignments[index] + 1 }));
}
