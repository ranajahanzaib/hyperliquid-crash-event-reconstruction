import { createServer } from "node:http";

// Test-only fixture service. Responses are synthetic and must never be presented as source data.
const address = "0x1111111111111111111111111111111111111111";
const otherAddress = "0x2222222222222222222222222222222222222222";
const firstTime = Date.UTC(2025, 9, 10, 0, 0);
const candles = [0, 1, 2].map(index => ({ time: firstTime + index * 60_000, open: 100 + index, high: 102 + index, low: 99 + index, close: 101 + index, volume: 10 + index, trades: 2 + index }));
const markets = [
  { market: "BTC", trades: 12, quoteNotional: 500_000, accounts: 2, open: 100, close: 95, low: 90, high: 110, returnPct: -5, liquidations: 1, liquidationNotional: 200, sparkline: [0, 1, 2].map((i) => ({ timestampMs: firstTime + i * 300_000, close: 100 - i * 2, high: 101 - i, low: 98 - i * 2 })) },
  { market: "ETH", trades: 8, quoteNotional: 250_000, accounts: 2, open: 50, close: 55, low: 48, high: 57, returnPct: 10, liquidations: 1, liquidationNotional: 100, sparkline: [0, 1, 2].map((i) => ({ timestampMs: firstTime + i * 300_000, close: 50 + i * 2, high: 51 + i * 2, low: 49 + i })) },
];
const liquidations = [
  { timestamp: "2025-10-10 00:00:00", market: "BTC", account: address, direction: "Long", method: "market", price: 100, size: 2, notional: 200, realizedPnl: -4 },
  { timestamp: "2025-10-10 00:05:00", market: "ETH", account: otherAddress, direction: "Short", method: "backstop", price: 50, size: 2, notional: 100, realizedPnl: -2 },
].map((row, index) => ({ ...row, tradeId: `fixture-${index}` }));
const timeline = [0, 1].map((index) => ({ timestampMs: firstTime + index * 300_000, notional: 200 - index * 100, longNotional: 200 - index * 100, shortNotional: 0, fills: 1, cumulativeNotional: 200 - index * 100 }));
const summary = { fills: 2, notional: 300, accounts: 2, markets: 2, longNotional: 200, shortNotional: 100, marketNotional: 200, backstopNotional: 100, unknownMethodNotional: 0, byMethod: [{ method: "market", fills: 1, notional: 200 }, { method: "backstop", fills: 1, notional: 100 }], topMarkets: [{ market: "BTC", fills: 1, notional: 200 }, { market: "ETH", fills: 1, notional: 100 }], topAccounts: [{ address, fills: 1, notional: 200 }, { address: otherAddress, fills: 1, notional: 100 }], warning: "Automated test fixture data only." };
const listing = { data: [{ address, accountFillRows: 2, markets: 1, accountSideTurnover: 400, realizedPnl: 5, fees: 2, liquidationFills: 1, liquidationNotional: 200 }], count: 1, limit: 50, offset: 0, hasMore: false, warning: "Automated test fixture data only." };
const activity = { marketBreakdown: [{ market: "BTC", fillRows: 2, accountSideTurnover: 400, realizedPnl: 5, fees: 2 }], tradeSizeDistribution: { buckets: [{ bucket: "100–500", fillRows: 2, fillShare: 1, notional: 400, notionalShare: 1 }], summary: { fillRows: 2, largest: 200, percentiles: { p50: 100, p90: 200, p99: 200 } }, warning: "Automated test fixture data only." }, positionDirectionTransitions: [], realizedPnlTimeline: { interval: "5 minute", data: [{ timestampMs: firstTime, fillRows: 2, accountSideTurnover: 400, realizedPnl: 5, cumulativeRealizedPnl: 5 }] }, executionHistory: { data: [{ timestamp: "2025-10-10 00:00:00", market: "BTC", side: "B", direction: "Long", price: 100, size: 2, notional: 200, realizedPnl: 5, fee: 1, crossed: true, tradeId: "fixture-trade" }], hasMore: false, limit: 100 }, liquidationHistory: [], warning: "Automated test fixture data only." };

function send(response, status = 200) {
  response.writeHead(status, { "content-type": "application/json; charset=utf-8", "x-fixture-source": "test-only" });
  response.end(JSON.stringify(response.payload));
}

