"use client";

import { useVirtualizer } from "@tanstack/react-virtual";
import { FormEvent, useEffect, useMemo, useRef, useState } from "react";

type Filters = { market: string; from: string; to: string; side: string; min: string; max: string };
type Trade = { timestamp: string; market: string; side: string | null; price: number; size: number; notional: number; tradeId: string; threshold?: number };
type FlowSide = { side: string; trades: number; notional: number };
type FlowBucket = { timestampMs: number; sides: FlowSide[] };
type Bucket = { bucket: string; trades: number; notional: number; tradeShare: number; notionalShare: number };
type Distribution = { summary: { trades: number; notional: number | null; largest: number | null; percentiles: { p50: number | null; p90: number | null; p99: number | null } }; buckets: Bucket[] };
type Market = { market: string; trades: number; quoteNotional: number; returnPct: number; liquidationNotional: number };
type TradeResponse = { data: Trade[]; count: number; limit: number; offset: number; hasMore: boolean };
type LargeResponse = TradeResponse & { thresholdMode: string; thresholdValue: number; threshold: number | null };
type Snapshot = { tape: TradeResponse; distribution: Distribution; flow: { data: FlowBucket[] }; large: LargeResponse };

const emptyFilters: Filters = { market: "", from: "", to: "", side: "", min: "", max: "" };
const emptyTrades: Trade[] = [];
const emptyFlow: FlowBucket[] = [];
const money = (n: number) => n >= 1e9 ? `$${(n / 1e9).toFixed(2)}B` : n >= 1e6 ? `$${(n / 1e6).toFixed(1)}M` : `$${n.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
const maybeMoney = (value: number | null | undefined) => value === null || value === undefined ? "—" : money(value);
const timeLabel = (ms: number) => new Date(ms).toISOString().replace("T", " ").slice(0, 16) + " UTC";
const sideColors = ["#46d6b0", "#e66d7c", "#eab75e", "#8eb3ff", "#c294f5", "#a6b6c8"];

function queryParams(filters: Filters) {
  const params = new URLSearchParams();
  if (filters.market) params.set("market", filters.market);
  if (filters.from) params.set("from_ms", String(Date.parse(`${filters.from}T00:00:00Z`)));
  if (filters.to) params.set("to_ms", String(Date.parse(`${filters.to}T00:00:00Z`) + 86_400_000));
  if (filters.side) params.set("side", filters.side);
  if (filters.min) params.set("min_notional", filters.min);
  if (filters.max) params.set("max_notional", filters.max);
  return params;
}

async function request<T>(resource: string, params = new URLSearchParams()): Promise<T> {
  const query = new URLSearchParams(params);
  query.set("resource", resource);
  const response = await fetch(`/api/trades?${query}`, { cache: "no-store" });
  const body = await response.json();
  if (!response.ok) throw new Error(body.error ?? `Request failed (${response.status}).`);
  return body as T;
}

async function fetchSnapshot(filters: Filters, thresholdMode: string, thresholdValue: string): Promise<Snapshot> {
  const params = queryParams(filters), tapeParams = queryParams(filters), largeParams = queryParams(filters);
  tapeParams.set("limit", "500");
  largeParams.set("limit", "100");
  largeParams.set("threshold_mode", thresholdMode);
  largeParams.set("threshold_value", thresholdValue);
  const [tape, distribution, flow, large] = await Promise.all([
    request<TradeResponse>("trades", tapeParams), request<Distribution>("distribution", params),
    request<{ data: FlowBucket[] }>("flow", params), request<LargeResponse>("large", largeParams),
  ]);
  return { tape, distribution, flow, large };
}

function DistributionChart({ data }: { data: Bucket[] }) {
  const max = Math.max(1, ...data.map(item => item.trades)), width = 840, height = 230, plotHeight = 160, slot = width / Math.max(data.length, 1);
  if (!data.length) return <div className="chart-empty"><b>Trade-size distribution unavailable.</b></div>;
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Trade notional distribution by size bucket" className="trade-bars">{data.map((item, i) => { const barHeight = item.trades / max * plotHeight, x = i * slot + 10; return <g key={item.bucket}><rect x={x} y={plotHeight - barHeight + 7} width={slot - 20} height={Math.max(barHeight, 1)} fill="#8eb3ff"><title>{item.bucket}: {item.trades.toLocaleString()} trades, {money(item.notional)}, {(item.tradeShare * 100).toFixed(2)}% of trades</title></rect><text x={i * slot + slot / 2} y={plotHeight + 27} fill="#a5b1c2" textAnchor="middle" fontSize="10">{item.bucket.replace(" and above", "+").replace("Below ", "< ")}</text><text x={i * slot + slot / 2} y={plotHeight - barHeight + 1} fill="#dce5ef" textAnchor="middle" fontSize="9">{item.trades.toLocaleString()}</text></g>; })}</svg></div>;
}

function FlowCharts({ buckets }: { buckets: FlowBucket[] }) {
  if (!buckets.length) return <div className="chart-empty"><b>No execution buckets match these filters.</b></div>;
  const totals = buckets.map(bucket => bucket.sides.reduce((sum, side) => sum + side.trades, 0));
  const maxTrades = Math.max(1, ...totals), width = 1000, height = 180, pad = 10, slot = (width - pad * 2) / buckets.length;
  const series = [...new Set(buckets.flatMap(bucket => bucket.sides.map(side => side.side)))].sort();
  const cumulative = new Map(series.map(side => [side, 0]));
  const cumulativePoints = new Map(series.map(side => [side, [] as number[]]));
  for (const bucket of buckets) {
    const values = new Map(bucket.sides.map(side => [side.side, side.notional]));
    for (const side of series) { cumulative.set(side, (cumulative.get(side) ?? 0) + (values.get(side) ?? 0)); cumulativePoints.get(side)!.push(cumulative.get(side)!); }
  }
  const maxCumulative = Math.max(1, ...[...cumulativePoints.values()].flat());
  const paths = series.map(side => ({ side, points: cumulativePoints.get(side)!, color: sideColors[series.indexOf(side) % sideColors.length] }));
  return <>
    <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Execution count intensity by five-minute interval" className="trade-bars">{[0, .5, 1].map(f => <g key={f}><line x1={pad} x2={width-pad} y1={height-20-f*130} y2={height-20-f*130} stroke="#263343" strokeDasharray="3 6"/><text x={width-pad} y={height-23-f*130} textAnchor="end" fill="#8a99ad" fontSize="10">{Math.round(maxTrades*f)}</text></g>)}{buckets.map((bucket,i)=>{const h=totals[i]/maxTrades*130,x=pad+i*slot;return <rect key={bucket.timestampMs} x={x} y={height-20-h} width={Math.max(slot-1,1)} height={Math.max(h,1)} fill="#8eb3ff"><title>{timeLabel(bucket.timestampMs)} · {totals[i].toLocaleString()} executions · {money(bucket.sides.reduce((n,s)=>n+s.notional,0))}</title></rect>;})}</svg><div className="chart-foot"><span>{timeLabel(buckets[0].timestampMs)}</span><span>Execution intensity · observed 5-minute UTC buckets</span><span>{timeLabel(buckets.at(-1)!.timestampMs)}</span></div></div>
    <div className="trade-flow-cumulative"><div className="panel-kicker">CUMULATIVE FLOW <span>·</span> RAW SOURCE SIDE</div><div className="chart-scroll"><svg viewBox={`0 0 ${width} 190`} role="img" aria-label="Cumulative execution notional for each raw source-side value" className="trade-cumulative"><line x1={pad} x2={width-pad} y1="168" y2="168" stroke="#263343"/>{paths.map(path=>{const d=path.points.map((value,i)=>`${i?"L":"M"}${pad+i*(width-pad*2)/Math.max(path.points.length-1,1)},${168-value/maxCumulative*145}`).join(" ");return <g key={path.side}><path d={d} fill="none" stroke={path.color} strokeWidth="2" vectorEffect="non-scaling-stroke"/><title>{path.side} cumulative notional: {money(path.points.at(-1)??0)}</title></g>;})}</svg></div><div className="chart-legend">{paths.map(path=><span key={path.side}><i className="legend-line" style={{background:path.color}}/>{path.side}: {money(path.points.at(-1)??0)}</span>)}</div></div>
  </>;
}

function PriceVolumeScatter({ trades }: { trades: Trade[] }) {
  if (!trades.length) return <div className="chart-empty"><b>No matching executions to plot.</b></div>;
  const width = 820, height = 290, pad = 42, minPrice = Math.min(...trades.map(t=>t.price)), maxPrice = Math.max(...trades.map(t=>t.price)), spanPrice = maxPrice-minPrice || 1, maxVolume = Math.max(1,...trades.map(t=>Math.log10(t.notional+1)));
  return <div className="chart-scroll"><svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`Price versus notional scatter plot for ${trades.length} matching executions`} className="trade-scatter"><line x1={pad} x2={width-pad} y1={height-pad} y2={height-pad} stroke="#506077"/><line x1={pad} x2={pad} y1={pad} y2={height-pad} stroke="#506077"/><text x={width/2} y={height-8} fill="#8a99ad" textAnchor="middle" fontSize="10">Execution price · {minPrice.toPrecision(5)}–{maxPrice.toPrecision(5)}</text><text x="13" y={height/2} fill="#8a99ad" textAnchor="middle" fontSize="10" transform={`rotate(-90 13 ${height/2})`}>Log₁₀ quote notional</text>{trades.map((trade,i)=>{const x=pad+(trade.price-minPrice)/spanPrice*(width-pad*2), y=height-pad-Math.log10(trade.notional+1)/maxVolume*(height-pad*2), color=trade.side?sideColors[[...new Set(trades.map(t=>t.side??"unknown"))].indexOf(trade.side)%sideColors.length]:"#a6b6c8";return <circle key={`${trade.tradeId}-${i}`} cx={x} cy={y} r="3" fill={color} fillOpacity=".72"><title>{trade.market} · {trade.side??"unknown source side"} · ${trade.price.toPrecision(6)} · ${trade.notional.toLocaleString()} notional</title></circle>;})}</svg><div className="chart-foot"><span>{trades.length} chronological executions loaded</span><span>Each point is one canonical market execution</span></div></div>;
}

export function TradeFlowExplorer() {
  const [filters,setFilters]=useState(emptyFilters),[markets,setMarkets]=useState<Market[]>([]),[sideOptions,setSideOptions]=useState<string[]>([]),[snapshot,setSnapshot]=useState<Snapshot|null>(null),[thresholdMode,setThresholdMode]=useState("fixed"),[thresholdValue,setThresholdValue]=useState("1000000"),[loading,setLoading]=useState(true),[loadingMore,setLoadingMore]=useState(false),[error,setError]=useState("");
  const scrollRef=useRef<HTMLDivElement>(null);
  const trades=snapshot?.tape.data??emptyTrades, flow=snapshot?.flow.data??emptyFlow, distribution=snapshot?.distribution, large=snapshot?.large;
  // TanStack Virtual measures the scroll window through its intentionally imperative hook API.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer=useVirtualizer({count:trades.length,getScrollElement:()=>scrollRef.current,estimateSize:()=>42,overscan:10});

  useEffect(()=>{
    let current=true;
    void fetchSnapshot(emptyFilters,"fixed","1000000").then(data=>{if(!current)return;setSnapshot(data);setSideOptions([...new Set(data.flow.data.flatMap(bucket=>bucket.sides.map(side=>side.side)))].sort());setLoading(false);}).catch(e=>{if(current){setError(e instanceof Error?e.message:"Unable to load trade data.");setLoading(false);}});
    void request<{data:Market[] }>("markets",new URLSearchParams({limit:"500"})).then(result=>{if(current)setMarkets(result.data);}).catch(()=>{if(current)setMarkets([]);});
    return()=>{current=false;};
  },[]);

  const sideTotals=useMemo(()=>{const totals=new Map<string,{trades:number;notional:number}>();for(const bucket of flow)for(const side of bucket.sides){const prev=totals.get(side.side)??{trades:0,notional:0};totals.set(side.side,{trades:prev.trades+side.trades,notional:prev.notional+side.notional});}return [...totals].sort((a,b)=>b[1].notional-a[1].notional);},[flow]);
  const rankedMarkets=useMemo(()=>[...markets].sort((a,b)=>b.quoteNotional-a.quoteNotional).slice(0,10),[markets]);

  async function applyFilters(next:Filters,mode=thresholdMode,value=thresholdValue){setLoading(true);setError("");try{const data=await fetchSnapshot(next,mode,value);setSnapshot(data);setFilters(next);setThresholdMode(mode);setThresholdValue(value);setSideOptions(current=>current.length?current:[...new Set(data.flow.data.flatMap(bucket=>bucket.sides.map(side=>side.side)))].sort());if(scrollRef.current)scrollRef.current.scrollTop=0;}catch(e){setError(e instanceof Error?e.message:"Unable to load trade data.");}finally{setLoading(false);}}
  function submit(e:FormEvent<HTMLFormElement>){e.preventDefault();void applyFilters(filters);}
  function reset(){setFilters(emptyFilters);setThresholdMode("fixed");setThresholdValue("1000000");void applyFilters(emptyFilters,"fixed","1000000");}
  async function loadMore(){if(!snapshot?.tape.hasMore)return;setLoadingMore(true);setError("");try{const params=queryParams(filters);params.set("limit","500");params.set("offset",String(trades.length));const page=await request<TradeResponse>("trades",params);setSnapshot(current=>current?{...current,tape:{...page,data:[...current.tape.data,...page.data]}}:current);}catch(e){setError(e instanceof Error?e.message:"Unable to load more executions.");}finally{setLoadingMore(false);}}

  const thresholdDefinition=thresholdMode==="fixed"?"Absolute quote-notional proxy threshold.":thresholdMode==="market_percentile"?"Selects the percentile independently within each market.":thresholdMode==="global_percentile"?"Selects the percentile across all matching executions.":"Multiplies the median notional of the matching executions.";
  const virtualRows=virtualizer.getVirtualItems();

  return <>
    <div className="coverage-line"><span className="coverage-pill"><i/> {loading?"UPDATING TRADE SELECTION":trades.length?"CANONICAL EXECUTIONS LOADED":"TRADE DATA UNAVAILABLE"}</span><span>Unique crossed executions</span><span className="coverage-divider"/><span>Quote notional is |price × size|</span></div>
    <section className="panel trade-filter-panel" aria-label="Trade filters"><div className="panel-head"><div><div className="panel-kicker">SELECTION CONTROLS</div><h2>Filter execution records</h2></div><span className="unit-tag">UTC · 5-minute flow</span></div><form className="trade-filters" onSubmit={submit}>
      <label>Market<select value={filters.market} onChange={e=>setFilters({...filters,market:e.target.value})}><option value="">All markets</option>{markets.map(m=><option key={m.market} value={m.market}>{m.market}</option>)}</select></label>
      <label>From date · UTC<input type="date" value={filters.from} onChange={e=>setFilters({...filters,from:e.target.value})}/></label>
      <label>Through date · UTC<input type="date" value={filters.to} onChange={e=>setFilters({...filters,to:e.target.value})}/></label>
      <label>Source side<select value={filters.side} onChange={e=>setFilters({...filters,side:e.target.value})}><option value="">All recorded sides</option>{sideOptions.map(side=><option key={side} value={side}>{side}</option>)}</select></label>
      <label>Min notional<input type="number" min="0" step="any" placeholder="No minimum" value={filters.min} onChange={e=>setFilters({...filters,min:e.target.value})}/></label>
      <label>Max notional<input type="number" min="0" step="any" placeholder="No maximum" value={filters.max} onChange={e=>setFilters({...filters,max:e.target.value})}/></label>
      <label>Large-trade threshold<select value={thresholdMode} onChange={e=>{const mode=e.target.value;setThresholdMode(mode);setThresholdValue(mode.includes("percentile")?"99":mode==="median_multiple"?"10":"1000000");}}><option value="fixed">Fixed notional</option><option value="market_percentile">Market percentile</option><option value="global_percentile">Global percentile</option><option value="median_multiple">Median multiple</option></select></label>
      <label>{thresholdMode.includes("percentile")?"Percentile · 0–100":thresholdMode==="median_multiple"?"Median multiple":"Notional threshold"}<input type="number" required min={thresholdMode.includes("percentile")?0:thresholdMode==="median_multiple"?0.000001:0} max={thresholdMode.includes("percentile")?100:undefined} step="any" value={thresholdValue} onChange={e=>setThresholdValue(e.target.value)}/></label>
      <div className="trade-filter-actions"><button type="submit" disabled={loading}>Apply filters</button><button type="button" className="secondary-button" onClick={reset}>Reset</button></div>
    </form><p className="table-caption">{thresholdDefinition} Percentiles range from 0 to 100; median multiple must be greater than zero. Recorded side labels are not treated as aggressor classifications.</p>{error&&<p role="alert" className="liq-error">{error}</p>}</section>

    <section className="liq-kpis trade-kpis" aria-label="Trade summary"><article><span>CANONICAL EXECUTIONS</span><b>{(distribution?.summary.trades??0).toLocaleString()}</b><small>One crossed row per trade ID</small></article><article><span>QUOTE NOTIONAL</span><b>{money(distribution?.summary.notional??0)}</b><small>Absolute price × size proxy</small></article><article><span>MEDIAN EXECUTION</span><b>{maybeMoney(distribution?.summary.percentiles.p50)}</b><small>p90 {maybeMoney(distribution?.summary.percentiles.p90)}</small></article><article><span>p99 EXECUTION</span><b>{maybeMoney(distribution?.summary.percentiles.p99)}</b><small>Largest {maybeMoney(distribution?.summary.largest)}</small></article></section>

    <div className="trade-two-col"><section className="panel chart-panel"><div className="panel-head"><div><div className="panel-kicker">TRADE SIZE</div><h2>Notional distribution</h2></div><span className="unit-tag">ABSOLUTE PROXY</span></div><DistributionChart data={distribution?.buckets??[]}/><div className="trade-percentiles"><span>p50 <b>{maybeMoney(distribution?.summary.percentiles.p50)}</b></span><span>p90 <b>{maybeMoney(distribution?.summary.percentiles.p90)}</b></span><span>p99 <b>{maybeMoney(distribution?.summary.percentiles.p99)}</b></span></div></section>
      <section className="panel chart-panel"><div className="panel-head"><div><div className="panel-kicker">SOURCE SIDE MIX</div><h2>Execution side breakdown</h2></div><span className="unit-tag">RAW LABELS</span></div>{sideTotals.length?<div className="trade-side-breakdown">{sideTotals.map(([side,value],i)=><div key={side}><div><b>{side}</b><span>{value.trades.toLocaleString()} · {money(value.notional)}</span></div><div className="liq-track"><i style={{width:`${Math.max(0,distribution?.summary.notional?value.notional/distribution.summary.notional*100:0)}%`,background:sideColors[i%sideColors.length]}}/></div></div>)}</div>:<div className="chart-empty"><b>No side totals available.</b></div>}<p className="table-caption">Labels are preserved from the source. We do not infer buy/sell aggressor roles from these values.</p></section></div>

    <section className="panel chart-panel trade-flow-panel"><div className="panel-head"><div><div className="panel-kicker">EXECUTION INTENSITY</div><h2>Five-minute activity and cumulative flow</h2></div><span className="unit-tag">UTC · {flow.length} OBSERVED BUCKETS</span></div><FlowCharts buckets={flow}/></section>

    <div className="trade-two-col"><section className="panel event-panel"><div className="panel-head"><div><div className="panel-kicker">MARKET ACTIVITY</div><h2>Highest execution notional</h2></div><span className="unit-tag">FULL EVENT</span></div><div className="trade-market-rank">{rankedMarkets.map((market,i)=><div key={market.market}><span className="window-index">{String(i+1).padStart(2,"0")}</span><b>{market.market}</b><small>{market.trades.toLocaleString()} executions</small><strong>{money(market.quoteNotional)}</strong></div>)}</div></section>
      <section className="panel chart-panel"><div className="panel-head"><div><div className="panel-kicker">EXECUTION SAMPLE</div><h2>Price versus trade notional</h2></div><span className="unit-tag">{trades.length} LOADED ROWS</span></div><PriceVolumeScatter trades={trades}/><p className="table-caption">Scatter uses the currently loaded chronological tape sample. Load additional rows to expand the plotted sample.</p></section></div>

    <section className="panel event-panel large-trades-panel"><div className="panel-head"><div><div className="panel-kicker">THRESHOLD SCREEN</div><h2>Large executions</h2></div><span className="unit-tag">{large?.thresholdMode??thresholdMode} · {large?.threshold===null?"PER MARKET":maybeMoney(large?.threshold)}</span></div><div className="table-scroll"><table><thead><tr><th>Timestamp · UTC</th><th>Market</th><th>Source side</th><th>Price</th><th>Size</th><th>Notional</th><th>Threshold</th></tr></thead><tbody>{large?.data.map((trade,i)=><tr key={`${trade.tradeId}-${i}`}><td className="mono">{trade.timestamp.replace("T"," ").slice(0,19)}</td><td className="market-name">{trade.market}</td><td>{trade.side??"Unknown"}</td><td className="mono">{trade.price.toPrecision(6)}</td><td className="mono">{trade.size.toPrecision(5)}</td><td className="mono">{money(trade.notional)}</td><td className="mono">{maybeMoney(trade.threshold)}</td></tr>)}</tbody></table></div>{!large?.data.length&&<div className="table-empty">No executions pass the selected threshold.</div>}<p className="table-caption">Thresholds apply to the current market, time, side, and notional selection. Market-percentile results include the per-market threshold on each row.</p></section>

    <section className="panel table-panel trade-tape-panel"><div className="panel-head"><div><div className="panel-kicker">HISTORICAL TRADE TAPE</div><h2>{distribution?.summary.trades.toLocaleString()??0} matching executions</h2></div><span className="unit-tag">{trades.length.toLocaleString()} LOADED · VIRTUALIZED</span></div><div ref={scrollRef} className="trade-virtual-scroll" role="region" aria-label="Virtualized historical trade tape" tabIndex={0}><div className="trade-virtual-header"><span>Timestamp · UTC</span><span>Market</span><span>Source side</span><span>Price</span><span>Size</span><span>Notional</span></div><div className="trade-virtual-body" style={{height:virtualizer.getTotalSize()}}>{virtualRows.map(item=>{const trade=trades[item.index];return <div className="trade-virtual-row" key={`${trade.tradeId}-${item.index}`} style={{height:item.size,transform:`translateY(${item.start}px)`}}><span>{trade.timestamp.replace("T"," ").slice(0,19)}</span><b>{trade.market}</b><span>{trade.side??"Unknown"}</span><span>{trade.price.toPrecision(6)}</span><span>{trade.size.toPrecision(5)}</span><strong>{money(trade.notional)}</strong></div>;})}</div>{!trades.length&&<div className="table-empty">{loading?"Loading executions…":"No executions match the current filters."}</div>}</div><div className="trade-load-more"><span>{trades.length.toLocaleString()} rows loaded; API pages contain up to 500 rows.</span><button type="button" onClick={()=>void loadMore()} disabled={!snapshot?.tape.hasMore||loadingMore}>{loadingMore?"Loading…":snapshot?.tape.hasMore?"Load more executions":"End of matching executions"}</button></div></section>
  </>;
}
