import { Shell } from "../components";
import { ContagionExplorer } from "./ContagionExplorer";
import type { Market } from "./contagion-data";

async function loadMarkets(): Promise<Market[]> {
  try {
    const response = await fetch(`${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/markets?limit=500&sort=volume`, { cache: "no-store" });
    if (!response.ok) return [];
    const payload = await response.json() as { data?: Market[] };
    return payload.data ?? [];
  } catch {
    return [];
  }
}

export default async function Contagion() {
  const markets = await loadMarkets();
  return <Shell active="/contagion">
    <div className="page-heading"><div><div className="eyebrow">INVESTIGATIONS <span>·</span> ALIGNED MARKET RETURNS</div><h1>Cross-market analysis</h1><p className="subtitle">Compare observed price paths, drawdowns, return correlations, and lagged associations across markets</p></div></div>
    <ContagionExplorer markets={markets} />
  </Shell>;
}
