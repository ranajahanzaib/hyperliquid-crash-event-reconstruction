import { Shell } from "../components";

const sections = [
  {
    id: "account-records",
    title: "Account records and executions",
    body: "Account-side fills are retained for participant analysis. Market-level ordinary executions use crossed=true and one row per trade_id. Transaction hashes are not treated as unique trade identifiers.",
  },
  {
    id: "liquidation-reconciliation",
    title: "Liquidation reconciliation",
    body: "The monthly liquidation configuration is canonical. Market and backstop fills are retained without an ordinary-trade filter. Crash-fill liquidation flags remain separate reconciliation evidence so totals are not counted twice.",
  },
  {
    id: "position-side-liquidations",
    title: "Position-side liquidations",
    body: "Long and short liquidation totals use the Long or Short suffix in the source direction. Unknown values remain unclassified. Notional is the sum of absolute price × size per source fill.",
  },
  {
    id: "observed-candles",
    title: "Observed candles",
    body: "UTC candle buckets are built from execution prices. Open and close follow stable chronological ordering; high and low are observed extrema. Base and quote volume, VWAP, and trade count aggregate canonical executions. Empty time intervals stay empty.",
  },
  {
    id: "returns-drawdown-and-recovery",
    title: "Returns, drawdown, and recovery",
    body: "Returns use observed closes. Drawdown is relative to the running observed high. Recovery is measured from a stated reference to the observed low; unreached milestones are reported as not reached within available coverage. The research finding uses time from the five-minute bucket containing the observed low to the first later close halfway back to the first observed close; intrabucket timing is unavailable.",
  },
  {
    id: "cross-market-synchronization",
    title: "Cross-market synchronization",
    body: "Cross-market analysis aggregates observed five-minute candles into contiguous 5, 15, 30, or 60 minute intervals without filling gaps. A baseline uses each market's last close at or before the selected timestamp and rejects references more than two intervals old. Pearson and Spearman matrices use matching adjacent log returns and require 20 paired observations. Pre-crash, crash, and post-crash windows are anchored to BTC's largest observed running-high drawdown and are retrospective. Lead-lag pairs shift aligned returns by the selected interval; eligible estimates require 20 pairs and show Fisher-z 95% intervals when defined. The heatmap compares each observed low with its running high. The scatterplot's notional is event-wide while selected-window drawdown changes with the active window. These exploratory associations do not establish transmission or causation.",
  },
  {
    id: "trade-size-distribution",
    title: "Execution size distribution",
    body: "Canonical market executions are grouped into fixed absolute price × size quote-notional buckets. The distribution describes execution records, not unique participants or price impact.",
  },
  {
    id: "point-in-time-replay",
    title: "Point-in-time replay",
    body: "Replay exposes only bars through its current cursor. Candle extrema after that cursor remain hidden. This implementation is a historical playback view, not a real-time trading signal.",
  },
];

export default function Methodology() {
  return <Shell active="/methodology">
    <div className="page-heading"><div><div className="eyebrow">REPRODUCIBILITY <span>·</span> DEFINITIONS</div><h1>Analytical methodology</h1><p className="subtitle">How the event record is normalized, reconstructed, and bounded</p></div></div>
    <div className="coverage-line"><span className="coverage-pill"><i />SOURCE-DERIVED MEASURES</span><span>Detailed notes in docs/methodology.md</span></div>
    <div className="method-grid">{sections.map((section, index) => <section className="panel method-box" key={section.id} id={section.id}><div className="panel-kicker">{String(index + 1).padStart(2, "0")} / METHOD</div><h2>{section.title}</h2><p>{section.body}</p></section>)}</div>
    <section className="panel method-box"><h2>Provenance</h2><p>Hydromancer Reservoir · CC BY 4.0 · <a className="text-link" href="https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir" target="_blank" rel="noreferrer">Dataset card ↗</a></p></section>
  </Shell>;
}
