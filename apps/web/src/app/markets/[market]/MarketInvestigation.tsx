"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useEffect, useState, type FormEvent } from "react";
import { TradingChart } from "./TradingChart";
import { loadCandles, money, number, utc, type Candle, type Interval, type Investigation, type SeriesPoint, type Trade } from "./investigation-data";

type Line = { label: string; color: string; field: keyof Omit<SeriesPoint, "timestampMs">; factor?: number };
const green = "#46d6b0", red = "#e66d7c", gold = "#eab75e", blue = "#78a9ff";

function Panel({ title, caption, children }: { title: string; caption: string; children: React.ReactNode }) {
  return <section className="panel investigation-panel"><div className="panel-head"><div><div className="panel-kicker">MARKET RESEARCH</div><h2>{title}</h2></div></div>
    {children}<p className="table-caption">{caption}</p></section>;
}

function SeriesChart({ points, lines, unit, guides = [], includeZero = true }: { points: SeriesPoint[]; lines: Line[]; unit: string; guides?: { value: number; label: string }[]; includeZero?: boolean }) {
  const values = points.flatMap(p => lines.flatMap(l => p[l.field] == null ? [] : [p[l.field]! * (l.factor ?? 1)]));
  if (!points.length || !values.length) return <div className="table-empty">No observed values are available.</div>;
  const bounds = [...values, ...guides.map(g => g.value), ...(includeZero ? [0] : [])];
  const min = Math.min(...bounds), max = Math.max(...bounds), span = max - min || 1;
  const first = points[0].timestampMs, last = points[points.length - 1].timestampMs;
  const x = (ms: number) => 48 + (ms - first) / (last - first || 1) * 420;
  const y = (v: number) => 142 - (v - min) / span * 122;
  return <div className="investigation-visual">
    <svg viewBox="0 0 480 165" role="img" aria-label={lines.map(l => l.label).join(", ") + " over observed time, " + unit}>
      {[0, .5, 1].map(n => <g key={n}><line x1="48" x2="468" y1={20 + n * 122} y2={20 + n * 122} stroke="#263343" strokeDasharray="3 4" />
        <text x="43" y={23 + n * 122} textAnchor="end">{number(max - n * span, 2)}</text></g>)}
      {guides.map(g => <g key={g.label}><line x1="48" x2="468" y1={y(g.value)} y2={y(g.value)} stroke="#eab75e" strokeDasharray="5 4" />
        <text x="465" y={y(g.value) - 3} textAnchor="end">{g.label}</text></g>)}
      {lines.map(line => {
        const segments: string[][] = [];
        let segment: string[] = [], previous: number | null = null;
        for (const point of points) {
          const value = point[line.field];
          if (value == null || (previous !== null && point.timestampMs - previous > 300000)) {
            if (segment.length) segments.push(segment);
            segment = [];
          }
          if (value != null) segment.push(x(point.timestampMs) + "," + y(value * (line.factor ?? 1)));
          previous = point.timestampMs;
        }
        if (segment.length) segments.push(segment);
        return <g key={line.field}>{segments.map((segment, index) => <polyline key={index} points={segment.join(" ")} fill="none" stroke={line.color} strokeWidth="2" vectorEffect="non-scaling-stroke" />)}</g>;
      })}
    </svg>
    <div className="investigation-legend">{lines.map(l => <span key={l.field}><i style={{ background: l.color }} />{l.label}</span>)}<span>{unit}</span></div>
    <div className="chart-foot"><span>{utc(first)}</span><span>{utc(last)}</span></div>
  </div>;
}

function Histogram({ data }: { data: Investigation["histogram"] }) {
  const max = Math.max(1, ...data.map(d => d.trades));
  if (!data.length) return <div className="table-empty">No execution-size distribution is available.</div>;
  return <div className="investigation-bars">{data.map(d => <div key={d.index}>
    <span>{money(d.lower)}{d.upper === null ? "+" : " – " + money(d.upper)}</span>
    <i><b style={{ width: (d.trades / max * 100) + "%" }} /></i><strong>{number(d.trades, 0)}</strong>
  </div>)}</div>;
}

