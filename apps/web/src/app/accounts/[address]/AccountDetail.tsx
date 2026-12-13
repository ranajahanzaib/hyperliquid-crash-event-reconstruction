"use client";

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { Kpi } from "../../components";

type Fill = { timestamp: string; market: string; side: string | null; direction: string | null; price: number; size: number; notional: number; realizedPnl: number | null; fee: number | null; crossed: boolean | null; tradeId: string };
type Liquidation = { timestamp: string; market: string; direction: string; method: string | null; price: number; size: number; notional: number; realizedPnl: number | null; tradeId: string };
type Activity = { fillRows: number; markets: number; firstObserved: string | null; lastObserved: string | null; accountSideTurnover: number | null; realizedPnl: number | null; fees: number | null; largestFillNotional: number | null; openingFillRows: number; closingFillRows: number };
type Detail = { address: string; activity: Activity; liquidations: { fills: number; notional: number | null; largestFillNotional: number | null }; warning: string };
type Snapshot = { marketBreakdown: { market: string; fillRows: number; accountSideTurnover: number; realizedPnl: number; fees: number }[]; tradeSizeDistribution: { buckets: { bucket: string; fillRows: number; fillShare: number; notional: number; notionalShare: number }[]; summary: { fillRows: number; largest: number | null; percentiles: { p50: number | null; p90: number | null; p99: number | null } }; warning: string }; positionDirectionTransitions: { timestamp: string; fromDirection: string | null; toDirection: string | null }[]; realizedPnlTimeline: { interval: string; data: { timestampMs: number; fillRows: number; accountSideTurnover: number; realizedPnl: number; cumulativeRealizedPnl: number }[] }; executionHistory: { data: Fill[]; hasMore: boolean; limit: number }; liquidationHistory: Liquidation[]; warning: string };
const money = (v: number | null | undefined) => v == null ? "—" : `${v < 0 ? "−" : ""}$${Math.abs(v).toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
const time = (v: string | number) => {
  const input = typeof v === "number" ? v : /(?:Z|[+-]\d\d(?::?\d\d)?)$/i.test(v) ? v : `${v.replace(" ", "T")}Z`;
  return new Date(input).toLocaleString(undefined, { timeZone: "UTC", hour12: false }) + " UTC";
};

export function AccountDetail({ address }: { address: string }) {
  const [detail, setDetail] = useState<Detail | null>(null);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [moreLoading, setMoreLoading] = useState(false);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const fetchSnapshot = useCallback(async (offset = 0) => {
    const query = new URLSearchParams({ address, limit: "100", offset: String(offset) });
    const [d, a] = await Promise.all([fetch(`/api/accounts?resource=detail&address=${encodeURIComponent(address)}`, { cache: "no-store" }), fetch(`/api/accounts?resource=activity&${query}`, { cache: "no-store" })]);
    if (!d.ok || !a.ok) throw new Error(d.status === 404 ? "No observed records were found for this address." : "Participant activity is unavailable.");
    return await Promise.all([d.json() as Promise<Detail>, a.json() as Promise<Snapshot>]);
  }, [address]);
  useEffect(() => {
    let active = true;
    void fetchSnapshot().then(([d, a]) => { if (active) { setDetail(d); setSnapshot(a); setError(""); } }).catch(e => { if (active) setError(e instanceof Error ? e.message : "Participant activity is unavailable."); }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [fetchSnapshot]);
  const loadMore = async () => {
    if (!snapshot) return;
    setMoreLoading(true);
    try { const [, next] = await fetchSnapshot(snapshot.executionHistory.data.length); setSnapshot({ ...next, executionHistory: { ...next.executionHistory, data: [...snapshot.executionHistory.data, ...next.executionHistory.data] } }); }
    catch { setError("More execution rows could not be loaded."); }
    finally { setMoreLoading(false); }
  };
  const copy = async () => { try { await navigator.clipboard.writeText(address); setCopied(true); window.setTimeout(() => setCopied(false), 1500); } catch { setError("Clipboard access is unavailable in this browser."); } };

  const timeline = snapshot?.realizedPnlTimeline.data ?? [];
  const minPnl = Math.min(0, ...timeline.map(point => point.cumulativeRealizedPnl));
  const pnlRange = Math.max(1, ...timeline.map(point => point.cumulativeRealizedPnl)) - minPnl || 1;
  const points = timeline.map((point, index) => `${8 + index * 984 / Math.max(timeline.length - 1, 1)},${140 - (point.cumulativeRealizedPnl - minPnl) / pnlRange * 120}`).join(" ");
  return <>
    <div className="page-heading"><div><div className="eyebrow"><Link href="/accounts">PARTICIPANTS</Link> <span>·</span> ACCOUNT DETAIL</div><h1>Participant investigation</h1><p className="subtitle mono account-detail-address" title={address}>{address} <button className="copy-button" onClick={() => void copy()} type="button">{copied ? "Copied" : "Copy address"}</button></p></div><Link className="back-link" href="/accounts">← All participants</Link></div>
    {error && <p className="account-error" role="alert">{error}</p>}{loading && <div className="panel table-empty">Loading observed participant records…</div>}
    {detail && snapshot && <>
      <div className="kpi-grid account-kpis"><Kpi label="FILL ROWS" value={detail.activity.fillRows.toLocaleString()} detail={`${detail.activity.openingFillRows.toLocaleString()} opening · ${detail.activity.closingFillRows.toLocaleString()} closing rows`} /><Kpi label="MARKETS" value={detail.activity.markets.toLocaleString()} detail="Markets with observed account rows" /><Kpi label="ACCOUNT-SIDE TURNOVER" value={money(detail.activity.accountSideTurnover)} detail="Price × size proxy; includes counterparty records" /><Kpi label="OBSERVED REALIZED PNL" value={money(detail.activity.realizedPnl)} detail="Reported source-row total" /><Kpi label="FEES" value={money(detail.activity.fees)} detail="Absolute source-row fees" /><Kpi label="LIQUIDATION NOTIONAL" value={money(detail.liquidations.notional)} detail={`${detail.liquidations.fills.toLocaleString()} observed liquidation rows`} /><Kpi label="LARGEST OBSERVED FILL" value={money(detail.activity.largestFillNotional)} detail="Maximum account-side price × size proxy" /></div>
      <div className="account-meta">First observed: {detail.activity.firstObserved ? time(detail.activity.firstObserved) : "—"} <span>·</span> Last observed: {detail.activity.lastObserved ? time(detail.activity.lastObserved) : "—"}</div>
      <section className="panel account-panel"><div className="panel-head"><div><div className="panel-kicker">OBSERVED SOURCE VALUES</div><h2>Realized PnL timeline</h2></div><span className="account-unit">{snapshot.realizedPnlTimeline.interval} buckets · cumulative USDC</span></div>{timeline.length ? <div className="account-chart"><svg viewBox="0 0 1000 160" role="img" aria-label="Cumulative source-reported realized PnL over observed five minute buckets"><line x1="8" x2="992" y1="80" y2="80" stroke="#344153" strokeDasharray="4 5"/><polyline points={points} fill="none" stroke="#46d6b0" strokeWidth="2" vectorEffect="non-scaling-stroke"/></svg><div className="chart-foot"><span>{time(timeline[0].timestampMs)}</span><span>Last observed: {money(timeline.at(-1)?.cumulativeRealizedPnl)}</span><span>{time(timeline.at(-1)!.timestampMs)}</span></div></div> : <div className="table-empty">No realized PnL timeline rows are available.</div>}</section>
      <div className="account-columns">
        <section className="panel account-panel"><div className="panel-head"><div><div className="panel-kicker">BY MARKET</div><h2>Market participation</h2></div></div><div className="account-bars">{snapshot.marketBreakdown.map(row => <div key={row.market}><div className="account-bar-label"><b>{row.market}</b><span>{row.fillRows.toLocaleString()} rows · {money(row.accountSideTurnover)}</span></div><div className="account-bar-track"><i style={{ width: `${Math.max(1, row.accountSideTurnover / Math.max(1, ...snapshot.marketBreakdown.map(x => x.accountSideTurnover)) * 100)}%` }} /></div></div>)}</div></section>
        <section className="panel account-panel"><div className="panel-head"><div><div className="panel-kicker">ACCOUNT-SIDE ROWS</div><h2>Trade-size distribution</h2></div></div><div className="account-bars">{snapshot.tradeSizeDistribution.buckets.map(row => <div key={row.bucket}><div className="account-bar-label"><b>{row.bucket}</b><span>{row.fillRows.toLocaleString()} · {(row.fillShare * 100).toFixed(1)}%</span></div><div className="account-bar-track"><i style={{ width: `${Math.max(1, row.fillShare * 100)}%` }} /></div></div>)}</div><div className="account-percentiles">{(["p50", "p90", "p99"] as const).map(key => <span key={key}>{key.toUpperCase()} <b>{money(snapshot.tradeSizeDistribution.summary.percentiles[key])}</b></span>)}</div><p className="table-caption">{snapshot.tradeSizeDistribution.warning}</p></section>
      </div>
      <section className="panel account-panel"><div className="panel-head"><div><div className="panel-kicker">SOURCE DIRECTION LABEL CHANGES</div><h2>Position-direction transitions</h2></div><span className="account-unit">Up to 500 chronological changes</span></div>{snapshot.positionDirectionTransitions.length ? <div className="transition-list">{snapshot.positionDirectionTransitions.map((row, index) => <div key={`${row.timestamp}-${index}`}><time>{time(row.timestamp)}</time><span>{row.fromDirection ?? "Unknown"}</span><b>→</b><span>{row.toDirection ?? "Unknown"}</span></div>)}</div> : <div className="table-empty">No direction changes were observed.</div>}<p className="table-caption">These rows report changes in source direction labels; they do not establish account intent or a reconstructed position.</p></section>
      <section className="panel table-panel account-panel"><div className="panel-head"><div><div className="panel-kicker">LATEST FIRST</div><h2>Execution history</h2></div></div><div className="table-scroll"><table><thead><tr>{["Time (UTC)", "Market", "Side", "Direction", "Price", "Size", "Notional", "Realized PnL", "Fee", "Trade ID"].map(label => <th key={label}>{label}</th>)}</tr></thead><tbody>{snapshot.executionHistory.data.map((row, index) => <tr key={`${row.tradeId}-${index}`}><td className="mono">{time(row.timestamp)}</td><td>{row.market}</td><td>{row.side ?? "—"}</td><td>{row.direction ?? "—"}</td><td className="mono">{money(row.price)}</td><td className="mono">{row.size.toLocaleString()}</td><td className="mono">{money(row.notional)}</td><td className="mono">{money(row.realizedPnl)}</td><td className="mono">{money(row.fee)}</td><td className="mono">{row.tradeId}</td></tr>)}</tbody></table></div>{!snapshot.executionHistory.data.length && <div className="table-empty">No execution rows available.</div>}<div className="pagination"><span>{snapshot.executionHistory.data.length.toLocaleString()} rows loaded · {detail.warning}</span>{snapshot.executionHistory.hasMore && <button type="button" disabled={moreLoading} onClick={() => void loadMore()}>{moreLoading ? "Loading…" : "Load more"}</button>}</div></section>
      <section className="panel table-panel account-panel"><div className="panel-head"><div><div className="panel-kicker">LATEST FIRST</div><h2>Liquidation history</h2></div></div><div className="table-scroll"><table><thead><tr>{["Time (UTC)", "Market", "Direction", "Method", "Price", "Size", "Notional", "Realized PnL", "Trade ID"].map(label => <th key={label}>{label}</th>)}</tr></thead><tbody>{snapshot.liquidationHistory.map(row => <tr key={row.tradeId}><td className="mono">{time(row.timestamp)}</td><td>{row.market}</td><td>{row.direction}</td><td>{row.method ?? "—"}</td><td className="mono">{money(row.price)}</td><td className="mono">{row.size.toLocaleString()}</td><td className="mono">{money(row.notional)}</td><td className="mono">{money(row.realizedPnl)}</td><td className="mono">{row.tradeId}</td></tr>)}</tbody></table></div>{!snapshot.liquidationHistory.length && <div className="table-empty">No liquidation rows were observed for this address.</div>}</section>
    </>}
  </>;
}
