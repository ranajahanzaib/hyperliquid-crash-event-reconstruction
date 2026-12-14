import { describe, expect, it } from "vitest";
import { buildMarketCsv, filterMarketRows, formatMarketNotional, formatMarketReturn, parseMarketExplorerState, serializeMarketExplorerState, worstDrawdown, type MarketExplorerState, type MarketRow } from "./market-data";

const emptyState: MarketExplorerState = { query: "", market: "", minNotional: "", maxNotional: "", minReturn: "", maxReturn: "", sort: "quoteNotional", direction: "desc", page: 1, area: "quoteNotional", color: "returnPct", selected: [] };
const rows: MarketRow[] = [
  { market: "BTC", trades: 3, quoteNotional: 500, accounts: 2, open: 100, close: 90, low: 80, high: 110, returnPct: -10, liquidations: 1, liquidationNotional: 150, sparkline: [{ timestampMs: 1, close: 100, high: 110, low: 80 }] },
  { market: "ETH", trades: 2, quoteNotional: 200, accounts: 1, open: 100, close: 105, low: 95, high: 108, returnPct: 5, liquidations: 0, liquidationNotional: 0, sparkline: [{ timestampMs: 2, close: 105, high: 108, low: 95 }] },
];

describe("market analysis helpers", () => {
  it("parses, validates, and serializes URL state", () => {
    const state = parseMarketExplorerState({ q: "eth", sort: "not-a-column", direction: "asc", page: "0", area: "liquidationNotional", color: "drawdown", selected: "BTC,ETH,SOL,AVAX,DOGE" });
    expect(state).toMatchObject({ query: "eth", sort: "quoteNotional", direction: "asc", page: 1, area: "liquidationNotional", color: "drawdown", selected: ["BTC", "ETH", "SOL", "AVAX"] });
    const parsed = new URLSearchParams(serializeMarketExplorerState({ ...emptyState, ...state }));
    expect(parsed.get("q")).toBe("eth");
    expect(parsed.get("selected")).toBe("BTC,ETH,SOL,AVAX");
  });

  it("filters and sorts rows by the selected bounds and market field", () => {
    expect(filterMarketRows(rows, { ...emptyState, query: "t", minNotional: "100", minReturn: "0", sort: "market", direction: "asc" }).map(row => row.market)).toEqual(["ETH"]);
    expect(filterMarketRows(rows, { ...emptyState, minNotional: "250" }).map(row => row.market)).toEqual(["BTC"]);
  });

  it("formats notional and return values", () => {
    expect(formatMarketNotional(1_250_000)).toBe("$1.3M");
    expect(formatMarketReturn(-2.345)).toBe("-2.35%");
  });

  it("computes observed peak drawdown and safely handles missing candles", () => {
    expect(worstDrawdown(rows[0])).toBeCloseTo(-27.27, 2);
    expect(worstDrawdown({ ...rows[0], sparkline: [] })).toBe(0);
  });

  it("quotes CSV cells and escapes embedded quotes", () => {
    const csv = buildMarketCsv([{ ...rows[0], market: 'BTC,"test' }]);
    expect(csv.split("\r\n")[1].startsWith('"BTC,""test"')).toBe(true);
    expect(csv.split("\r\n")).toHaveLength(2);
  });
});
