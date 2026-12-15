import Link from "next/link";
import { Kpi } from "../components";
import { CrashChart } from "./CrashChart";
import { money, percent, utc, type Dashboard, type Market } from "./data";

function Module({ title, kicker, children, caption }: { title: string; kicker: string; children: React.ReactNode; caption: string }) {
  return <section className="panel overview-module"><div className="panel-head"><div><div className="panel-kicker">{kicker}</div><h2>{title}</h2></div></div>{children}<p className="table-caption">{caption}</p></section>;
}

function MarketRanking({ markets, kind }: { markets: Market[]; kind: "return" | "volume" }) {
  const values = [...markets].filter(m => kind === "volume" || m.percentage_price_change_pct != null)
    .sort((a, b) => kind === "volume" ? b.quote_volume - a.quote_volume : (a.percentage_price_change_pct ?? 0) - (b.percentage_price_change_pct ?? 0)).slice(0, 8);
  const max = Math.max(1, ...values.map(m => Math.abs(kind === "volume" ? m.quote_volume : m.percentage_price_change_pct ?? 0)));
  if (!values.length) return <p className="table-empty">No market rankings available.</p>;
  return <div className="overview-rankings">{values.map(m => {
    const value = kind === "volume" ? m.quote_volume : m.percentage_price_change_pct ?? 0;
    return <div key={m.coin}><Link href={"/markets/" + encodeURIComponent(m.coin)}>{m.coin}</Link><i><b className={kind === "return" && value < 0 ? "down" : ""} style={{ width: Math.abs(value) / max * 100 + "%" }} /></i><strong>{kind === "volume" ? money(value) : percent(value)}</strong></div>;
  })}</div>;
}

function LiquidationTimeline({ data }: { data: Dashboard }) {
  if (!data.activity.length) return <p className="table-empty">No observed activity available.</p>;
  const peak = Math.max(1, ...data.activity.map(p => p.liquidation)), width = 460 / data.activity.length;
  return <div className="overview-mini-visual"><svg viewBox="0 0 480 130" role="img" aria-label="Liquidation notional by five-minute UTC bucket">
    <line x1="10" x2="470" y1="110" y2="110" className="overview-gridline" />
    {data.activity.map(p => <rect key={p.timestamp_ms} x={10 + (p.timestamp_ms - data.activity[0].timestamp_ms) / (data.activity.at(-1)!.timestamp_ms - data.activity[0].timestamp_ms || 1) * (460 - width)}
      y={110 - p.liquidation / peak * 95} width={Math.max(.8, width * .8)} height={p.liquidation / peak * 95} fill="#d77583"><title>{utc(p.timestamp_ms)} · {money(p.liquidation)}</title></rect>)}
  </svg><div className="chart-foot"><span>{utc(data.activity[0].timestamp_ms)}</span><span>Peak {money(peak)}</span><span>{utc(data.activity.at(-1)?.timestamp_ms)}</span></div></div>;
}

function SideBalance({ data }: { data: Dashboard }) {
  const long = data.activity.reduce((s, p) => s + p.long_notional, 0);
  const short = data.activity.reduce((s, p) => s + p.short_notional, 0);
  const unknown = data.activity.reduce((s, p) => s + p.unknown_notional, 0);
  const total = long + short + unknown;
  if (!total) return <p className="table-empty">No classified liquidation notional available.</p>;
  return <div className="overview-balance"><div className="overview-balance-bar" role="img" aria-label="Liquidation position-side notional">
    <i style={{ width: long / total * 100 + "%", background: "#d77583" }} /><i style={{ width: short / total * 100 + "%", background: "#46d6b0" }} />
    <i style={{ width: unknown / total * 100 + "%", background: "#8494a7" }} /></div>
    {[["Long", long], ["Short", short], ["Unknown", unknown]].map(([label, value]) => <div key={label}><span>{label}</span><b>{money(Number(value))}</b><small>{percent(Number(value) / total * 100)}</small></div>)}
  </div>;
}