const server = createServer((request, response) => {
  const url = new URL(request.url ?? "/", "http://127.0.0.1:8182");
  if (url.pathname === "/health") { response.writeHead(200); response.end("test fixture service ready"); return; }
  if (url.pathname === "/api/v1/overview") { response.payload = { raw: { accountFills: 2, participants: 2, markets: 2 }, executions: { count: 2, quoteNotional: 600, markets: 2 }, liquidations: { fills: 2, notional: 300, accounts: 2 }, peakLiquidationMinute: { timestamp: "2025-10-10 00:00:00", notional: 200 }, btcCandles: candles }; send(response); return; }
  if (url.pathname === "/api/v1/markets") { response.payload = { data: markets, units: { quoteNotional: "fixture" } }; send(response); return; }
  if (url.pathname.startsWith("/api/v1/liquidations")) {
    const filtered = liquidations.filter(row => (!url.searchParams.get("market") || row.market === url.searchParams.get("market")) && (!url.searchParams.get("method") || row.method === url.searchParams.get("method")) && (!url.searchParams.get("side") || row.direction.toLowerCase().endsWith(url.searchParams.get("side"))));
    const path = url.pathname.replace("/api/v1/liquidations", "");
    if (path === "/summary") { response.payload = { ...summary, fills: filtered.length, notional: filtered.reduce((sum, row) => sum + row.notional, 0), accounts: new Set(filtered.map(row => row.account)).size, markets: new Set(filtered.map(row => row.market)).size, longNotional: filtered.filter(row => row.direction === "Long").reduce((sum, row) => sum + row.notional, 0), shortNotional: filtered.filter(row => row.direction === "Short").reduce((sum, row) => sum + row.notional, 0) }; send(response); return; }
    if (path === "/timeline") { response.payload = { data: timeline.filter((_, index) => !url.searchParams.get("market") || filtered.length && index === 0) }; send(response); return; }
    if (path === "/heatmap") { response.payload = { data: timeline.map((point, index) => ({ timestampMs: point.timestampMs, market: index ? "ETH" : "BTC", notional: point.notional, fills: 1 })).filter(row => !url.searchParams.get("market") || row.market === url.searchParams.get("market")) }; send(response); return; }
    if (path === "/impact") { response.payload = { data: timeline.map((point, index) => ({ timestampMs: point.timestampMs, market: index ? "ETH" : "BTC", notional: point.notional, fills: 1, priceChangePct: index ? 1.2 : -2.5 })) }; send(response); return; }
    if (path === "/distribution") { response.payload = { buckets: [{ bucket: "Below 1k", fills: filtered.length, notional: filtered.reduce((sum, row) => sum + row.notional, 0), fillShare: filtered.length ? 1 : 0, notionalShare: filtered.length ? 1 : 0 }] }; send(response); return; }
    if (path === "/markets") { response.payload = { data: markets.map(row => ({ market: row.market })) }; send(response); return; }
    const from = Number(url.searchParams.get("from_ms"));
    const to = Number(url.searchParams.get("to_ms"));
    response.payload = { data: filtered.filter(row => !from || !to || Date.parse(`${row.timestamp.replace(" ", "T")}Z`) >= from && Date.parse(`${row.timestamp.replace(" ", "T")}Z`) < to) }; send(response); return;
  }
  if (url.pathname === "/api/v1/accounts") { response.payload = listing; send(response); return; }
  if (url.pathname === `/api/v1/accounts/${address}`) { response.payload = { address, activity: { fillRows: 2, markets: 1, firstObserved: "2025-10-10 00:00:00", lastObserved: "2025-10-10 00:05:00", accountSideTurnover: 400, realizedPnl: 5, fees: 2, largestFillNotional: 200, openingFillRows: 1, closingFillRows: 1 }, liquidations: { fills: 1, notional: 200, largestFillNotional: 200 }, warning: "Automated test fixture data only." }; send(response); return; }
  if (url.pathname === `/api/v1/accounts/${address}/activity`) { response.payload = activity; send(response); return; }
  response.payload = { error: "Unknown test fixture endpoint." }; send(response, 404);
});

server.listen(8182, "127.0.0.1");
