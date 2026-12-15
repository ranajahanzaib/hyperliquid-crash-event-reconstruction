export const MINUTE = 60_000;
export type Manifest = {
  fromMs: number; toMs: number; chunkMs: number; stepMs: number; markets: string[];
  phases: { phase: string; timestampMs: number }[]; peakLiquidationMs: number | null;
  drawdowns: { market: string; timestampMs: number }[]; provenance: string;
};
export type Bar = { market: string; timestampMs: number; open: number; high: number; low: number; close: number; volume: number; trades: number };
export type Liquidation = { timestampMs: number; notional: number; long: number; short: number; unknown: number; fills: number };
export type Execution = { market: string; timestampMs: number; tradeId: string; price: number; size: number; side: string | null };
export type Chunk = {
  fromMs: number; toMs: number; candles: Bar[]; liquidations: Liquidation[];
  participants: { timestampMs: number; count: number }[]; tape: Execution[];
};

export function visibleWorkspace(chunks: Chunk[], clock: number) {
  const candles: Bar[] = [], liquidations: Liquidation[] = [], tape: Execution[] = [];
  let participants = 0;
  const ordered = [...chunks].sort((a,b) => a.fromMs-b.fromMs);
  for (const chunk of ordered) {
    for (const bar of chunk.candles) if (bar.timestampMs + MINUTE <= clock) candles.push(bar);
    for (const row of chunk.liquidations) if (row.timestampMs + MINUTE <= clock) liquidations.push(row);
    for (const row of chunk.participants) if (row.timestampMs + MINUTE <= clock) participants += row.count;
  }
  for (let i = ordered.length - 1; i >= 0 && tape.length < 30; i--) {
    tape.push(...ordered[i].tape.filter(row => row.timestampMs < clock)
      .sort((a,b) => b.timestampMs-a.timestampMs || b.tradeId.localeCompare(a.tradeId)).slice(0,30-tape.length));
  }
  tape.sort((a, b) => b.timestampMs - a.timestampMs || b.tradeId.localeCompare(a.tradeId));
  const markets = new Map<string, { high: number; drawdown: number; first: number; close: number }>();
  for (const bar of candles) {
    const old = markets.get(bar.market);
    const high = Math.max(old?.high ?? 0, bar.high);
    const drawdown = high > 0 ? (bar.low / high - 1) * 100 : 0;
    markets.set(bar.market, { high, drawdown: Math.min(old?.drawdown ?? 0, drawdown), first: old?.first ?? bar.close, close: bar.close });
  }
  const balance = liquidations.reduce((a, b) => ({ total: a.total + b.notional, long: a.long + b.long, short: a.short + b.short, unknown: a.unknown + b.unknown }),
    { total: 0, long: 0, short: 0, unknown: 0 });
  return { candles, liquidations, tape: tape.slice(0, 30), participants, markets, balance };
}

export function formatUtc(ms: number) {
  return new Date(ms).toISOString().slice(11, 19) + " UTC";
}
export function compact(value: number) {
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", notation: "compact", maximumFractionDigits: 2 }).format(value);
}
export function jumpClock(manifest: Manifest, timestamp: number) {
  return Math.max(manifest.fromMs + MINUTE, Math.min(manifest.toMs, Math.floor(timestamp / MINUTE) * MINUTE + MINUTE));
}
