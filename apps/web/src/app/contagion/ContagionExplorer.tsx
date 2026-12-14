"use client";

import { useMemo, useState } from "react";
import {
  INTERVALS,
  MINIMUM_LAG_SAMPLE,
  MINIMUM_MATRIX_SAMPLE,
  aggregateMarkets,
  clusterMarkets,
  correlationMatrix,
  detectEventWindows,
  lagCorrelations,
  marketMetrics,
  normalizedSeries,
  observationTimes,
  type Bar,
  type CorrelationCell,
  type CorrelationMethod,
  type IntervalMinutes,
  type Market,
  type MarketMetric,
  type WindowKey,
} from "./contagion-data";

const COLORS = ["#46d6b0", "#f5a544", "#719cff", "#f06478", "#b58cf2", "#69c8d8", "#d6bc68", "#e88fa9", "#91cf7a", "#9ba9bb", "#efaa68", "#7f9eea", "#61b995", "#d887d6", "#bdc66d", "#da7c68"];
const money = (value: number) => `$${Math.abs(value).toLocaleString("en-US", { maximumFractionDigits: 0 })}`;
const pct = (value: number) => `${value.toFixed(2)}%`;
const utc = (time: number) => new Date(time).toISOString().replace("T", " ").slice(0, 16) + " UTC";
const windowLabels: Record<WindowKey, string> = { pre: "Pre-crash · before BTC peak", crash: "Crash · BTC peak to low", post: "Post-crash · after BTC low" };

function pickInitial(markets: Market[]) {
  const names = markets.map((item) => item.market);
  return ["BTC", ...markets.filter((item) => item.market !== "BTC").slice(0, 7).map((item) => item.market)].filter((name) => names.includes(name)).slice(0, 16);
}

function correlationColor(value: number | null) {
  if (value === null) return "rgba(120,138,158,.12)";
  const alpha = Math.max(0.14, Math.abs(value) * 0.75);
  return value >= 0 ? `rgba(70,214,176,${alpha})` : `rgba(240,100,120,${alpha})`;
}

function PriceLines({ title, values, unit }: { title: string; values: { market: string; color: string; points: { time: number; value: number }[] }[]; unit: string }) {
  const all = values.flatMap((line) => line.points.map((point) => point.value));
  if (!all.length) return <div className="contagion-empty">Choose a baseline with observed data no more than two selected intervals old.</div>;
  const low = Math.min(...all);
  const high = Math.max(...all);
  const range = high - low || 1;
  const times = values.flatMap((line) => line.points.map((point) => point.time));
  const start = Math.min(...times);
  const end = Math.max(...times);
  return <div className="contagion-chart-scroll"><svg viewBox="0 0 1000 260" role="img" aria-label={`${title}, ${unit}`} className="contagion-line-chart"><line x1="44" x2="986" y1="224" y2="224" stroke="#344153"/>{[0,.25,.5,.75,1].map((step) => <g key={step}><line x1="44" x2="986" y1={20+step*204} y2={20+step*204} stroke="#263343" strokeDasharray="3 5"/><text x="38" y={24+step*204} textAnchor="end">{(high-step*range).toFixed(1)}{unit}</text></g>)}{values.map((line) => {
    const coordinates = line.points.map((point) => `${44+(point.time-start)/Math.max(1,end-start)*942},${20+(high-point.value)/range*204}`).join(" ");
    return <polyline key={line.market} points={coordinates} fill="none" stroke={line.color} strokeWidth="1.8" vectorEffect="non-scaling-stroke"><title>{line.market}</title></polyline>;
  })}</svg><div className="contagion-legend">{values.map((line) => <span key={line.market}><i style={{background:line.color}}/>{line.market}</span>)}</div><div className="contagion-axis"><span>{utc(start)}</span><span>{utc(end)}</span></div></div>;
}

