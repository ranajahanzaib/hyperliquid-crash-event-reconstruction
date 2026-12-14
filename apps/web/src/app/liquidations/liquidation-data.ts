export type LiquidationFilters = { market: string; from: string; to: string; side: string; method: string; min: string; max: string; account: string };

export function buildLiquidationFilterParams(filters: LiquidationFilters) {
  const params = new URLSearchParams();
  if (filters.market) params.set("market", filters.market);
  if (filters.from) params.set("from_ms", String(Date.parse(`${filters.from}T00:00:00Z`)));
  if (filters.to) params.set("to_ms", String(Date.parse(`${filters.to}T00:00:00Z`) + 86_400_000));
  if (filters.side) params.set("side", filters.side);
  if (filters.method) params.set("method", filters.method);
  if (filters.min) params.set("min_notional", filters.min);
  if (filters.max) params.set("max_notional", filters.max);
  if (filters.account) params.set("account", filters.account.trim());
  return params;
}

export const formatLiquidationNotional = (value: number) => value >= 1e9 ? `$${(value / 1e9).toFixed(2)}B` : value >= 1e6 ? `$${(value / 1e6).toFixed(1)}M` : `$${value.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
export const formatLiquidationShare = (part: number, total: number) => total ? `${(part / total * 100).toFixed(1)}%` : "—";
export const formatLiquidationTime = (timestamp: number) => `${new Date(timestamp).toISOString().replace("T", " ").slice(0, 16)} UTC`;
