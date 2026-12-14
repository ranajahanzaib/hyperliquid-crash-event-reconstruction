import { Shell } from "../components";
import { MarketExplorer } from "./MarketExplorer";
import { parseMarketExplorerState, type MarketRow } from "./market-data";

type Search = Record<string, string | string[] | undefined>;

async function load(): Promise<MarketRow[]> {
  try {
    const r = await fetch(`${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/markets?limit=500`, { cache: "no-store" });
    if (r.ok) return (await r.json()).data;
  } catch { /* The data service may not be running in a fresh checkout. */ }
  return [];
}

export default async function Markets({ searchParams }: { searchParams: Promise<Search> }) {
  const [rows, query] = await Promise.all([load(), searchParams]);
  const initial = parseMarketExplorerState(query);

  return <Shell active="/markets">
    <div className="page-heading"><div><div className="eyebrow">UNIVERSE <span>·</span> OCTOBER 10 UTC</div><h1>Market explorer</h1><p className="subtitle">Search, compare, and inspect observed execution outcomes across markets</p></div></div>
    <MarketExplorer rows={rows} initial={initial}/>
  </Shell>;
}
