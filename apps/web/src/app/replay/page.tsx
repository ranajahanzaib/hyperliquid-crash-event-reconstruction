import { Shell } from "../components";
import ReplayClient from "./ReplayClient";
import type { Manifest } from "./workspace-data";

async function load(): Promise<Manifest | null> {
  try {
    const response = await fetch((process.env.CRASH_API_URL ?? "http://localhost:8080") + "/api/v1/replay/workspace/manifest", {
      cache: "no-store", signal: AbortSignal.timeout(30000),
    });
    return response.ok ? await response.json() as Manifest : null;
  } catch {
    return null;
  }
}

export default async function Replay() {
  const manifest = await load();
  return <Shell active="/replay">
    <div className="page-heading"><div><div className="eyebrow">EVENT STUDY <span>·</span> HISTORICAL PLAYBACK</div>
      <h1>Crash replay</h1><p className="subtitle">Synchronized incident reconstruction · UTC · completed-minute observations</p></div></div>
    <div className="coverage-line"><span className="coverage-pill"><i/> CHRONOLOGICAL MODE</span><span>At cursor T, future bars are omitted</span></div>
    {manifest ? <ReplayClient manifest={manifest}/> : <p className="table-empty" role="status">Replay data is unavailable. Prepare and analyze the local dataset to enable playback.</p>}
  </Shell>;
}
