import { compact, formatUtc, MINUTE, type Bar, type Manifest, type visibleWorkspace } from "./workspace-data";

type View = ReturnType<typeof visibleWorkspace>;
const palette = ["#46d6b0", "#79a8ff", "#eab75e", "#cf8cf4"];

function Panel({ title, note, children }: { title: string; note: string; children: React.ReactNode }) {
  return <section className="panel replay-module"><div className="panel-head"><div><div className="panel-kicker">AT REPLAY CLOCK</div><h2>{title}</h2></div></div>
    {children}<p className="table-caption">{note}</p></section>;
}

function Candles({ bars, market, clock, from }: { bars: Bar[]; market: string; clock: number; from: number }) {
  const start = Math.max(from, clock - 60 * MINUTE);
  const visible = bars.filter(b => b.market === market && b.timestampMs >= start);
  if (!visible.length) return <p className="table-empty">No completed bars for this market.</p>;
  const low = Math.min(...visible.map(b => b.low)), high = Math.max(...visible.map(b => b.high)), span = high-low || 1;
  const y = (v: number) => 205 - (v-low)/span*180;
  const width = 900 / 60;
  return <><svg viewBox="0 0 1000 235" role="img" aria-label={market + " completed minute candlesticks"} className="replay-visual">
    {[0, .5, 1].map(v => <g key={v}><line x1="10" x2="920" y1={25+v*180} y2={25+v*180} className="overview-gridline"/>
      <text x="930" y={29+v*180}>{(high-v*span).toPrecision(5)}</text></g>)}
    {visible.map(b => { const x = 10 + (b.timestampMs-start+MINUTE/2)/(clock-start)*910;
      const w = Math.min(width, 910*MINUTE/(clock-start)*.65);
      const color = b.close >= b.open ? "#46d6b0" : "#e66d7c";
      return <g key={b.timestampMs}><line x1={x} x2={x} y1={y(b.high)} y2={y(b.low)} stroke={color}/>
        <rect x={x-w/2} y={Math.min(y(b.open),y(b.close))} width={w} height={Math.max(1,Math.abs(y(b.open)-y(b.close)))} fill={color}/>
        <title>{formatUtc(b.timestampMs)} · O {b.open} H {b.high} L {b.low} C {b.close}</title></g>;
    })}
  </svg><div className="chart-foot"><span>{formatUtc(visible[0].timestampMs)}</span><span>Last {visible.length} completed bars</span><span>{formatUtc(visible.at(-1)!.timestampMs)}</span></div></>;
}

function Normalized({ view, selected, manifest, clock }: { view: View; selected: string[]; manifest: Manifest; clock: number }) {
  const series = selected.map(m => view.candles.filter(b => b.market === m));
  const values = series.flatMap(bars => bars.map(b => (b.close/(bars[0]?.close || 1)-1)*100));
  if (!values.length) return <p className="table-empty">No completed market bars.</p>;
  const lo = Math.min(...values), hi = Math.max(...values), span = hi-lo || 1;
  const x = (t: number) => 55 + (t-manifest.fromMs)/Math.max(MINUTE, clock-manifest.fromMs)*910;
  const y = (v: number) => 180-(v-lo)/span*150;
  return <><svg viewBox="0 0 1000 205" role="img" aria-label="Normalized market prices through replay clock" className="replay-visual">
    {[0,.5,1].map(v => <g key={v}><line x1="55" x2="970" y1={30+v*150} y2={30+v*150} className="overview-gridline"/>
      <text x="48" y={34+v*150} textAnchor="end">{(hi-v*span).toFixed(1)}%</text></g>)}
    {series.map((bars, i) => {
      let previous = -Infinity;
      const d = bars.map(b => { const command = b.timestampMs-previous > MINUTE ? "M" : "L"; previous = b.timestampMs;
        return command+x(b.timestampMs+MINUTE)+" "+y((b.close/(bars[0]?.close || 1)-1)*100); }).join(" ");
      return <path key={selected[i]} d={d} stroke={palette[i]} strokeWidth="2" fill="none" vectorEffect="non-scaling-stroke"/>;
    })}
  </svg><div className="replay-legend">{selected.map((m,i) => <span key={m}><i style={{ background: palette[i] }}/>{m}</span>)}</div></>;
}

