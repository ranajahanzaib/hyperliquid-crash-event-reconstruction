export type Market = { coin: string; trade_count: number; quote_volume: number; percentage_price_change_pct: number | null; max_drawdown_pct: number | null };
export type Point = { coin: string; timestamp_ms: number; close: number; quote_volume: number; volatility: number | null };
export type Activity = { timestamp_ms: number; volume: number; liquidation: number; long_notional: number; short_notional: number; unknown_notional: number };
export type Phase = { phase: string; market: string; from_ms: number; to_ms: number; available_at_ms: number };
export type Dashboard = {
  summary: { quote_volume: number | null; executions: number | null; participants: number; affected_markets: number; liquidation_notional: number | null } | null;
  markets: Market[]; series: Point[]; activity: Activity[]; heatmap: { coin: string; timestamp_ms: number; drawdown_pct: number }[];
  largestTrades: { coin: string; timestamp_ms: number; trade_id: string; price: number; size: number; notional: number; side: string | null }[];
  phases: Phase[]; recovery: { coin: string; reference_price: number; event_low: number; final_close: number; loss_recovered_pct: number | null; full_recovery_reached: boolean }[];
  coverage: { firstMs: number | null; lastMs: number | null }; provenance: string;
};

export function money(value: number | null | undefined) {
  if (value == null || !Number.isFinite(value)) return "—";
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", notation: "compact", maximumFractionDigits: 2 }).format(value);
}
export function utc(value: number | null | undefined) {
  return value == null ? "—" : new Date(value).toISOString().slice(11, 16) + " UTC";
}
export function percent(value: number | null | undefined) {
  return value == null || !Number.isFinite(value) ? "—" : value.toFixed(2) + "%";
}
export function grouped(points: Point[]) {
  const result = new Map<string, Point[]>();
  for (const point of points) {
    const series = result.get(point.coin) ?? [];
    series.push(point);
    result.set(point.coin, series);
  }
  return result;
}
