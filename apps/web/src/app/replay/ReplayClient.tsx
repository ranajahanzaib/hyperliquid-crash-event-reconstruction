"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ReplayPanels } from "./ReplayPanels";
import { formatUtc, jumpClock, MINUTE, visibleWorkspace, type Chunk, type Manifest } from "./workspace-data";

export default function ReplayClient({ manifest }: { manifest: Manifest }) {
  const first = manifest.fromMs + MINUTE;
  const preferred = ["BTC", "ETH", "SOL", "HYPE"].filter(m => manifest.markets.includes(m));
  const initial = preferred.length ? preferred : manifest.markets.slice(0, 1);
  const [clock, setClock] = useState(first);
  const clockRef = useRef(first);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(60);
  const [market, setMarket] = useState(initial[0] ?? "");
  const [selected, setSelected] = useState(initial);
  const [chunks, setChunks] = useState<Chunk[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [fullscreen, setFullscreen] = useState(false);
  const [scrubMinute, setScrubMinute] = useState<number | null>(null);
  const frame = useRef<HTMLElement>(null);
  const cache = useRef(new Map<number, Chunk>());
  const pending = useRef(new Map<number, Promise<void>>());
  const seekId = useRef(0);
  const seekTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const elapsed = useRef(0);
  const buffering = useRef(false);

  const fetchChunk = useCallback((from: number) => {
    if (cache.current.has(from)) return Promise.resolve();
    const existing = pending.current.get(from);
    if (existing) return existing;
    const promise = (async () => {
      const response = await fetch("/api/replay/chunk?from_ms=" + from, { cache: "no-store" });
      if (!response.ok) throw new Error("Replay chunk unavailable.");
      const chunk = await response.json() as Chunk;
      if (chunk.fromMs !== from || chunk.toMs <= from) throw new Error("Invalid replay chunk.");
      cache.current.set(from, chunk);
      setChunks(old => [...old, chunk]);
    })().finally(() => pending.current.delete(from));
    pending.current.set(from, promise);
    return promise;
  }, []);

  const ensureThrough = useCallback(async (target: number, request?: number) => {
    const finalChunk = manifest.fromMs + Math.floor((manifest.toMs - 1 - manifest.fromMs) / manifest.chunkMs) * manifest.chunkMs;
    const last = Math.min(finalChunk,
      manifest.fromMs + Math.floor((target - 1 - manifest.fromMs) / manifest.chunkMs) * manifest.chunkMs);
    const missing: number[] = [];
    for (let from = manifest.fromMs; from <= last; from += manifest.chunkMs) {
      if (!cache.current.has(from)) missing.push(from);
    }
    for (let i = 0; i < missing.length; i += 6) {
      if (request !== undefined && request !== seekId.current) return;
      await Promise.all(missing.slice(i, i + 6).map(fetchChunk));
    }
  }, [fetchChunk, manifest]);

  useEffect(() => {
    let active = true;
    void ensureThrough(first).then(() => { if (active) setLoading(false); }).catch(() => {
      if (active) { setLoading(false); setError("Replay data could not be loaded."); }
    });
    return () => { active = false; };
  }, [ensureThrough, first]);

  useEffect(() => {
    if (!cache.current.has(manifest.fromMs)) return;
    const currentChunk = manifest.fromMs + Math.floor((clock - 1 - manifest.fromMs) / manifest.chunkMs) * manifest.chunkMs;
    const next = [currentChunk + manifest.chunkMs, currentChunk + 2 * manifest.chunkMs]
      .filter(t => t < manifest.toMs && !cache.current.has(t));
    if (!next.length) return;
    void Promise.all(next.map(fetchChunk)).catch(() => { /* Retry when needed. */ });
  }, [clock, fetchChunk, manifest, chunks]);

  const seek = useCallback(async (target: number) => {
    if (seekTimer.current) { clearTimeout(seekTimer.current); seekTimer.current = null; }
    setScrubMinute(null);
    const id = ++seekId.current;
    const next = Math.max(first, Math.min(manifest.toMs, Math.floor(target / MINUTE) * MINUTE));
    setPlaying(false);
    elapsed.current = 0;
    setError("");
    setLoading(true);
    try {
      await ensureThrough(next, id);
      if (id !== seekId.current) return;
      clockRef.current = next;
      setClock(next);
    } catch {
      if (id === seekId.current) setError("Replay data could not be loaded. Try seeking again.");
    } finally {
      if (id === seekId.current) setLoading(false);
    }
  }, [ensureThrough, first, manifest.toMs]);

  useEffect(() => {
    if (!playing) return;
    let previous = performance.now();
    const timer = window.setInterval(() => {
      const now = performance.now();
      elapsed.current += Math.min(1000, now - previous) * speed;
      previous = now;
      let next = clockRef.current;
      while (elapsed.current >= MINUTE && next < manifest.toMs) {
        const candidate = next + MINUTE;
        const chunk = manifest.fromMs + Math.floor((candidate - 1 - manifest.fromMs) / manifest.chunkMs) * manifest.chunkMs;
        if (!cache.current.has(chunk)) {
          elapsed.current = Math.min(elapsed.current, MINUTE);
          if (!buffering.current) {
            buffering.current = true;
            void ensureThrough(candidate).catch(() => {
              setPlaying(false); setError("Playback paused because the next chunk is unavailable.");
            }).finally(() => { buffering.current = false; });
          }
          break;
        }
        next = candidate;
        elapsed.current -= MINUTE;
      }
      if (next !== clockRef.current) { clockRef.current = next; setClock(next); }
      if (next >= manifest.toMs) { setPlaying(false); elapsed.current = 0; }
    }, 100);
    return () => window.clearInterval(timer);
  }, [playing, speed, manifest, ensureThrough]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.target instanceof HTMLElement && ["INPUT", "SELECT", "BUTTON", "TEXTAREA", "A"].includes(event.target.tagName)) return;
      if (event.code === "Space") { event.preventDefault(); setPlaying(p => !p); }
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        event.preventDefault(); void seek(clockRef.current + (event.key === "ArrowRight" ? MINUTE : -MINUTE));
      }
    };
    window.addEventListener("keydown", onKey);
    const onFullscreen = () => setFullscreen(document.fullscreenElement === frame.current);
    document.addEventListener("fullscreenchange", onFullscreen);
    return () => { window.removeEventListener("keydown", onKey); document.removeEventListener("fullscreenchange", onFullscreen); };
  }, [seek]);

  useEffect(() => () => { if (seekTimer.current) clearTimeout(seekTimer.current); }, []);

  const view = useMemo(() => visibleWorkspace(chunks, clock), [chunks, clock]);

  function chooseMarket(next: string) {
    setMarket(next);
    setSelected(old => old.includes(next) ? old : [...old.slice(0, 3), next]);
  }
  function toggleSelected(next: string) {
    setSelected(old => old.includes(next) ? (next === market || old.length === 1 ? old : old.filter(m => m !== next)) :
      old.length < 4 ? [...old, next] : old);
  }
  function scrub(value: number) {
    if (seekTimer.current) clearTimeout(seekTimer.current);
    setPlaying(false);
    setScrubMinute(value);
    seekTimer.current = setTimeout(() => { void seek(manifest.fromMs + value * MINUTE); }, 100);
  }
  async function toggleFullscreen() {
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await frame.current?.requestFullscreen();
    } catch { setError("Fullscreen is unavailable in this browser."); }
  }
  const minute = (clock - manifest.fromMs) / MINUTE;
  const total = (manifest.toMs - manifest.fromMs) / MINUTE;
  const drawdown = manifest.drawdowns.find(d => d.market === market);
  return <section className="replay-console" ref={frame}>
    <div className="panel replay-panel">
      <div className="panel-head"><div><div className="panel-kicker">REPLAY CLOCK · UTC</div><h2>{formatUtc(clock)}</h2></div>
        <button type="button" onClick={() => void toggleFullscreen()}>{fullscreen ? "Exit fullscreen" : "Fullscreen"}</button></div>
      <div className="replay-controls">
        <button onClick={() => void seek(first)}>Restart</button>
        <button onClick={() => void seek(clockRef.current - MINUTE)}>Step backward</button>
        <button className="play-button" disabled={loading} onClick={() => {
          if (clockRef.current >= manifest.toMs) void seek(first).then(() => setPlaying(true));
          else setPlaying(p => !p);
        }}>{playing ? "Pause" : "Play"}</button>
        <button onClick={() => void seek(clockRef.current + MINUTE)}>Step forward</button>
        <label className="replay-select">Speed <select aria-label="Playback speed" value={speed} onChange={e => setSpeed(Number(e.target.value))}>
          {[1,10,60,300,600].map(v => <option key={v} value={v}>{v}×</option>)}</select></label>
        <span className="replay-count">{minute} / {total} minutes</span>
      </div>
      <label className="replay-timeline">Timeline
        <input aria-label="Replay timeline" type="range" min={1} max={total} value={scrubMinute ?? minute}
          onChange={e => scrub(Number(e.target.value))}/></label>
      <div className="replay-options">
        <label className="replay-select">Market <select aria-label="Market" value={market} onChange={e => chooseMarket(e.target.value)}>
          {manifest.markets.map(m => <option key={m}>{m}</option>)}</select></label>
        <label className="replay-select">Jump to phase <select aria-label="Jump to phase" value="" onChange={e => {
          const phase = manifest.phases[Number(e.target.value)]; if (phase) void seek(jumpClock(manifest, phase.timestampMs));
        }}><option value="">Choose phase</option>{manifest.phases.map((p,i) => <option key={i} value={i}>{p.phase.replaceAll("_"," ")}</option>)}</select></label>
        <button disabled={manifest.peakLiquidationMs == null} onClick={() => manifest.peakLiquidationMs != null && void seek(jumpClock(manifest, manifest.peakLiquidationMs))}>Peak liquidation</button>
        <button disabled={!drawdown} onClick={() => drawdown && void seek(jumpClock(manifest, drawdown.timestampMs))}>Max drawdown</button>
      </div>
      <div className="replay-selected"><span>Normalized markets</span>
        {selected.map(m => <button key={m} aria-pressed="true" onClick={() => toggleSelected(m)} disabled={m === market}>{m}</button>)}
        <label className="replay-select">Add <select aria-label="Add normalized market" value="" disabled={selected.length >= 4} onChange={e => toggleSelected(e.target.value)}>
          <option value="">Select market</option>{manifest.markets.filter(m => !selected.includes(m)).map(m => <option key={m}>{m}</option>)}</select></label>
      </div>
      <p className="replay-note">Keyboard: Space to play or pause, arrows to step. Jump targets use retrospective event information. The clock advances in completed one-minute intervals.</p>
      {loading && <p role="status" className="replay-note">Buffering replay data…</p>}
      {error && <p role="alert" className="replay-note">{error}</p>}
    </div>
    {!loading && <ReplayPanels view={view} manifest={manifest} clock={clock} market={market} selected={selected}/>}
    <p className="table-caption">{manifest.provenance}</p>
  </section>;
}