function CorrelationTable({ markets, cells }: { markets: string[]; cells: CorrelationCell[] }) {
  const byPair = new Map(cells.map((cell) => [`${cell.left}|${cell.right}`, cell]));
  if (!markets.length) return <div className="contagion-empty">Select at least one market to compare aligned returns.</div>;
  return <div className="contagion-matrix-scroll"><table className="correlation-matrix"><thead><tr><th>Market</th>{markets.map((name) => <th key={name}>{name}</th>)}</tr></thead><tbody>{markets.map((left) => <tr key={left}><th>{left}</th>{markets.map((right) => { const cell=byPair.get(`${left}|${right}`);return <td key={right} style={{background:correlationColor(cell?.correlation ?? null)}} title={`${left} × ${right}: ${cell?.count ?? 0} paired returns`}><b>{cell?.correlation == null ? "—" : cell.correlation.toFixed(2)}</b><small>n={cell?.count ?? 0}</small></td>;})}</tr>)}</tbody></table></div>;
}

function DrawdownHeatmap({ markets, series, interval, range }: { markets: string[]; series: Map<string, Bar[]>; interval: IntervalMinutes; range: {start:number;end:number} }) {
  const rows = markets.map((market) => {
    const bars=(series.get(market)??[]).filter((bar)=>bar.time>=range.start&&bar.time<range.end);
    let peak=0;
    return {market,cells:bars.map((bar)=>{peak=Math.max(peak,bar.high);return {time:bar.time,value:peak>0?(bar.low/peak-1)*100:0};})};
  });
  const times=[...new Set(rows.flatMap((row)=>row.cells.map((cell)=>cell.time)))].sort((a,b)=>a-b).slice(-72);
  if(!times.length)return <div className="contagion-empty">No drawdown candles are available in this window.</div>;
  const lookup=new Map(rows.map((row)=>[row.market,new Map(row.cells.map((cell)=>[cell.time,cell.value]))]));
  const width=920/Math.max(times.length,1);const height=430/Math.max(rows.length,1);
  return <div className="contagion-chart-scroll"><svg viewBox={`0 0 1000 ${Math.max(90,rows.length*height+34)}`} role="img" aria-label={`Observed drawdown heatmap for ${rows.length} markets across ${times.length} ${interval}-minute intervals`} className="drawdown-heatmap">{rows.map((row,index)=><g key={row.market}><text x="82" y={index*height+height*.72} textAnchor="end">{row.market}</text>{times.map((time,column)=>{const value=lookup.get(row.market)?.get(time);if(value===undefined)return null;const intensity=Math.min(.92,Math.max(.12,Math.abs(value)/35));return <rect key={time} x={92+column*width} y={index*height+2} width={Math.max(1,width-1)} height={Math.max(3,height-2)} fill="#f06478" fillOpacity={intensity}><title>{row.market} · {utc(time)} · {value.toFixed(2)}% drawdown</title></rect>;})}</g>)}</svg><div className="contagion-axis"><span>{utc(times[0])}</span><span>Negative observed drawdown · latest 72 intervals shown</span><span>{utc(times.at(-1)!)}</span></div></div>;
}

function LagChart({ data, left, right, method, interval }: { data: ReturnType<typeof lagCorrelations>; left: string; right: string; method: CorrelationMethod; interval: IntervalMinutes }) {
  const usable=data.filter((item)=>item.correlation!==null);
  if(!usable.length)return <div className="contagion-empty">No lag reaches the minimum sample of {MINIMUM_LAG_SAMPLE} paired returns for this pair and window.</div>;
  return <div className="contagion-chart-scroll"><svg viewBox="0 0 900 250" role="img" aria-label={`${method} return correlation by lag; positive lag means ${left} leads ${right}`} className="lag-chart"><line x1="40" x2="875" y1="125" y2="125" stroke="#526174" strokeDasharray="3 5"/>{[-1,-.5,0,.5,1].map((tick)=>{const y=125-tick*100;return <g key={tick}><line x1="40" x2="875" y1={y} y2={y} stroke="#263343"/><text x="32" y={y+4} textAnchor="end">{tick.toFixed(1)}</text></g>;})}{data.map((item,index)=>{const x=54+index*807/Math.max(1,data.length-1);const value=item.correlation;if(value===null)return <g key={item.lag}><text x={x} y="225" textAnchor="middle">{item.lag}</text></g>;const y=125-value*100;const ci=item.confidence;return <g key={item.lag}><line x1={x} x2={x} y1={ci?125-ci[1]*100:y} y2={ci?125-ci[0]*100:y} stroke="#719cff" strokeWidth="1.5"/><circle cx={x} cy={y} r="4" fill={item.lag===0?"#eab75e":"#46d6b0"}><title>Lag {item.lag}: r={value.toFixed(3)}, n={item.count}{ci?`, 95% interval ${ci[0].toFixed(2)} to ${ci[1].toFixed(2)}`:""}</title></circle><text x={x} y="225" textAnchor="middle">{item.lag}</text></g>;})}<text x="450" y="246" textAnchor="middle">Lag in selected {interval}m intervals · positive means {left} leads {right}</text></svg><p className="chart-caption">95% confidence intervals use Fisher z when n ≥ {MINIMUM_LAG_SAMPLE} and |r| &lt; 0.999; lags with fewer paired observations are omitted.</p></div>;
}