function Heatmap({ data }: { data: Dashboard }) {
  const coins = [...new Set(data.heatmap.map(p => p.coin))];
  const times = [...new Set(data.heatmap.map(p => p.timestamp_ms))].sort((a, b) => a - b);
  if (!coins.length || !times.length) return <p className="table-empty">No drawdown observations available.</p>;
  const lookup = new Map(data.heatmap.map(p => [p.coin + ":" + p.timestamp_ms, p.drawdown_pct]));
  const worst = Math.max(1, ...data.heatmap.map(p => Math.abs(p.drawdown_pct)));
  return <div className="overview-heatmap"><div className="overview-heat-rows">{coins.map(coin => <div key={coin}>
    <Link href={"/markets/" + encodeURIComponent(coin)}>{coin}</Link><svg viewBox="0 0 480 15" preserveAspectRatio="none" role="img" aria-label={coin + " drawdown over time"}>
      {times.map((time, i) => { const v = lookup.get(coin + ":" + time); return <rect key={time} x={i / times.length * 480} width={480 / times.length + .2} y="1" height="13"
        fill={v == null ? "#202b38" : "rgba(235,103,122," + (.12 + .85 * Math.abs(v) / worst) + ")"}><title>{coin} · {utc(time)} · {percent(v)}</title></rect>; })}
    </svg></div>)}</div><div className="chart-foot"><span>{utc(times[0])}</span><span>Deeper red indicates larger drawdown</span><span>{utc(times.at(-1))}</span></div></div>;
}

