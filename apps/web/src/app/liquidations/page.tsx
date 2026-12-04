import { Shell } from "../components";

type Row = { timestamp: string; market: string; account: string; direction: string; method: string | null; price: number; size: number; notional: number; realizedPnl: number | null };
type Point = { timestampMs: number; notional: number; longNotional: number; shortNotional: number; fills: number; cumulativeNotional: number };
type Summary = { fills: number; notional: number; accounts: number; markets: number; longNotional: number; shortNotional: number; marketNotional: number; backstopNotional: number; unknownMethodNotional: number; byMethod: { method: string; fills: number; notional: number }[]; topMarkets: { market: string; fills: number; notional: number }[]; topAccounts: { address: string; fills: number; notional: number }[]; warning: string };
const api = process.env.CRASH_API_URL ?? "http://localhost:8080";
async function get<T>(path: string): Promise<T | null> { try { const r = await fetch(`${api}/api/v1/${path}`, { cache: "no-store" }); if (r.ok) return await r.json(); } catch { /* The dataset may not be prepared in a fresh checkout. */ } return null; }
const money = (n: number) => n >= 1e9 ? `$${(n / 1e9).toFixed(2)}B` : n >= 1e6 ? `$${(n / 1e6).toFixed(1)}M` : `$${n.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
const pct = (a: number, b: number) => b ? `${(a / b * 100).toFixed(1)}%` : "—";

function Timeline({ points }: { points: Point[] }) {
  if (!points.length) return <div className="chart-empty"><b>Liquidation timeline unavailable</b><p>Prepare the canonical liquidation dataset to calculate observed five-minute buckets.</p></div>;
  const max = Math.max(...points.map(p => p.notional), 1);
  const width = 1000, height = 190, pad = 8, slot = (width - pad * 2) / points.length;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`Five-minute liquidation notional, ${points.length} observed intervals`} className="liquidation-chart">
    {[0, .5, 1].map(f => <g key={f}><line x1={pad} x2={width - pad} y1={height - 26 - f * 142} y2={height - 26 - f * 142} stroke="#263343" strokeDasharray="3 6"/><text x={width - pad} y={height - 30 - f * 142} fill="#8a99ad" textAnchor="end" fontSize="10">{money(max * f)}</text></g>)}
    {points.map((p, i) => { const h = p.notional / max * 142; const x = pad + i * slot; return <g key={p.timestampMs}><rect x={x} y={height - 26 - h} width={Math.max(slot - 1, 1)} height={h} fill="#e66d7c"><title>{new Date(p.timestampMs).toISOString()} · {money(p.notional)} · {p.fills.toLocaleString()} fills</title></rect></g>; })}
  </svg><div className="chart-foot"><span>{new Date(points[0].timestampMs).toISOString().slice(11, 16)} UTC</span><span>Five-minute buckets · empty intervals omitted</span><span>{new Date(points.at(-1)!.timestampMs).toISOString().slice(11, 16)} UTC</span></div></div>;
}

function SideTimeline({ points }: { points: Point[] }) {
  if (!points.length) return null;
  const max = Math.max(...points.flatMap(p => [p.longNotional, p.shortNotional]), 1);
  const width = 1000, height = 170, pad = 8, mid = 82, slot = (width - pad * 2) / points.length;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`Long and short position liquidation notional, ${points.length} observed five-minute intervals`} className="liquidation-chart">
    <line x1={pad} x2={width - pad} y1={mid} y2={mid} stroke="#647386"/>
    {points.map((p, i) => { const x = pad + i * slot; const hLong = p.longNotional / max * 65; const hShort = p.shortNotional / max * 65; return <g key={p.timestampMs}><rect x={x} y={mid - hLong} width={Math.max(slot - 1, 1)} height={hLong} fill="#e66d7c"><title>{new Date(p.timestampMs).toISOString()} · Long position: {money(p.longNotional)}</title></rect><rect x={x} y={mid} width={Math.max(slot - 1, 1)} height={hShort} fill="#46d6b0"><title>{new Date(p.timestampMs).toISOString()} · Short position: {money(p.shortNotional)}</title></rect></g>; })}
  </svg><div className="chart-legend"><span><i className="legend-line" style={{ background: "#e66d7c" }}/> Long position notional</span><span><i className="legend-line" style={{ background: "#46d6b0" }}/> Short position notional</span></div></div>;
}

function CumulativeTimeline({ points }: { points: Point[] }) {
  if (!points.length) return null;
  const width = 1000, height = 140, pad = 10, topPad = 24, max = points.at(-1)!.cumulativeNotional || 1;
  const path = points.map((p, i) => `${i ? "L" : "M"}${pad + i * (width - pad * 2) / Math.max(points.length - 1, 1)},${height - pad - p.cumulativeNotional / max * (height - pad - topPad)}`).join(" ");
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Cumulative liquidation notional through the observed event window" className="liquidation-chart"><line x1={pad} x2={width - pad} y1={height - pad} y2={height - pad} stroke="#263343"/><path d={path} fill="none" stroke="#eab75e" strokeWidth="2" vectorEffect="non-scaling-stroke"/><text x={width - pad} y={14} fill="#eab75e" textAnchor="end" fontSize="10">{money(max)}</text></svg></div>;
}

export default async function Liquidations() {
  const [summary, timeline, rowsResult] = await Promise.all([get<Summary>("liquidations/summary"), get<{ data: Point[] }>("liquidations/timeline"), get<{ data: Row[] }>("liquidations?limit=100")]);
  const rows = rowsResult?.data ?? [];
  return <Shell active="/liquidations"><div className="page-heading"><div><div className="eyebrow">CANONICAL SOURCE <span>·</span> HYPERLIQUID · OCTOBER 2025</div><h1>Liquidation analysis</h1><p className="subtitle">Liquidated-account-side fills from the dedicated monthly configuration</p></div></div>
    <div className="coverage-line"><span className="coverage-pill"><i/> {summary ? "CANONICAL SOURCE LOADED" : "DATA NOT PREPARED"}</span><span>5-minute UTC aggregation</span><span className="coverage-divider"/><span>Rows are fills, not unique liquidation events</span></div>
    {summary ? <><section className="liq-kpis" aria-label="Liquidation summary">
      <article><span>LIQUIDATION NOTIONAL</span><b>{money(summary.notional)}</b><small>{summary.fills.toLocaleString()} observed fills</small></article>
      <article><span>LIQUIDATED ACCOUNTS</span><b>{summary.accounts.toLocaleString()}</b><small>{summary.markets} markets with liquidation fills</small></article>
      <article><span>LONG POSITION NOTIONAL</span><b className="negative-text">{money(summary.longNotional)}</b><small>{pct(summary.longNotional, summary.notional)} of classified total</small></article>
      <article><span>SHORT POSITION NOTIONAL</span><b className="positive-text">{money(summary.shortNotional)}</b><small>{pct(summary.shortNotional, summary.notional)} of classified total</small></article>
    </section>
    <section className="panel chart-panel liq-timeline"><div className="panel-head"><div><div className="panel-kicker">OBSERVED INTENSITY <span>·</span> FIVE MINUTES</div><h2>Liquidation notional over time</h2></div><span className="unit-tag">USDC PROXY / 5M</span></div><Timeline points={timeline?.data ?? []}/><div className="liq-subchart"><div className="panel-kicker">POSITION SIDE <span>·</span> LONG ABOVE / SHORT BELOW</div><SideTimeline points={timeline?.data ?? []}/></div><div className="liq-subchart"><div className="panel-kicker">CUMULATIVE FILL NOTIONAL</div><CumulativeTimeline points={timeline?.data ?? []}/></div><p className="table-caption">Bars show observed fill notional by five-minute UTC bucket. Empty buckets are not interpolated. Position side follows the source direction semantics; unknown values are not classified.</p></section>
    <div className="lower-grid liq-lower"><section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">LIQUIDATION METHOD</div><h2>Market execution vs backstop</h2></div></div><div className="liq-breakdown">{summary.byMethod.map(m => <div key={m.method}><div><b>{m.method}</b><span>{m.fills.toLocaleString()} fills · {money(m.notional)}</span></div><div className="liq-track"><i style={{ width: `${summary.notional ? m.notional / summary.notional * 100 : 0}%` }}/></div></div>)}</div><p className="table-caption">Market liquidations are exchange executions. Backstop transfers remain in liquidation analytics but are excluded from reconstructed market candles.</p></section>
      <section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">MARKET CONCENTRATION</div><h2>Largest observed markets</h2></div></div><div className="liq-rank">{summary.topMarkets.slice(0, 6).map((m, i) => <div key={m.market}><span className="window-index">{String(i + 1).padStart(2, "0")}</span><b>{m.market}</b><small>{m.fills.toLocaleString()} fills</small><strong>{money(m.notional)}</strong></div>)}</div></section></div>
    <section className="panel event-panel liq-accounts"><div className="panel-head"><div><div className="panel-kicker">ACCOUNT CONCENTRATION</div><h2>Largest observed liquidation fill totals</h2></div></div><div className="liq-rank">{summary.topAccounts.slice(0, 6).map((a, i) => <div key={a.address}><span className="window-index">{String(i + 1).padStart(2, "0")}</span><code>{a.address.slice(0, 8)}…{a.address.slice(-6)}</code><small>{a.fills.toLocaleString()} fills</small><strong>{money(a.notional)}</strong></div>)}</div><p className="table-caption">Address-level concentration is descriptive of observed source records and does not identify account owners or imply causation.</p></section>
    </> : <div className="table-empty">The canonical liquidation dataset has not been prepared. Run <code>cargo run --release -p crash-cli -- prepare</code> to calculate these measures.</div>}
    <section className="panel table-panel"><div className="panel-head liq-table-head"><div><div className="panel-kicker">FILL-LEVEL RECORDS</div><h2>Largest observed liquidation fills</h2></div></div><div className="table-scroll"><table><thead><tr><th>UTC timestamp</th><th>Market</th><th>Account</th><th>Position direction</th><th>Method</th><th>Price</th><th>Notional proxy</th></tr></thead><tbody>{rows.map((x, i) => <tr key={`${x.market}-${x.timestamp}-${i}`}><td className="mono">{x.timestamp.replace("T", " ").slice(0, 19)}</td><td className="market-name">{x.market}</td><td className="mono">{x.account.slice(0, 7)}…{x.account.slice(-5)}</td><td>{x.direction}</td><td>{x.method ?? "Unknown"}</td><td className="mono">{x.price.toPrecision(6)}</td><td className="mono negative-text">${x.notional.toLocaleString(undefined, { maximumFractionDigits: 0 })}</td></tr>)}</tbody></table></div>{!rows.length && <div className="table-empty">No liquidation fills are available.</div>}<p className="table-caption">Liquidation notional uses absolute fill price × size. The dedicated source is canonical; crash-fill flags remain reconciliation evidence and are not double-counted.</p></section>
    {summary && <p className="table-caption">{summary.warning} Unknown side or method values are not silently assigned to Long, Short, market, or backstop.</p>}
  </Shell>;
}