function TradeTable({ rows, liquidation = false }: { rows: Trade[]; liquidation?: boolean }) {
  if (!rows.length) return <div className="table-empty">No observed {liquidation ? "liquidation fills" : "executions"}.</div>;
  return <div className="investigation-table"><table><thead><tr><th>UTC</th><th>Price</th><th>Size</th><th>Notional</th><th>{liquidation ? "Direction" : "Side"}</th></tr></thead>
    <tbody>{rows.map((r, i) => <tr key={r.tradeId + "-" + i}><td>{utc(r.timestampMs)}</td><td>{number(r.price, 6)}</td><td>{number(r.size, 6)}</td><td>{money(r.notional)}</td><td>{r.direction ?? r.side ?? "Unknown"}</td></tr>)}</tbody></table></div>;
}

function ResearchPanels({ data }: { data: Investigation }) {
  const p = data.series, recovery = data.recovery;
  return <div className="investigation-grid">
    <Panel title="Rolling volatility" caption="Realized log-return volatility over complete 15- and 60-minute windows. Missing history remains unavailable.">
      <SeriesChart points={p} unit="%" lines={[{ label: "15m", color: green, field: "volatility15m", factor: 100 }, { label: "60m", color: blue, field: "volatility60m", factor: 100 }]} />
    </Panel>
    <Panel title="Drawdown curve" caption="Observed five-minute low relative to the running high.">
      <SeriesChart points={p} unit="%" lines={[{ label: "Drawdown", color: red, field: "drawdownPct" }]} />
    </Panel>
    <Panel title="Cumulative volume" caption="Cumulative observed execution quote notional, in USDC proxy units.">
      <SeriesChart points={p} unit="USDC" lines={[{ label: "Quote volume", color: green, field: "cumulativeQuoteVolume" }]} />
    </Panel>
    <Panel title="Buy / sell execution flow" caption="Source side B and A identify buy- and sell-initiated executions. Other labels remain unclassified.">
      <SeriesChart points={p} unit="USDC per 5m" lines={[{ label: "Buy", color: green, field: "buyNotional" }, { label: "Sell", color: red, field: "sellNotional" }, { label: "Unclassified", color: gold, field: "unclassifiedNotional" }]} />
    </Panel>
    <Panel title="Cumulative volume delta" caption="Cumulative buy minus sell initiated quote notional. Unclassified sides are excluded.">
      <SeriesChart points={p} unit="USDC" lines={[{ label: "CVD", color: blue, field: "cvdQuote" }]} />
    </Panel>
    <Panel title="Liquidation timeline" caption="Dedicated liquidation fills grouped into five-minute buckets by position direction.">
      <SeriesChart points={p} unit="USDC per 5m" lines={[{ label: "Long", color: red, field: "longLiquidationNotional" }, { label: "Short", color: green, field: "shortLiquidationNotional" }, { label: "Unknown", color: gold, field: "unknownLiquidationNotional" }]} />
    </Panel>
    <Panel title="Trade-size histogram" caption="Execution counts by configured quote-notional bucket."><Histogram data={data.histogram} /></Panel>
    <Panel title="Price recovery profile" caption="Recovery targets compare the first observed close with the event low. Milestones require a later close.">
      {recovery ? <><SeriesChart points={p} unit="Price" includeZero={false} guides={[
        ...(recovery.referencePrice == null ? [] : [{ value: recovery.referencePrice, label: "Reference" }]),
        ...(recovery.low == null ? [] : [{ value: recovery.low, label: "Low" }]),
      ]} lines={[{ label: "Observed close", color: green, field: "close" }]} />
        <div className="investigation-milestones"><span>Reference {number(recovery.referencePrice, 6)}</span><span>Low {number(recovery.low, 6)}</span>
          <span>Recovered {number(recovery.recoveredPct)}%</span>
          {([["25%", recovery.time25], ["50%", recovery.time50], ["75%", recovery.time75], ["100%", recovery.time100]] as const).map(([label, time]) =>
            <span key={label}>{label} · {time == null ? "Not reached" : utc(time)}</span>)}</div></> :
        <div className="table-empty">No recovery profile is available.</div>}
    </Panel>
    <Panel title="Largest executions" caption="Ranked by absolute price × size across canonical executions."><TradeTable rows={data.largestTrades} /></Panel>
    <Panel title="Largest liquidation fills" caption="Ranked dedicated liquidation fills. A fill is not necessarily a unique liquidation event."><TradeTable rows={data.largestLiquidations} liquidation /></Panel>
    <Panel title="Market participants" caption="Top 20 addresses by account-side turnover in this market. Addresses are pseudonymous source identifiers.">
      {data.participants.length ? <div className="investigation-table"><table><thead><tr><th>Address</th><th>Fills</th><th>Turnover</th><th>Realized PnL</th></tr></thead>
        <tbody>{data.participants.map(p => <tr key={p.address}><td><Link href={"/accounts/" + encodeURIComponent(p.address)} title={p.address}>{p.address.slice(0, 8)}…{p.address.slice(-6)}</Link></td>
          <td>{number(p.fillRows, 0)}</td><td>{money(p.turnover)}</td><td>{money(p.realizedPnl)}</td></tr>)}</tbody></table></div> :
        <div className="table-empty">No participant records are available.</div>}
    </Panel>
  </div>;
}

