import { Shell } from "./components";
import { OverviewDashboard } from "./overview/OverviewDashboard";
import type { Dashboard } from "./overview/data";

async function load(): Promise<Dashboard | null> {
  try {
    const response = await fetch((process.env.CRASH_API_URL ?? "http://localhost:8080") + "/api/v1/overview/dashboard", {
      cache: "no-store", signal: AbortSignal.timeout(45000),
    });
    if (!response.ok) return null;
    return await response.json() as Dashboard;
  } catch {
    return null;
  }
}

export default async function Home() {
  return <Shell active="/"><OverviewDashboard data={await load()} /></Shell>;
}
