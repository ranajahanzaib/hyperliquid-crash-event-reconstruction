"use client";

import { FormEvent, useCallback, useEffect, useMemo, useState } from "react";

type Filters = { market: string; from: string; to: string; side: string; method: string; min: string; max: string; account: string };
type Summary = { fills: number; notional: number | null; accounts: number; markets: number; longNotional: number | null; shortNotional: number | null; marketNotional: number | null; backstopNotional: number | null; unknownMethodNotional: number | null; byMethod: { method: string; fills: number; notional: number }[]; topMarkets: { market: string; fills: number; notional: number }[]; topAccounts: { address: string; fills: number; notional: number }[]; warning: string };
type Point = { timestampMs: number; notional: number; longNotional?: number; shortNotional?: number; fills: number; cumulativeNotional?: number };
type HeatPoint = { timestampMs: number; market: string; notional: number; fills: number };
type ImpactPoint = HeatPoint & { priceChangePct: number | null };
type Row = { timestamp: string; market: string; account: string; direction: string; method: string | null; price: number; size: number; notional: number; realizedPnl: number | null };
type Distribution = { bucket: string; fills: number; notional: number; fillShare: number; notionalShare: number }[];
type Payload<T> = { data: T; error?: string; warning?: string };
type LoadedData = { summary: Summary; timeline: Point[]; heatmap: HeatPoint[]; impact: ImpactPoint[]; distribution: Distribution; rows: Row[] };

