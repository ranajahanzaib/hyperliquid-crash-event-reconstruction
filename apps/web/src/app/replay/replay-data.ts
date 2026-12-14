import type { Candle } from "../components";

export function clampReplayIndex(index: number, length: number) {
  return Math.min(Math.max(Math.trunc(index), 0), Math.max(length - 1, 0));
}

export function visibleReplayCandles(candles: Candle[], index: number) {
  return candles.slice(0, clampReplayIndex(index, candles.length) + (candles.length ? 1 : 0));
}

export function formatReplayTime(timestamp: number) {
  return `${new Date(timestamp).toISOString().replace("T", " ").slice(0, 19)} UTC`;
}
