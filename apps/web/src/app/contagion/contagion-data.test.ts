import { describe, expect, it } from "vitest";
import { aggregateMarkets, correlation, detectEventWindows, normalizedSeries, returnsByTime, type Market } from "./contagion-data";

const minute = 60_000;
const market = (name: string, prices: number[]): Market => ({ market: name, quoteNotional: 1, trades: 1, liquidationNotional: 0, sparkline: prices.map((close, index) => ({ timestampMs: index * 5 * minute, close, high: close + 1, low: close - 1 })) });

describe("cross-market chart transformations", () => {
  it("aggregates observed candles and retains gaps instead of inserting samples", () => {
    const result = aggregateMarkets([market("BTC", [100, 110, 120, 90])], 15).get("BTC");
    expect(result).toEqual([{ time: 0, close: 120, high: 121, low: 99 }, { time: 15 * minute, close: 90, high: 91, low: 89 }]);
  });

  it("normalizes to the last available baseline close and rejects stale references", () => {
    const bars = aggregateMarkets([market("BTC", [100, 110, 120])], 5).get("BTC")!;
    expect(normalizedSeries(bars, 10 * minute, 5, "index")?.referencePrice).toBe(110);
    expect(normalizedSeries(bars, 10 * minute, 5, "index")?.values[0].value).toBeCloseTo(90.91, 2);
    expect(normalizedSeries(bars, 30 * minute, 5, "return")).toBeNull();
  });

  it("aligns adjacent returns and bounds the detected BTC drawdown window", () => {
    const series = aggregateMarkets([market("BTC", [100, 120, 80, 90])], 5);
    const btc = series.get("BTC")!;
    expect(returnsByTime(btc, 5).size).toBe(3);
    expect(detectEventWindows(series, 5)).toMatchObject({ pre: { start: 0, end: 5 * minute }, crash: { start: 5 * minute, end: 15 * minute }, post: { start: 15 * minute, end: 20 * minute } });
  });

  it("supports Pearson and tied-rank Spearman correlations", () => {
    expect(correlation([1, 2, 3], [2, 4, 6], "pearson")).toBeCloseTo(1);
    expect(correlation([1, 1, 3], [4, 5, 6], "spearman")).toBeCloseTo(0.866, 2);
  });
});
