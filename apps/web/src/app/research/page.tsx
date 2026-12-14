import { Shell } from "../components";
import { ResearchFindings, ResearchVisual } from "./ResearchFindings";
import { buildFindings, type Market } from "./research-data";

const apiOrigin = process.env.CRASH_API_URL ?? "http://localhost:8080";

async function read<T>(path: string): Promise<T | null> {
  try {
    const response = await fetch(`${apiOrigin}${path}`, { cache: "no-store" });
    if (!response.ok) return null;
    return await response.json() as T;
  } catch {
    return null;
  }
}

export default async function Research() {
  const [metadata, marketPayload, liquidationSummary, liquidationTimeline, tradeDistribution] = await Promise.all([
    read<{ window?: { start?: string; end?: string; endExclusive?: boolean } }>("/api/v1/metadata"),
    read<{ data?: Market[] }>("/api/v1/markets?limit=500&sort=volume"),
    read<{ fills?: number; longNotional?: number | null; shortNotional?: number | null; topMarkets?: { market: string; fills: number; notional: number }[] }>("/api/v1/liquidations/summary"),
    read<{ data?: { timestampMs: number; notional: number; fills: number }[] }>("/api/v1/liquidations/timeline"),
    read<{ summary?: { trades: number; notional: number | null }; buckets?: { bucket: string; trades: number; tradeShare: number }[] }>("/api/v1/trades/distribution"),
  ]);
  const findings = buildFindings({ metadata, markets: marketPayload?.data ?? null, liquidationSummary, liquidationTimeline, tradeDistribution });
  const available = Boolean(marketPayload?.data?.length || liquidationSummary?.fills || tradeDistribution?.summary?.trades);

  return <Shell active="/research">
    <div className="page-heading"><div><div className="eyebrow">RESEARCH <span>·</span> COMPUTED RESULTS</div><h1>Research findings</h1><p className="subtitle">Deterministic observations from the event dataset, with source and method attached to every result</p></div></div>
    <div className="research-toolbar"><div className="coverage-line"><span className="coverage-pill"><i />{available ? "SOURCE DATA AVAILABLE" : "DATA NOT PREPARED"}</span><span>{metadata?.window?.start && metadata.window.end ? `${metadata.window.start.slice(0, 10)} UTC · configured event window` : "Configured event window unavailable"}</span></div><ResearchFindings findings={findings} /></div>
    {!available && <p className="research-empty-note">Computed findings will appear when the local analytical dataset and API are available. No example values are substituted.</p>}
    <div className="research-grid">{findings.map((finding, index) => <section className="panel research-card" key={finding.id} aria-labelledby={`finding-${finding.id}`}>
      <div className="research-card-top"><span className="panel-kicker">OBSERVATION {String(index + 1).padStart(2, "0")}</span><span className="research-index">{String(index + 1).padStart(2, "0")}</span></div>
      <h2 id={`finding-${finding.id}`}>{finding.title}</h2><p className="research-statistic">{finding.statistic}</p>
      <ResearchVisual finding={finding} />
      <dl className="research-details"><div><dt>Window</dt><dd>{finding.window}</dd></div><div><dt>Sample</dt><dd>{finding.sampleSize}</dd></div><div><dt>Source</dt><dd>{finding.source}</dd></div><div><dt>Method</dt><dd><a href={finding.methodologyHref}>{finding.methodology}</a></dd></div></dl>
      <p className="research-caveat"><b>Caveat</b> {finding.caveat}</p>
    </section>)}</div>
    <p className="research-footnote">Findings are reproducible summaries of observed source rows. They do not establish causation, account profitability, or real-time trading signals.</p>
  </Shell>;
}