function Activity({ view, manifest, clock }: { view: View; manifest: Manifest; clock: number }) {
  const minuteCount = Math.max(1, Math.round((clock-manifest.fromMs)/MINUTE));
  const group = Math.max(1, Math.ceil(minuteCount/100));
  const buckets = Array.from({ length: Math.ceil(minuteCount/group) }, () => ({ volume: 0, liquidation: 0 }));
  for (const b of view.candles) { const i = Math.floor((b.timestampMs-manifest.fromMs)/MINUTE/group); if (buckets[i]) buckets[i].volume += b.volume; }
  for (const b of view.liquidations) { const i = Math.floor((b.timestampMs-manifest.fromMs)/MINUTE/group); if (buckets[i]) buckets[i].liquidation += b.notional; }
  const maxV = Math.max(1,...buckets.map(b => b.volume)), maxL = Math.max(1,...buckets.map(b => b.liquidation));
  const width = 920/buckets.length;
  return <svg viewBox="0 0 1000 235" role="img" aria-label="Observed volume and liquidation activity through replay clock" className="replay-visual">
    <text x="10" y="16">Trade volume · peak {compact(maxV)}</text><text x="10" y="133">Liquidations · peak {compact(maxL)}</text>
    <line x1="10" x2="970" y1="110" y2="110" className="overview-gridline"/><line x1="10" x2="970" y1="225" y2="225" className="overview-gridline"/>
    {buckets.map((b,i) => <g key={i}><rect x={10+i*width} y={110-b.volume/maxV*80} width={width*.8} height={b.volume/maxV*80} fill="#527fbd"/>
      <rect x={10+i*width} y={225-b.liquidation/maxL*80} width={width*.8} height={b.liquidation/maxL*80} fill="#d77583"/></g>)}
  </svg>;
}

export function ReplayPanels({ view, manifest, clock, market, selected }: { view: View; manifest: Manifest; clock: number; market: string; selected: string[] }) {
  const ranked = [...view.markets.entries()].sort((a,b) => a[1].drawdown-b[1].drawdown).slice(0,8);
  const balance = view.balance;
  return <div className="replay-workspace">
    <div className="replay-kpis">
      {[["Participants", view.participants.toLocaleString()], ["Liquidation notional", compact(balance.total)],
        ["Long positions", compact(balance.long)], ["Short positions", compact(balance.short)]].map(([label,value]) =>
        <article className="kpi" key={label}><div className="kpi-label">{label}</div><div className="kpi-value mono">{value}</div></article>)}
    </div>
    <Panel title={market + " candlestick chart"} note="Execution OHLC for completed UTC minutes only. Gaps indicate no observed executions.">
      <Candles bars={view.candles} market={market} clock={clock} from={manifest.fromMs}/></Panel>
    <Panel title="Normalized market prices" note="Each market is indexed to its first completed close. No future bars are included.">
      <Normalized view={view} selected={selected} manifest={manifest} clock={clock}/></Panel>
    <Panel title="Trading and liquidation activity" note="Observed quote-notional proxies. Bars group completed minutes when the window grows.">
      <Activity view={view} manifest={manifest} clock={clock}/></Panel>
    <Panel title="Drawdown rankings" note="Deepest observed low relative to the running high through the replay clock.">
      {ranked.length ? <div className="overview-rankings">{ranked.map(([m,v]) => <div key={m}><span>{m}</span><i><b className="down" style={{ width: Math.min(100,Math.abs(v.drawdown))+"%" }}/></i><strong>{v.drawdown.toFixed(2)}%</strong></div>)}</div> : <p className="table-empty">No completed bars.</p>}
    </Panel>
    <Panel title="Cumulative liquidation balance" note="Position sides use source direction labels. Unclassified fills remain separate.">
      <div className="overview-balance"><div className="overview-balance-bar" role="img" aria-label="Cumulative liquidation side balance">
        {([["long","#d77583"],["short","#46d6b0"],["unknown","#8494a7"]] as const).map(([key,color]) =>
          <i key={key} style={{ background: color, width: (balance.total ? balance[key]/balance.total*100 : 0)+"%" }}/>)}</div>
        {(["long","short","unknown"] as const).map(key => <div key={key}><span>{key}</span><b>{compact(balance[key])}</b></div>)}</div>
    </Panel>
    <Panel title="Historical execution tape" note="Latest 30 observed executions through the replay clock.">
      <div className="overview-table" tabIndex={0} role="region" aria-label="Execution tape"><table><thead><tr><th>UTC</th><th>Market</th><th>Price</th><th>Notional</th></tr></thead>
        <tbody>{view.tape.map(t => <tr key={t.market+t.tradeId}><td>{formatUtc(t.timestampMs)}</td><td>{t.market}</td>
          <td>{t.price.toLocaleString("en-US",{ maximumFractionDigits: 6 })}</td><td>{compact(t.price*t.size)}</td></tr>)}</tbody></table>
        {!view.tape.length && <p className="table-empty">No observed executions yet.</p>}</div>
    </Panel>
  </div>;
}
