import { Shell } from "../components";
import { MarketExplorer, type MarketExplorerState, type MarketRow } from "./MarketExplorer";

type Search = Record<string, string | string[] | undefined>;

async function load(): Promise<MarketRow[]> {
  try {
    const r = await fetch(`${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/markets?limit=500`, { cache: "no-store" });
    if (r.ok) return (await r.json()).data;
  } catch { /* The data service may not be running in a fresh checkout. */ }
  return [];
}

const first = (value: string | string[] | undefined) => Array.isArray(value) ? value[0] ?? "" : value ?? "";

export default async function Markets({ searchParams }: { searchParams: Promise<Search> }) {
  const [rows, query] = await Promise.all([load(), searchParams]);
  const sort = first(query.sort);
  const initial: MarketExplorerState = {
    query: first(query.q), market: first(query.market), minNotional: first(query.minNotional), maxNotional: first(query.maxNotional),
    minReturn: first(query.minReturn), maxReturn: first(query.maxReturn), sort: ["market", "trades", "quoteNotional", "liquidations", "liquidationNotional", "accounts", "returnPct"].includes(sort) ? sort : "quoteNotional",
    direction: first(query.direction) === "asc" ? "asc" : "desc", page: Math.max(1, Number(first(query.page)) || 1),
    area: first(query.area) === "liquidationNotional" ? "liquidationNotional" : "quoteNotional",
    color: first(query.color) === "drawdown" ? "drawdown" : "returnPct",
    selected: first(query.selected).split(",").filter(Boolean).slice(0, 4),
  };

  return <Shell active="/markets">
    <div className="page-heading"><div><div className="eyebrow">UNIVERSE <span>·</span> OCTOBER 10 UTC</div><h1>Market explorer</h1><p className="subtitle">Search, compare, and inspect observed execution outcomes across markets</p></div></div>
    <MarketExplorer rows={rows} initial={initial}/>
  </Shell>;
}
