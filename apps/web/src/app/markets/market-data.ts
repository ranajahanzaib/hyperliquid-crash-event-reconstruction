export type SparkPoint = { timestampMs: number; close: number; high: number; low: number };
export type MarketRow = { market: string; trades: number; quoteNotional: number; accounts: number; open: number; close: number; low: number; high: number; returnPct: number; liquidations: number; liquidationNotional: number; sparkline: SparkPoint[] };
export type MarketExplorerState = { query: string; market: string; minNotional: string; maxNotional: string; minReturn: string; maxReturn: string; sort: string; direction: "asc" | "desc"; page: number; area: string; color: string; selected: string[] };

const sortKeys = ["market", "trades", "quoteNotional", "liquidations", "liquidationNotional", "accounts", "returnPct"] as const;
type SortKey = typeof sortKeys[number];
const first = (value: string | string[] | undefined) => Array.isArray(value) ? value[0] ?? "" : value ?? "";

export function parseMarketExplorerState(query: Record<string, string | string[] | undefined>): MarketExplorerState {
  const sort = first(query.sort);
  return {
    query: first(query.q), market: first(query.market), minNotional: first(query.minNotional), maxNotional: first(query.maxNotional),
    minReturn: first(query.minReturn), maxReturn: first(query.maxReturn), sort: sortKeys.includes(sort as SortKey) ? sort : "quoteNotional",
    direction: first(query.direction) === "asc" ? "asc" : "desc", page: Math.max(1, Number(first(query.page)) || 1),
    area: first(query.area) === "liquidationNotional" ? "liquidationNotional" : "quoteNotional",
    color: first(query.color) === "drawdown" ? "drawdown" : "returnPct", selected: first(query.selected).split(",").filter(Boolean).slice(0, 4),
  };
}

export function serializeMarketExplorerState(state: MarketExplorerState) {
  const params = new URLSearchParams();
  const values: Record<string, string> = {
    q: state.query, market: state.market, minNotional: state.minNotional, maxNotional: state.maxNotional,
    minReturn: state.minReturn, maxReturn: state.maxReturn, sort: state.sort, direction: state.direction,
    page: String(state.page), area: state.area, color: state.color, selected: state.selected.join(","),
  };
  for (const [key, value] of Object.entries(values)) if (value) params.set(key, value);
  return params.toString();
}

export function persistMarketExplorerState(state: MarketExplorerState) {
  const search = serializeMarketExplorerState(state);
  window.history.replaceState(null, "", `${window.location.pathname}${search ? `?${search}` : ""}`);
}

export function formatMarketNotional(value: number) {
  return value >= 1e9 ? `$${(value / 1e9).toFixed(2)}B` : value >= 1e6 ? `$${(value / 1e6).toFixed(1)}M` : `$${value.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
}

export function formatMarketReturn(value: number) { return `${value.toFixed(2)}%`; }

export function worstDrawdown(row: MarketRow) {
  let peak = -Infinity, worst = 0;
  for (const point of row.sparkline) { peak = Math.max(peak, point.high); if (peak > 0) worst = Math.min(worst, (point.low / peak - 1) * 100); }
  return Number.isFinite(worst) ? worst : 0;
}

export function filterMarketRows(rows: MarketRow[], state: MarketExplorerState) {
  const query = state.query.trim().toLowerCase(), minNotional = Number(state.minNotional), maxNotional = Number(state.maxNotional), minReturn = Number(state.minReturn), maxReturn = Number(state.maxReturn);
  return rows.filter(row => {
    if (state.market && row.market.toLowerCase() !== state.market.toLowerCase()) return false;
    if (query && !row.market.toLowerCase().includes(query)) return false;
    if (state.minNotional && row.quoteNotional < minNotional) return false;
    if (state.maxNotional && row.quoteNotional > maxNotional) return false;
    if (state.minReturn && row.returnPct < minReturn) return false;
    if (state.maxReturn && row.returnPct > maxReturn) return false;
    return true;
  }).sort((a, b) => {
    const key: SortKey = sortKeys.includes(state.sort as SortKey) ? state.sort as SortKey : "quoteNotional";
    const aValue = a[key], bValue = b[key];
    const compare = typeof aValue === "string" ? aValue.localeCompare(String(bValue)) : Number(aValue) - Number(bValue);
    return compare * (state.direction === "asc" ? 1 : -1);
  });
}

export function buildMarketCsv(rows: MarketRow[]) {
  const header = ["market", "executions", "quote_notional_proxy", "accounts", "return_pct", "low", "high", "liquidation_fills", "liquidation_notional_proxy"];
  const csvCell = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
  return [header, ...rows.map(row => [row.market, row.trades, row.quoteNotional, row.accounts, row.returnPct, row.low, row.high, row.liquidations, row.liquidationNotional])].map(line => line.map(csvCell).join(",")).join("\r\n");
}
