import { describe, expect, it } from "vitest";
import { clampReplayIndex, formatReplayTime, visibleReplayCandles } from "./replay-data";
import type { Candle } from "../components";

const candles: Candle[] = [0, 1, 2].map(index => ({ time: Date.UTC(2025, 9, 10, 0, index), open: 1, high: 2, low: 0.5, close: 1.5, volume: 3, trades: 4 }));

describe("replay controls", () => {
  it("clamps cursor positions and exposes no future candles", () => {
    expect(clampReplayIndex(99, candles.length)).toBe(2);
    expect(clampReplayIndex(-2, candles.length)).toBe(0);
    expect(visibleReplayCandles(candles, 1)).toEqual(candles.slice(0, 2));
    expect(visibleReplayCandles([], 0)).toEqual([]);
  });

  it("formats the cursor timestamp as UTC", () => {
    expect(formatReplayTime(candles[0].time)).toBe("2025-10-10 00:00:00 UTC");
  });
});