function LowTable({ metrics }: { metrics: MarketMetric[] }) {
  const sorted=[...metrics].sort((a,b)=>a.minutesToLow-b.minutesToLow||a.market.localeCompare(b.market));
  if(!sorted.length)return <div className="contagion-empty">At least two observed candles per market are required.</div>;
  const max=Math.max(1,...sorted.map((item)=>item.minutesToLow));
  return <div className="low-time-list">{sorted.map((item)=><div key={item.market}><span>{item.market}</span><i><b style={{width:`${Math.max(1,item.minutesToLow/max*100)}%`}}/></i><strong>{item.minutesToLow.toLocaleString(undefined,{maximumFractionDigits:0})} min</strong><small>{utc(item.lowTime)}</small></div>)}</div>;
}

function FeatureScatter({ metrics, mode }: { metrics: MarketMetric[]; mode: "cluster" | "volume" }) {
  const clusters=clusterMarkets(metrics);
  const items=mode==="cluster"?clusters:metrics;
  if(items.length<3)return <div className="contagion-empty">Select at least three markets with two or more observed candles.</div>;
  const xs=items.map((item)=>mode==="cluster"?item.returnPct:Math.log10(Math.max(item.volume,1)));
  const ys=items.map((item)=>item.drawdownPct);
  const minX=Math.min(...xs),maxX=Math.max(...xs),minY=Math.min(...ys),maxY=Math.max(...ys);
  const xRange=maxX-minX||1,yRange=maxY-minY||1;
  return <div className="contagion-chart-scroll"><svg viewBox="0 0 800 300" role="img" aria-label={mode==="cluster"?"Market clusters by normalized return and maximum drawdown":"Event-wide execution notional compared with selected-window drawdown"} className="feature-scatter"><line x1="50" x2="780" y1="260" y2="260" stroke="#344153"/><line x1="50" x2="50" y1="18" y2="260" stroke="#344153"/>{items.map((item,index)=>{const x=55+(xs[index]-minX)/xRange*715;const y=24+(maxY-ys[index])/yRange*225;const color=mode==="cluster"?COLORS[((item as MarketMetric & {cluster:number}).cluster-1)%COLORS.length]:COLORS[index%COLORS.length];return <circle key={item.market} cx={x} cy={y} r="4.5" fill={color}><title>{item.market} · return {pct(item.returnPct)} · drawdown {pct(item.drawdownPct)}{mode==="cluster"?` · cluster ${(item as MarketMetric & {cluster:number}).cluster}`:` · event notional ${money(item.volume)}`}</title></circle>;})}<text x="415" y="291" textAnchor="middle">{mode==="cluster"?"Selected-window return (%)":"Log10 event execution notional (USD proxy)"}</text><text x="13" y="16">Drawdown (%)</text></svg>{mode==="cluster"&&<div className="contagion-legend">{[1,2,3].map((cluster)=>{const members=clusters.filter((item)=>item.cluster===cluster);return <span key={cluster}><i style={{background:COLORS[(cluster-1)%COLORS.length]}}/>Cluster {cluster}: {members.map((item)=>item.market).join(", ")||"—"}</span>;})}</div>}</div>;
}