export function OverviewDashboard({ data }: { data: Dashboard | null }) {
  const s = data?.summary;
  const peak = data?.activity.reduce((best, p) => p.liquidation > (best?.liquidation ?? 0) ? p : best, undefined as Dashboard["activity"][number] | undefined);
  const marketCount = data?.markets.length;
  return <>
    <div className="page-heading"><div><div className="eyebrow">EVENT STUDY <span>·</span> 24 HOURS <span>·</span> UTC</div>
      <h1>October 10, 2025</h1><p className="subtitle">Hyperliquid perpetual markets <span className="separator">/</span> Historical event reconstruction</p></div>
      <a className="source-link" href="https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir" target="_blank" rel="noreferrer">SOURCE DATA ↗</a></div>
    <div className="coverage-line"><span className="coverage-pill"><i /> {s ? "SOURCE PROCESSED" : "DATA NOT PREPARED"}</span>
      <span>{s ? utc(data?.coverage.firstMs) + " – " + utc(data?.coverage.lastMs) + " (last bucket)" : "Coverage unavailable"}</span>
      <span className="coverage-divider" /><span>Observed execution prices</span><span className="coverage-divider" /><span>Order-book history unavailable</span></div>
    <section className="kpi-grid" aria-label="Event summary">
      <Kpi label="MARKET NOTIONAL" value={money(s?.quote_volume)} detail="Canonical crossed executions · USDC proxy" />
      <Kpi label="LIQUIDATION NOTIONAL" value={money(s?.liquidation_notional)} detail="Dedicated liquidation fills · USDC proxy" tone="negative-text" />
      <Kpi label="CANONICAL EXECUTIONS" value={s?.executions?.toLocaleString("en-US") ?? "—"} detail="One row per market execution" />
      <Kpi label="PARTICIPATING ACCOUNTS" value={s?.participants.toLocaleString("en-US") ?? "—"} detail="Distinct observed addresses" />
      <Kpi label="AFFECTED MARKETS" value={s?.affected_markets.toLocaleString("en-US") ?? "—"} detail={marketCount == null ? "Liquidation markets" : marketCount.toLocaleString("en-US") + " markets with executions"} />
      <Kpi label="PEAK LIQUIDATION / 5M" value={money(peak?.liquidation)} detail={peak ? utc(peak.timestamp_ms) + " · observed bucket" : "Highest observed bucket"} tone="negative-text" />
    </section>
    {data ? <CrashChart data={data} /> : <section className="panel overview-chart"><div className="panel-head"><div><div className="panel-kicker">SYNCHRONIZED MARKET PATHS</div><h2>Multi-asset crash chart</h2></div></div>
      <p className="table-empty" role="status">The analytical data is unavailable. Prepare the local dataset and start the API to view the event overview.</p></section>}
    {data && <div className="overview-grid">
      <Module title="Liquidation timeline" kicker="ACTIVITY · 5 MINUTES" caption="Dedicated liquidation fills, summed by UTC bucket."><LiquidationTimeline data={data} /></Module>
      <Module title="Long vs short liquidations" kicker="POSITION DIRECTION" caption="Position side comes from source direction labels. Unknown sides remain separate."><SideBalance data={data} /></Module>
      <Module title="Worst-performing markets" kicker="OBSERVED RETURN" caption="First-to-last execution price change, ranked ascending."><MarketRanking markets={data.markets} kind="return" /></Module>
      <Module title="Most actively traded markets" kicker="EXECUTION NOTIONAL" caption="Absolute execution price × size, in USDC proxy units."><MarketRanking markets={data.markets} kind="volume" /></Module>
      <Module title="Market drawdown heatmap" kicker="RUNNING-HIGH DECLINE" caption="The 12 markets with the deepest observed five-minute drawdowns."><Heatmap data={data} /></Module>
      <Module title="Largest observed executions" kicker="CANONICAL EXECUTIONS" caption="Ranked by absolute price × size. Each row is one canonical execution.">
        {data.largestTrades.length ? <div className="overview-table"><table><thead><tr><th>Market</th><th>UTC</th><th>Notional</th></tr></thead>
          <tbody>{data.largestTrades.map(t => <tr key={t.coin + t.trade_id}><td><Link href={"/markets/" + encodeURIComponent(t.coin)}>{t.coin}</Link></td><td>{utc(t.timestamp_ms)}</td><td>{money(t.notional)}</td></tr>)}</tbody></table></div> : <p className="table-empty">No executions available.</p>}
      </Module>
      <Module title="Detected event timeline" kicker="RETROSPECTIVE PHASES" caption="Phases use the reference market and may depend on the full event window.">
        {data.phases.length ? <ol className="overview-phases">{data.phases.map((p, i) => <li key={p.phase + i}><i /><div><b>{p.phase.replaceAll("_", " ")}</b><span>{p.market} · {utc(p.from_ms)} – {utc(p.to_ms)}</span></div></li>)}</ol> : <p className="table-empty">No detected phases available.</p>}
      </Module>
      <Module title="Cross-market recovery" kicker="RECOVERY FROM OBSERVED LOW" caption="Share of the first-close-to-low loss recovered by the final observed close. Values may exceed 100%.">
        {data.recovery.length ? <div className="overview-rankings">{data.recovery.map(r => <div key={r.coin}><Link href={"/markets/" + encodeURIComponent(r.coin)}>{r.coin}</Link>
          <i><b style={{ width: Math.min(100, Math.max(0, r.loss_recovered_pct ?? 0)) + "%" }} /></i><strong>{percent(r.loss_recovered_pct)}</strong></div>)}</div> : <p className="table-empty">No recovery profiles available.</p>}
      </Module>
    </div>}
    <div className="lower-grid"><section className="panel note-panel"><div className="panel-kicker">READING THIS RECONSTRUCTION</div><h2>Observed fills, explicit limits</h2>
      <p>Execution candles are reconstructed from single-count market fills. They do not represent mark prices. Liquidation records are counted as fills, not unique liquidation events.</p>
      <p className="note-warning"><span>!</span> Historical order-book depth is not available for this event. Trade activity is not a depth or liquidity measurement.</p>
      <Link className="text-link" href="/methodology">Read methodology <span>→</span></Link></section>
      <section className="panel event-panel"><div className="panel-kicker">EXPLORE THE DATA</div><h2>Investigate the event</h2><div className="window-list">
        <Link href="/replay"><b>Replay</b><span>Walk observed activity forward in UTC</span></Link>
        <Link href="/markets"><b>Market explorer</b><span>Compare observed execution outcomes</span></Link>
        <Link href="/liquidations"><b>Liquidation analysis</b><span>Market and backstop fill activity</span></Link>
      </div></section></div>
    <footer className="page-footer"><span>HYPERLIQUID · OCT 10 2025</span><span>{data?.provenance ?? "Awaiting local dataset preparation"}</span><span>All times UTC</span></footer>
  </>;
}