export function MarketInvestigation({ market }: { market: string }) {
  const router = useRouter();
  const [search, setSearch] = useState(market);
  const [research, setResearch] = useState<Investigation | null>(null);
  const [researchError, setResearchError] = useState("");
  const [interval, setInterval] = useState<Interval>("5m");
  const [candles, setCandles] = useState<Candle[]>([]);
  const [loading, setLoading] = useState(true);
  const [candleError, setCandleError] = useState("");

  useEffect(() => {
    const controller = new AbortController();
    void fetch("/api/markets/" + encodeURIComponent(market) + "/investigation", { signal: controller.signal, cache: "no-store" })
      .then(async response => { if (!response.ok) throw new Error("Market research is unavailable. Check the prepared data and API."); return await response.json() as Investigation; })
      .then(data => { if (!controller.signal.aborted) setResearch(data); })
      .catch(error => { if (!controller.signal.aborted) setResearchError(error instanceof Error ? error.message : "Market research is unavailable."); });
    return () => controller.abort();
  }, [market]);

  useEffect(() => {
    const controller = new AbortController();
    void loadCandles(market, interval, controller.signal)
      .then(data => { if (!controller.signal.aborted) setCandles(data); })
      .catch(error => { if (!controller.signal.aborted) setCandleError(error instanceof Error ? error.message : "Candle history is unavailable."); })
      .finally(() => { if (!controller.signal.aborted) setLoading(false); });
    return () => controller.abort();
  }, [market, interval]);

  function changeInterval(next: Interval) {
    if (next === interval) return;
    setLoading(true); setCandleError(""); setCandles([]); setInterval(next);
  }
  function openMarket(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const value = search.trim();
    if (value && value.length <= 64 && /^[a-zA-Z0-9:_/@.-]+$/.test(value)) router.push("/markets/" + encodeURIComponent(value));
  }

  return <>
    <div className="page-heading"><div><div className="eyebrow">MARKET INVESTIGATION <span>·</span> OCTOBER 10 UTC</div><h1>{market}</h1>
      <p className="subtitle">Observed execution, liquidity and participant activity</p></div><Link className="back-link" href="/markets">← Market explorer</Link></div>
    <form className="investigation-search" onSubmit={openMarket}><label>Market symbol <input value={search} onChange={e => setSearch(e.target.value)} maxLength={64} required /></label>
      <button type="submit">Open market</button></form>
    <TradingChart candles={candles} interval={interval} setInterval={changeInterval} research={research} loading={loading} error={candleError} />
    {researchError ? <p className="research-empty-note" role="alert">{researchError}</p> : research ?
      <><p className="table-caption">Observed coverage {utc(research.coverage.firstObservedMs)} to {utc(research.coverage.lastObservedMs)}. {research.provenance}</p>
        <ResearchPanels data={research} /></> : <p className="table-empty" role="status">Loading market research…</p>}
  </>;
}