export function ContagionExplorer({ markets }: { markets: Market[] }) {
  const initialSeries=useMemo(()=>aggregateMarkets(markets,5),[markets]);
  const defaultTime=observationTimes(initialSeries,5).at(-1)??0;
  const [selected,setSelected]=useState(()=>pickInitial(markets));
  const [query,setQuery]=useState("");
  const [interval,setInterval]=useState<IntervalMinutes>(5);
  const [baseline,setBaseline]=useState(defaultTime);
  const [normalization,setNormalization]=useState<"index"|"return">("index");
  const [windowKey,setWindowKey]=useState<"full"|WindowKey>(()=>initialSeries.has("BTC")?"crash":"full");
  const [matrixWindow,setMatrixWindow]=useState<WindowKey>("crash");
  const [method,setMethod]=useState<CorrelationMethod>("pearson");
  const [leftPair,setLeftPair]=useState("");
  const [rightPair,setRightPair]=useState("");
  const [maxLag,setMaxLag]=useState(6);

  const series=useMemo(()=>aggregateMarkets(markets,interval),[markets,interval]);
  const times=useMemo(()=>observationTimes(series,interval),[series,interval]);
  const activeBaseline=times.includes(baseline)?baseline:times.at(-1)??baseline;
  const eventWindows=useMemo(()=>detectEventWindows(series,interval),[series,interval]);
  const btc=series.get("BTC")??[];
  const observedBars=[...series.values()].flat();
  const rangeBars=btc.length?btc:observedBars;
  const fullRange=rangeBars.length?{start:Math.min(...rangeBars.map((bar)=>bar.time)),end:Math.max(...rangeBars.map((bar)=>bar.time))+interval*60_000}:{start:0,end:0};
  const activeRange=windowKey==="full"?fullRange:(eventWindows?.[windowKey]??fullRange);
  const matrixRange=eventWindows?.[matrixWindow]??fullRange;
  const selectedMarkets=useMemo(()=>markets.filter((market)=>selected.includes(market.market)),[markets,selected]);
  const normalized=useMemo(()=>selectedMarkets.flatMap((market,index)=>{
    const result=normalizedSeries(series.get(market.market)??[],activeBaseline,interval,normalization);
    if(!result)return [];
    const values=result.values.filter((point)=>point.time>=activeRange.start&&point.time<activeRange.end);
    return values.length? [{market:market.market,color:COLORS[index%COLORS.length],points:values}]:[];
  }),[selectedMarkets,series,activeBaseline,interval,normalization,activeRange]);
  const excluded=selected.filter((name)=>!normalized.some((line)=>line.market===name));
  const names=useMemo(()=>selectedMarkets.map((market)=>market.market),[selectedMarkets]);
  const matrix=useMemo(()=>correlationMatrix(names,series,interval,matrixRange,method),[names,series,interval,matrixRange,method]);
  const metrics=useMemo(()=>marketMetrics(selectedMarkets,series,interval,activeRange),[selectedMarkets,series,interval,activeRange]);
  const effectiveLeft=names.includes(leftPair)?leftPair:names[0]??"";
  const effectiveRight=names.includes(rightPair)&&rightPair!==effectiveLeft?rightPair:names.find((name)=>name!==effectiveLeft)??"";
  const lagData=useMemo(()=>effectiveLeft&&effectiveRight?lagCorrelations(effectiveLeft,effectiveRight,series,interval,activeRange,method,maxLag):[],[effectiveLeft,effectiveRight,series,interval,activeRange,method,maxLag]);
  const intervals=INTERVALS;
  const windowChoice=(key:"full"|WindowKey)=>setWindowKey(key);
  const updateAsset=(name:string,checked:boolean)=>{
    if(checked&&selected.length>=16)return;
    setSelected(checked?[...selected,name]:selected.filter((item)=>item!==name));
  };
  const bestLag=lagData.filter((item)=>item.correlation!==null).sort((a,b)=>Math.abs(b.correlation??0)-Math.abs(a.correlation??0))[0];

  if(!markets.length)return <div className="panel contagion-empty-state"><b>Cross-market data is not prepared</b><p>Prepare the local market candle tables and start the API to compare observed market series. No sample values are substituted.</p></div>;

  return <>
    <section className="panel contagion-controls">
      <div className="contagion-control-heading"><div><div className="panel-kicker">ANALYSIS SETUP</div><h2>Market and time selection</h2></div><span>{selected.length} / 16 markets</span></div>
      <div className="contagion-control-grid">
        <div className="contagion-market-picker"><label htmlFor="market-search">Choose markets</label><input id="market-search" type="search" value={query} onChange={(event)=>setQuery(event.target.value)} placeholder="Search markets" aria-label="Search markets"/><div className="contagion-market-options">{markets.filter((market)=>market.market.toLowerCase().includes(query.toLowerCase())).slice(0,60).map((market)=><label key={market.market}><input type="checkbox" checked={selected.includes(market.market)} onChange={(event)=>updateAsset(market.market,event.target.checked)} disabled={!selected.includes(market.market)&&selected.length>=16}/><span>{market.market}</span><small>{money(market.quoteNotional)}</small></label>)}</div></div>
        <label>Baseline timestamp<select value={activeBaseline} onChange={(event)=>setBaseline(Number(event.target.value))}>{times.map((time)=> <option key={time} value={time}>{utc(time)}</option>)}</select><small>Last observed close at or before this time; maximum reference age is two intervals.</small></label>
        <label>Return interval<select value={interval} onChange={(event)=>setInterval(Number(event.target.value) as IntervalMinutes)}>{intervals.map((value)=><option key={value} value={value}>{value} minutes</option>)}</select><small>Aggregated from observed five-minute candles; empty intervals stay empty.</small></label>
        <label>Normalization method<select value={normalization} onChange={(event)=>setNormalization(event.target.value as "index"|"return")}><option value="index">Index to 100 at baseline</option><option value="return">Percent return from baseline</option></select></label>
        <label>Event window<select value={windowKey} onChange={(event)=>windowChoice(event.target.value as "full"|WindowKey)}><option value="full">Full observed window</option><option value="pre" disabled={!eventWindows}>Pre-crash · before BTC peak</option><option value="crash" disabled={!eventWindows}>Crash · BTC peak to low</option><option value="post" disabled={!eventWindows}>Post-crash · after BTC low</option></select><small>{eventWindows?"Crash comparison splits use BTC's largest observed drawdown, detected retrospectively.":"BTC candles are needed to derive pre-crash, crash, and post-crash windows."}</small></label>
        <label>Correlation method<select value={method} onChange={(event)=>setMethod(event.target.value as CorrelationMethod)}><option value="pearson">Pearson</option><option value="spearman">Spearman</option></select></label>
      </div>
      <div className="contagion-window-note"><b>{windowKey==="full"?"Full observed window":windowLabels[windowKey]}</b><span>{activeRange.end>activeRange.start?`${utc(activeRange.start)} — ${utc(activeRange.end)}`:"No observations in this window"}</span><span>{excluded.length?`Rejected stale or missing baseline references: ${excluded.join(", ")}`:"Selected markets have valid baseline observations."}</span></div>
    </section>

    <section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">COMMON OBSERVED BASELINE</div><h2>Normalized market paths</h2></div><span className="unit-tag">{normalization==="index"?"Baseline = 100":"Baseline = 0%"}</span></div><PriceLines title="Normalized market paths" values={normalized} unit={normalization==="index"?"":"%"}/><p className="table-caption">Each asset uses its last observed close at or before the selected baseline. Markets without a reference within two selected intervals are rejected from this chart. This is a retrospective comparison, not evidence of causation.</p></section>

    <section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">PAIRWISE ALIGNED RETURNS</div><h2>Correlation matrix</h2></div><span className="unit-tag">{eventWindows?windowLabels[matrixWindow]:"Full observed window"} · {method}</span></div><div className="window-tabs">{(["pre","crash","post"] as WindowKey[]).map((key)=><button type="button" key={key} disabled={!eventWindows} aria-pressed={matrixWindow===key} onClick={()=>setMatrixWindow(key)}>{windowLabels[key]}</button>)}</div><CorrelationTable markets={names} cells={matrix}/><p className="table-caption">Pairwise sample count appears in every cell; coefficients require at least {MINIMUM_MATRIX_SAMPLE} aligned adjacent returns. Colors distinguish positive and negative correlations. BTC anchors comparison periods retrospectively; full-window coefficients are shown when BTC candles are unavailable.</p></section>

    <section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">EXPLORATORY ASSOCIATION</div><h2>Lead-lag analysis</h2></div><span className="unit-tag">{effectiveLeft||"—"} → {effectiveRight||"—"}</span></div><div className="leadlag-controls"><label>Leading market<select value={effectiveLeft} onChange={(event)=>setLeftPair(event.target.value)}>{names.map((name)=><option key={name}>{name}</option>)}</select></label><label>Other market<select value={effectiveRight} onChange={(event)=>setRightPair(event.target.value)}>{names.filter((name)=>name!==effectiveLeft).map((name)=><option key={name}>{name}</option>)}</select></label><label>Maximum lag<select value={maxLag} onChange={(event)=>setMaxLag(Number(event.target.value))}>{[3,6,12].map((lag)=><option value={lag} key={lag}>±{lag} intervals</option>)}</select></label></div><LagChart data={lagData} left={effectiveLeft} right={effectiveRight} method={method} interval={interval}/><p className="contagion-lead-summary">{bestLag?`Largest absolute eligible coefficient: lag ${bestLag.lag} · r=${bestLag.correlation!.toFixed(3)} · n=${bestLag.count}${bestLag.lag>0?` (${effectiveLeft} leads ${effectiveRight})`:bestLag.lag<0?` (${effectiveRight} leads ${effectiveLeft})`:" (same interval)"}`:`No lag reaches n=${MINIMUM_LAG_SAMPLE}; no lead-lag estimate is reported.`} Lag associations are exploratory, not evidence that one market caused another to move.</p></section>

    <div className="contagion-two-col"><section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">RUNNING HIGH RELATIVE EXTREMES</div><h2>Drawdown heatmap</h2></div><span className="unit-tag">{interval}m · max 72 intervals</span></div><DrawdownHeatmap markets={names} series={series} interval={interval} range={activeRange}/><p className="table-caption">Each cell compares the observed low with the preceding running high for that market. Five-minute extrema do not reveal their order within a candle.</p></section>
      <section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">SELECTED WINDOW</div><h2>Time to observed low</h2></div></div><LowTable metrics={metrics}/><p className="table-caption">Elapsed time from the first available candle in this window to the candle containing the lowest observed trade price. Bucket-level timing is approximate.</p></section></div>

    <section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">FROM EACH MARKET&apos;S WINDOW LOW</div><h2>Recovery trajectories</h2></div><span className="unit-tag">Percent above observed low</span></div><PriceLines title="Recovery trajectories" values={metrics.map((metric,index)=>({market:metric.market,color:COLORS[index%COLORS.length],points:(series.get(metric.market)??[]).filter((bar)=>bar.time>=metric.lowTime&&bar.time<activeRange.end).map((bar)=>({time:bar.time+interval*60_000,value:(bar.close/metric.low-1)*100}))}))} unit="%"/><p className="table-caption">Trajectories rebase each selected market to its observed low inside the active window. They show sampled close recovery, not a return to a prior reference price.</p></section>

    <div className="contagion-two-col"><section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">DETERMINISTIC K-MEANS · K=3</div><h2>Market clusters</h2></div></div><FeatureScatter metrics={metrics} mode="cluster"/><p className="table-caption">Three clusters use standardized selected-window return, drawdown, and realized volatility features. Initial centers are deterministic; clusters are descriptive groups, not market regimes.</p></section>
      <section className="panel contagion-panel"><div className="panel-head"><div><div className="panel-kicker">EVENT-WIDE NOTIONAL</div><h2>Volume and drawdown</h2></div></div><FeatureScatter metrics={metrics} mode="volume"/><p className="table-caption">The x-axis uses total event execution notional from the market summary; drawdown uses the active window. Notional is a price × size proxy.</p></section></div>
  </>;
}
