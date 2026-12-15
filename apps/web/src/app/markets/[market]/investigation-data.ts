export type Interval = "1m" | "5m" | "15m" | "1h";
export const intervalMs: Record<Interval, number> = { "1m": 60000, "5m": 300000, "15m": 900000, "1h": 3600000 };
export type Candle = {
  timestampMs: number; open: number; high: number; low: number; close: number;
  baseVolume: number; quoteVolume: number; vwap: number | null; trades: number;
};
export type SeriesPoint = {
  timestampMs: number; close: number; cumulativeBaseVolume: number | null; cumulativeQuoteVolume: number | null;
  drawdownPct: number | null; volatility15m: number | null; volatility60m: number | null;
  buyNotional: number | null; sellNotional: number | null; unclassifiedNotional: number | null;
  cvdQuote: number | null; liquidationNotional: number | null; longLiquidationNotional: number | null;
  shortLiquidationNotional: number | null; unknownLiquidationNotional: number | null;
};
export type Trade = { timestampMs: number; tradeId: string; price: number; size: number; notional: number; side?: string | null; direction?: string | null; method?: string | null };
export type Investigation = {
  market: string; series: SeriesPoint[];
  histogram: { index: number; lower: number; upper: number | null; trades: number; notional: number }[];
  recovery: { referencePrice: number | null; low: number | null; lowTimestampMs: number | null; finalClose: number | null; recoveredPct: number | null; time25: number | null; time50: number | null; time75: number | null; time100: number | null } | null;
  largestTrades: Trade[]; largestLiquidations: Trade[];
  participants: { address: string; fillRows: number; turnover: number; realizedPnl: number }[];
  markers: { timestampMs: number; label: string }[];
  coverage: { fromMs: number; toMs: number; firstObservedMs: number | null; lastObservedMs: number | null };
  provenance: string;
};

export async function loadCandles(market: string, interval: Interval, signal: AbortSignal): Promise<Candle[]> {
  const candles: Candle[] = [];
  for (let offset = 0; offset < 2000; offset += 500) {
    const query = new URLSearchParams({ interval, limit: "500", offset: String(offset) });
    const response = await fetch("/api/markets/" + encodeURIComponent(market) + "/candles?" + query, { signal, cache: "no-store" });
    if (!response.ok) throw new Error("Candle history is unavailable.");
    const page: { data: Candle[]; hasMore: boolean } = await response.json();
    candles.push(...page.data);
    if (!page.hasMore) return candles;
  }
  throw new Error("Candle history exceeds the supported event window.");
}

export const utc = (ms: number | null | undefined) => ms == null ? "—" : new Date(ms).toISOString().slice(11, 16) + " UTC";
export const number = (value: number | null | undefined, digits = 2) => value == null || !Number.isFinite(value) ? "—" : value.toLocaleString(undefined, { maximumFractionDigits: digits });
export function money(value: number | null | undefined) {
  if (value == null || !Number.isFinite(value)) return "—";
  const magnitude = Math.abs(value);
  const unit = magnitude >= 1e9 ? ["B", 1e9] as const : magnitude >= 1e6 ? ["M", 1e6] as const : magnitude >= 1e3 ? ["K", 1e3] as const : ["", 1] as const;
  return (value < 0 ? "−" : "") + "$" + number(magnitude / unit[1]) + unit[0];
}