const blank: Filters = { market: "", from: "", to: "", side: "", method: "", min: "", max: "", account: "" };
const emptySummary: Summary = { fills: 0, notional: 0, accounts: 0, markets: 0, longNotional: 0, shortNotional: 0, marketNotional: 0, backstopNotional: 0, unknownMethodNotional: 0, byMethod: [], topMarkets: [], topAccounts: [], warning: "" };
const money = (n: number) => n >= 1e9 ? `$${(n / 1e9).toFixed(2)}B` : n >= 1e6 ? `$${(n / 1e6).toFixed(1)}M` : `$${n.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
const pct = (a: number, b: number) => b ? `${(a / b * 100).toFixed(1)}%` : "—";
const intervalLabel = (ms: number) => new Date(ms).toISOString().replace("T", " ").slice(0, 16) + " UTC";

function filterParams(filters: Filters) {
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

async function request<T>(resource: string, params = new URLSearchParams()): Promise<T> {
  const query = new URLSearchParams(params);
  query.set("resource", resource);
  const response = await fetch(`/api/liquidations?${query}`, { cache: "no-store" });
  const body = await response.json();
  if (!response.ok) throw new Error(body.error ?? `Request failed (${response.status}).`);
  return body as T;
}

async function fetchAll(active: Filters, interval: number | null): Promise<LoadedData> {
  const params = filterParams(active), rowsParams = filterParams(active);
  rowsParams.set("limit", "500");
  if (interval !== null) { rowsParams.set("from_ms", String(interval)); rowsParams.set("to_ms", String(interval + 300_000)); }
  const [summary, timeline, heatmap, impact, distribution, rows] = await Promise.all([
    request<Summary>("summary", params), request<Payload<Point[]>>("timeline", params),
    request<Payload<HeatPoint[]>>("heatmap", params), request<Payload<ImpactPoint[]>>("impact", params),
    request<{ buckets: Distribution }>("distribution", params), request<Payload<Row[]>>("fills", rowsParams),
  ]);
  return { summary, timeline: timeline.data ?? [], heatmap: heatmap.data ?? [], impact: impact.data ?? [], distribution: distribution.buckets ?? [], rows: rows.data ?? [] };
}

function Timeline({ points, selected, onSelect }: { points: Point[]; selected: number | null; onSelect: (time: number) => void }) {
  if (!points.length) return <div className="chart-empty"><b>No liquidation intervals match these filters.</b><p>Adjust the filters or prepare the canonical dataset.</p></div>;
  const max = Math.max(...points.map(p => p.notional), 1), width = 1000, height = 190, pad = 8, slot = (width - pad * 2) / points.length;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`Five-minute liquidation notional, ${points.length} observed intervals`} className="liquidation-chart">
    {[0, .5, 1].map(f => <g key={f}><line x1={pad} x2={width - pad} y1={height - 26 - f * 142} y2={height - 26 - f * 142} stroke="#263343" strokeDasharray="3 6"/><text x={width - pad} y={height - 30 - f * 142} fill="#8a99ad" textAnchor="end" fontSize="10">{money(max * f)}</text></g>)}
    {points.map((p, i) => { const h = p.notional / max * 142, x = pad + i * slot; return <rect key={p.timestampMs} x={x} y={height - 26 - h} width={Math.max(slot - 1, 1)} height={Math.max(h, 1)} fill="#e66d7c" stroke={selected === p.timestampMs ? "#fff" : "none"} strokeWidth="2" role="button" tabIndex={0} aria-label={`Select ${intervalLabel(p.timestampMs)}; ${money(p.notional)} across ${p.fills} fills`} onClick={() => onSelect(p.timestampMs)} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") onSelect(p.timestampMs); }}><title>{intervalLabel(p.timestampMs)} · {money(p.notional)} · {p.fills.toLocaleString()} fills. Select interval.</title></rect>; })}
  </svg><div className="chart-foot"><span>{intervalLabel(points[0].timestampMs)}</span><span>Five-minute UTC buckets · select a bucket to sync views</span><span>{intervalLabel(points.at(-1)!.timestampMs)}</span></div></div>;
}

function SideTimeline({ points, selected, onSelect }: { points: Point[]; selected: number | null; onSelect: (time: number) => void }) {
  if (!points.length) return null;
  const max = Math.max(...points.flatMap(p => [p.longNotional ?? 0, p.shortNotional ?? 0]), 1), width = 1000, height = 170, pad = 8, mid = 82, slot = (width - pad * 2) / points.length;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Long and short position liquidation notional by five-minute interval" className="liquidation-chart"><line x1={pad} x2={width - pad} y1={mid} y2={mid} stroke="#647386"/>
    {points.map((p, i) => { const x = pad + i * slot, hLong = (p.longNotional ?? 0) / max * 65, hShort = (p.shortNotional ?? 0) / max * 65; return <g key={p.timestampMs} role="button" tabIndex={0} aria-label={`Select ${intervalLabel(p.timestampMs)}`} onClick={() => onSelect(p.timestampMs)} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") onSelect(p.timestampMs); }}><rect x={x} y={mid - hLong} width={Math.max(slot - 1, 1)} height={Math.max(hLong, 1)} fill="#e66d7c" stroke={selected === p.timestampMs ? "#fff" : "none"}><title>{intervalLabel(p.timestampMs)} · long position {money(p.longNotional ?? 0)}</title></rect><rect x={x} y={mid} width={Math.max(slot - 1, 1)} height={Math.max(hShort, 1)} fill="#46d6b0" stroke={selected === p.timestampMs ? "#fff" : "none"}><title>{intervalLabel(p.timestampMs)} · short position {money(p.shortNotional ?? 0)}</title></rect></g>; })}
  </svg><div className="chart-legend"><span><i className="legend-line" style={{ background: "#e66d7c" }}/> Long position notional</span><span><i className="legend-line" style={{ background: "#46d6b0" }}/> Short position notional</span></div></div>;
}

function CumulativeTimeline({ points, selected, onSelect }: { points: Point[]; selected: number | null; onSelect: (time: number) => void }) {
  if (!points.length) return null;
  const width = 1000, height = 140, pad = 10, topPad = 24, max = points.at(-1)!.cumulativeNotional || 1;
  const xy = (p: Point, i: number) => [pad + i * (width - pad * 2) / Math.max(points.length - 1, 1), height - pad - (p.cumulativeNotional ?? 0) / max * (height - pad - topPad)];
  const path = points.map((p, i) => { const [x, y] = xy(p, i); return `${i ? "L" : "M"}${x},${y}`; }).join(" ");
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Cumulative liquidation notional by selected interval" className="liquidation-chart"><line x1={pad} x2={width - pad} y1={height - pad} y2={height - pad} stroke="#263343"/><path d={path} fill="none" stroke="#eab75e" strokeWidth="2" vectorEffect="non-scaling-stroke"/><text x={width - pad} y={14} fill="#eab75e" textAnchor="end" fontSize="10">{money(max)}</text>{points.map((p, i) => { const [x, y] = xy(p, i); return <circle key={p.timestampMs} cx={x} cy={y} r={selected === p.timestampMs ? 5 : 3} fill={selected === p.timestampMs ? "#fff" : "#eab75e"} role="button" tabIndex={0} aria-label={`Select ${intervalLabel(p.timestampMs)}`} onClick={() => onSelect(p.timestampMs)} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") onSelect(p.timestampMs); }}><title>{intervalLabel(p.timestampMs)} · cumulative {money(p.cumulativeNotional ?? 0)}</title></circle>; })}</svg></div>;
}

function Heatmap({ points, selected, onSelect }: { points: HeatPoint[]; selected: number | null; onSelect: (time: number) => void }) {
  const times = useMemo(() => [...new Set(points.map(p => p.timestampMs))].sort((a, b) => a - b), [points]);
  const markets = useMemo(() => [...new Set(points.map(p => p.market))].sort((a, b) => points.filter(x => x.market === b).reduce((n, x) => n + x.notional, 0) - points.filter(x => x.market === a).reduce((n, x) => n + x.notional, 0)), [points]);
  if (!times.length || !markets.length) return <div className="chart-empty"><b>Market heatmap unavailable for this selection.</b></div>;
  const values = new Map(points.map(p => [`${p.timestampMs}:${p.market}`, p]));
  const max = Math.max(...points.map(p => p.notional), 1), cellW = 900 / times.length, rowH = 22, labelW = 90, height = Math.max(70, markets.length * rowH + 12);
  return <div className="chart-scroll"><svg viewBox={`0 0 ${labelW + 910} ${height}`} role="img" aria-label={`Liquidation notional heatmap for ${markets.length} markets across ${times.length} intervals`} className="liq-heatmap">{markets.map((market, row) => <g key={market}><text x={labelW - 8} y={row * rowH + 16} fill="#b8c4d1" textAnchor="end" fontSize="10">{market}</text>{times.map((time, col) => { const p = values.get(`${time}:${market}`); const intensity = p ? .16 + .84 * p.notional / max : 0; return <rect key={time} x={labelW + col * cellW} y={row * rowH + 2} width={Math.max(cellW - 1, 1)} height={rowH - 3} rx="1" fill={p ? `rgba(230,109,124,${intensity})` : "#17212d"} stroke={selected === time ? "#fff" : "none"} strokeWidth="2" role="button" tabIndex={p ? 0 : -1} aria-label={p ? `${market}, ${intervalLabel(time)}, ${money(p.notional)}, ${p.fills} fills` : `${market}, ${intervalLabel(time)}, no observed fills`} onClick={() => p && onSelect(time)} onKeyDown={e => { if (p && (e.key === "Enter" || e.key === " ")) onSelect(time); }}><title>{market} · {intervalLabel(time)} · {p ? `${money(p.notional)} · ${p.fills} fills` : "No observed fills"}</title></rect>; })}</g>)}</svg><div className="chart-foot"><span>{intervalLabel(times[0])}</span><span>Market by observed five-minute UTC bucket</span><span>{intervalLabel(times.at(-1)!)}</span></div></div>;
}

function DistributionChart({ buckets }: { buckets: Distribution }) {
  if (!buckets?.length) return <div className="chart-empty"><b>Distribution unavailable.</b></div>;
  const max = Math.max(...buckets.map(b => b.fills), 1), width = 700, height = 220, plotH = 155, slot = width / buckets.length;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Liquidation fill size distribution by notional range" className="liq-distribution">{buckets.map((b, i) => { const h = b.fills / max * plotH, x = i * slot + 9; return <g key={b.bucket}><rect x={x} y={plotH - h + 8} width={slot - 18} height={Math.max(h, 1)} fill="#eab75e"><title>{b.bucket}: {b.fills} fills, {money(b.notional)}, {pct(b.fills, buckets.reduce((n, x) => n + x.fills, 0))} of fills</title></rect><text x={i * slot + slot / 2} y={plotH + 27} fill="#a5b1c2" textAnchor="middle" fontSize="9">{b.bucket.replace(" and above", "+").replace("Below ", "< ")}</text><text x={i * slot + slot / 2} y={plotH - h + 2} fill="#d7e0e8" textAnchor="middle" fontSize="9">{b.fills}</text></g>; })}</svg></div>;
}

function ImpactChart({ points, selected, onSelect }: { points: ImpactPoint[]; selected: number | null; onSelect: (time: number) => void }) {
  const data = points.filter(p => p.priceChangePct !== null);
  if (!data.length) return <div className="chart-empty"><b>Execution price change unavailable.</b><p>No matching five-minute buckets have observed market execution prices.</p></div>;
  const maxX = Math.max(...data.map(p => Math.abs(p.priceChangePct ?? 0)), .01), maxY = Math.max(...data.map(p => p.notional), 1), width = 1000, height = 245, pad = 36, mid = width / 2;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Five-minute liquidation notional versus same-bucket execution price movement" className="liq-impact"><line x1={mid} x2={mid} y1={pad} y2={height - pad} stroke="#425064" strokeDasharray="4 5"/><line x1={pad} x2={width - pad} y1={height - pad} y2={height - pad} stroke="#425064"/><text x={pad} y={height - 10} fill="#8a99ad" fontSize="10" textAnchor="start">−{maxX.toFixed(2)}%</text><text x={mid} y={height - 10} fill="#8a99ad" fontSize="10" textAnchor="middle">0%</text><text x={width - pad} y={height - 10} fill="#8a99ad" fontSize="10" textAnchor="end">+{maxX.toFixed(2)}%</text>{data.map(p => { const x = mid + (p.priceChangePct ?? 0) / maxX * (width / 2 - pad), y = height - pad - p.notional / maxY * (height - pad * 2); return <circle key={`${p.timestampMs}:${p.market}`} cx={x} cy={y} r={selected === p.timestampMs ? 7 : 4} fill={(p.priceChangePct ?? 0) < 0 ? "#e66d7c" : "#46d6b0"} stroke={selected === p.timestampMs ? "#fff" : "#090d14"} strokeWidth="2" role="button" tabIndex={0} aria-label={`Select ${p.market} ${intervalLabel(p.timestampMs)}, price move ${(p.priceChangePct ?? 0).toFixed(3)} percent, liquidation notional ${money(p.notional)}`} onClick={() => onSelect(p.timestampMs)} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") onSelect(p.timestampMs); }}><title>{p.market} · {intervalLabel(p.timestampMs)} · {(p.priceChangePct ?? 0).toFixed(3)}% execution move · {money(p.notional)} liquidation notional</title></circle>; })}</svg><div className="chart-legend"><span>Horizontal: first-to-last execution price change in bucket</span><span>Vertical: liquidation notional · each point is one market and interval</span></div></div>;
}

export function LiquidationExplorer() {
  const [filters, setFilters] = useState(blank), [markets, setMarkets] = useState<string[]>([]), [summary, setSummary] = useState<Summary>(emptySummary), [timeline, setTimeline] = useState<Point[]>([]), [heatmap, setHeatmap] = useState<HeatPoint[]>([]), [impact, setImpact] = useState<ImpactPoint[]>([]), [distribution, setDistribution] = useState<Distribution>([]), [rows, setRows] = useState<Row[]>([]), [selected, setSelected] = useState<number | null>(null), [loading, setLoading] = useState(true), [error, setError] = useState(""), [ready, setReady] = useState(false);

  const loadRows = useCallback(async (active: Filters, interval: number | null) => {
    const params = filterParams(active);
    params.set("limit", "500");
    if (interval !== null) { params.set("from_ms", String(interval)); params.set("to_ms", String(interval + 300_000)); }
    const result = await request<Payload<Row[]>>("fills", params);
    setRows(result.data ?? []);
  }, []);

  const loadAll = useCallback(async (active: Filters, interval: number | null) => {
    try {
      const data = await fetchAll(active, interval);
      setSummary(data.summary); setTimeline(data.timeline); setHeatmap(data.heatmap); setImpact(data.impact); setDistribution(data.distribution); setRows(data.rows);
    } catch (e) { setError(e instanceof Error ? e.message : "Unable to load liquidation data."); setSummary(emptySummary); setTimeline([]); setHeatmap([]); setImpact([]); setDistribution([]); setRows([]); }
    finally { setLoading(false); setReady(true); }
  }, []);

  useEffect(() => {
    let current = true;
    void fetchAll(blank, null).then(data => {
      if (!current) return;
      setSummary(data.summary); setTimeline(data.timeline); setHeatmap(data.heatmap); setImpact(data.impact); setDistribution(data.distribution); setRows(data.rows); setLoading(false); setReady(true);
    }).catch(e => {
      if (!current) return;
      setError(e instanceof Error ? e.message : "Unable to load liquidation data."); setSummary(emptySummary); setTimeline([]); setHeatmap([]); setImpact([]); setDistribution([]); setRows([]); setLoading(false); setReady(true);
    });
    void request<Payload<{ market: string }[]>>("markets", new URLSearchParams({ limit: "500" })).then(result => { if (current) setMarkets(result.data.map(x => x.market)); }).catch(() => { if (current) setMarkets([]); });
    return () => { current = false; };
  }, []);

  const chooseInterval = useCallback((time: number) => {
    setSelected(time);
    void loadRows(filters, time).catch(e => setError(e instanceof Error ? e.message : "Unable to load selected interval."));
  }, [filters, loadRows]);

  function submit(e: FormEvent<HTMLFormElement>) { e.preventDefault(); setLoading(true); setError(""); setSelected(null); void loadAll(filters, null); }
  function reset() { setFilters(blank); setLoading(true); setError(""); setSelected(null); void loadAll(blank, null); }

  const totalLong = summary.longNotional ?? 0, totalShort = summary.shortNotional ?? 0;
  const activeFilterCount = Object.values(filters).filter(Boolean).length;
  const selectedLabel = selected === null ? "All matching intervals" : intervalLabel(selected);
  const selectedMarket = filters.market || "All selected markets";
  const methodTotal = useMemo(() => summary.byMethod.reduce((n, item) => n + item.notional, 0), [summary.byMethod]);

  return <>
    <div className="coverage-line"><span className="coverage-pill"><i/> {loading ? "UPDATING SELECTION" : ready ? "FILTERED CANONICAL DATA" : "LOADING"}</span><span>5-minute UTC aggregation</span><span className="coverage-divider"/><span>Rows are fills, not unique liquidation events</span></div>
    <section className="panel liq-filter-panel" aria-label="Liquidation filters"><div className="panel-head"><div><div className="panel-kicker">SELECTION CONTROLS</div><h2>Filter liquidation records</h2></div><span className="unit-tag">{activeFilterCount} active</span></div>
      <form className="liq-filters" onSubmit={submit}>
        <label>Market<select value={filters.market} onChange={e => setFilters({ ...filters, market: e.target.value })}><option value="">All markets</option>{markets.map(m => <option key={m} value={m}>{m}</option>)}</select></label>
        <label>From date · UTC<input type="date" value={filters.from} onChange={e => setFilters({ ...filters, from: e.target.value })}/></label>
        <label>Through date · UTC<input type="date" value={filters.to} onChange={e => setFilters({ ...filters, to: e.target.value })}/></label>
        <label>Position side<select value={filters.side} onChange={e => setFilters({ ...filters, side: e.target.value })}><option value="">All sides</option><option value="long">Long</option><option value="short">Short</option><option value="unknown">Unknown</option></select></label>
        <label>Liquidation method<select value={filters.method} onChange={e => setFilters({ ...filters, method: e.target.value })}><option value="">All methods</option><option value="market">Market execution</option><option value="backstop">Backstop</option><option value="unknown">Unknown</option></select></label>
        <label>Min notional · USDC<input inputMode="decimal" type="number" min="0" step="any" placeholder="No minimum" value={filters.min} onChange={e => setFilters({ ...filters, min: e.target.value })}/></label>
        <label>Max notional · USDC<input inputMode="decimal" type="number" min="0" step="any" placeholder="No maximum" value={filters.max} onChange={e => setFilters({ ...filters, max: e.target.value })}/></label>
        <label className="liq-account-filter">Account address<input spellCheck={false} placeholder="0x… full address" value={filters.account} onChange={e => setFilters({ ...filters, account: e.target.value })}/></label>
        <div className="liq-filter-actions"><button type="submit" disabled={loading}>Apply filters</button><button type="button" className="secondary-button" onClick={reset} disabled={!activeFilterCount && selected === null}>Reset</button></div>
      </form>{error && <p className="liq-error" role="alert">{error}</p>}
    </section>

    <section className="liq-kpis" aria-label="Filtered liquidation summary">
      <article><span>LIQUIDATION NOTIONAL</span><b>{money(summary.notional ?? 0)}</b><small>{summary.fills.toLocaleString()} observed fills</small></article>
      <article><span>LIQUIDATED ACCOUNTS</span><b>{summary.accounts.toLocaleString()}</b><small>{summary.markets} markets in selection</small></article>
      <article><span>LONG POSITION NOTIONAL</span><b className="negative-text">{money(totalLong)}</b><small>{pct(totalLong, summary.notional ?? 0)} of classified total</small></article>
      <article><span>SHORT POSITION NOTIONAL</span><b className="positive-text">{money(totalShort)}</b><small>{pct(totalShort, summary.notional ?? 0)} of classified total</small></article>
    </section>

    <section className="panel chart-panel liq-timeline"><div className="panel-head"><div><div className="panel-kicker">OBSERVED INTENSITY <span>·</span> FIVE MINUTES</div><h2>Liquidation notional over time</h2></div><span className="unit-tag">USDC PROXY / 5M</span></div><Timeline points={timeline} selected={selected} onSelect={chooseInterval}/>
      <div className="liq-subchart"><div className="panel-kicker">POSITION SIDE <span>·</span> LONG ABOVE / SHORT BELOW</div><SideTimeline points={timeline} selected={selected} onSelect={chooseInterval}/></div>
      <div className="liq-subchart"><div className="panel-kicker">CUMULATIVE FILL NOTIONAL</div><CumulativeTimeline points={timeline} selected={selected} onSelect={chooseInterval}/></div>
      <p className="table-caption">Bars show observed fill notional by five-minute UTC bucket. Select a bucket in any time chart to sync the table. Empty buckets are omitted; unknown side values remain unclassified.</p>
    </section>

    <section className="panel chart-panel liq-heatmap-panel"><div className="panel-head"><div><div className="panel-kicker">MARKET BY TIME <span>·</span> TOP 20</div><h2>Liquidation intensity heatmap</h2></div><span className="unit-tag">{selectedMarket}</span></div><Heatmap points={heatmap} selected={selected} onSelect={chooseInterval}/><p className="table-caption">Color intensity represents liquidation notional per observed five-minute bucket. Select a cell to sync the selected interval.</p></section>

    <div className="lower-grid liq-lower"><section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">FILL SIZE</div><h2>Liquidation size distribution</h2></div></div><DistributionChart buckets={distribution}/><p className="table-caption">Buckets classify absolute price × size notional. Percentiles describe observed fills and are retrospective.</p></section>
      <section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">PRICE RESPONSE <span>·</span> {selectedMarket}</div><h2>Liquidation intensity vs price movement</h2></div></div><ImpactChart points={impact} selected={selected} onSelect={chooseInterval}/><p className="table-caption">Price movement is first-to-last observed market execution within each five-minute bucket. Association is descriptive and does not imply causation.</p></section></div>

    <div className="lower-grid liq-lower"><section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">LIQUIDATION METHOD</div><h2>Market execution vs backstop</h2></div></div><div className="liq-breakdown">{summary.byMethod.map(m => <div key={m.method}><div><b>{m.method}</b><span>{m.fills.toLocaleString()} fills · {money(m.notional)}</span></div><div className="liq-track"><i style={{ width: `${methodTotal ? m.notional / methodTotal * 100 : 0}%` }}/></div></div>)}</div><p className="table-caption">Market liquidations are exchange executions. Backstop transfers remain in liquidation analytics but are excluded from reconstructed market candles.</p></section>
      <section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">MARKET CONCENTRATION</div><h2>Largest observed markets</h2></div></div><div className="liq-rank">{summary.topMarkets.slice(0, 6).map((m, i) => <div key={m.market}><span className="window-index">{String(i + 1).padStart(2, "0")}</span><b>{m.market}</b><small>{m.fills.toLocaleString()} fills</small><strong>{money(m.notional)}</strong></div>)}</div></section></div>

    <section className="panel event-panel liq-accounts"><div className="panel-head"><div><div className="panel-kicker">ACCOUNT CONCENTRATION</div><h2>Largest observed liquidation fill totals</h2></div></div><div className="liq-rank">{summary.topAccounts.slice(0, 6).map((a, i) => <div key={a.address}><span className="window-index">{String(i + 1).padStart(2, "0")}</span><code>{a.address.slice(0, 8)}…{a.address.slice(-6)}</code><small>{a.fills.toLocaleString()} fills</small><strong>{money(a.notional)}</strong></div>)}</div><p className="table-caption">Address-level concentration describes source records; it does not identify account owners or imply causation.</p></section>

    <section className="panel table-panel"><div className="panel-head liq-table-head"><div><div className="panel-kicker">FILL-LEVEL RECORDS</div><h2>Largest observed liquidation fills</h2></div><span className="unit-tag">{selectedLabel}</span></div><div className="table-scroll"><table><thead><tr><th>UTC timestamp</th><th>Market</th><th>Account</th><th>Position direction</th><th>Method</th><th>Price</th><th>Notional proxy</th></tr></thead><tbody>{rows.map((x, i) => <tr key={`${x.market}-${x.timestamp}-${i}`} onClick={() => chooseInterval(Date.parse(`${x.timestamp.replace(" ", "T")}Z`) - (Date.parse(`${x.timestamp.replace(" ", "T")}Z`) % 300_000))}><td className="mono">{x.timestamp.replace("T", " ").slice(0, 19)}</td><td className="market-name">{x.market}</td><td className="mono">{x.account.slice(0, 7)}…{x.account.slice(-5)}</td><td>{x.direction}</td><td>{x.method ?? "Unknown"}</td><td className="mono">{x.price.toPrecision(6)}</td><td className="mono negative-text">${x.notional.toLocaleString(undefined, { maximumFractionDigits: 0 })}</td></tr>)}</tbody></table></div>{!rows.length && <div className="table-empty">{ready ? "No liquidation fills match this selection." : "Loading liquidation fills…"}</div>}<p className="table-caption">{rows.length.toLocaleString()} largest matching fills shown (API maximum 500). Click a row to synchronize charts to its interval. {selected !== null && <button type="button" className="clear-interval" onClick={() => { setSelected(null); void loadAll(filters, null); }}>Clear interval selection</button>}</p></section>
    {summary.warning && <p className="table-caption">{summary.warning} Unknown side or method values remain unclassified.</p>}
  </>;
}
