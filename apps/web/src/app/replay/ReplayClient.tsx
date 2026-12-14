"use client";
import { useEffect, useState } from "react";
import { PriceChart, type Candle } from "../components";
import { clampReplayIndex, formatReplayTime, visibleReplayCandles } from "./replay-data";

export default function ReplayClient({ candles }: { candles: Candle[] }) {
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(10);
  useEffect(() => {
    if (!playing) return;
    const delay = Math.max(16, 1000 / Math.min(speed, 60));
    const step = Math.max(1, Math.round(speed / 60));
    const id = window.setInterval(() => setTime((t) => Math.min(Math.max(candles.length - 1, 0), t + step)), delay);
    return () => window.clearInterval(id);
  }, [playing, speed, candles.length]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!candles.length) return;
      if (e.target instanceof HTMLElement && ["INPUT", "SELECT", "BUTTON"].includes(e.target.tagName)) return;
      if (e.code === "Space") { e.preventDefault(); setPlaying((x) => !x); }
      if (e.key === "ArrowRight") setTime((x) => Math.min(candles.length - 1, x + 1));
      if (e.key === "ArrowLeft") setTime((x) => Math.max(0, x - 1));
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [candles.length]);
  const partial = visibleReplayCandles(candles, time);
  const current = partial.at(-1);
  return <section className="panel replay-panel">
    <div className="panel-head"><div><div className="panel-kicker">POINT-IN-TIME VIEW · BTC-PERP</div><h2>{current ? formatReplayTime(current.time) : "No observed candle available"}</h2></div>
      <label className="unit-tag">SPEED <select aria-label="Playback speed" value={speed} onChange={(e) => setSpeed(Number(e.target.value))}>{[1, 10, 60, 300, 600].map((x) => <option key={x} value={x}>{x}×</option>)}</select></label></div>
    <PriceChart candles={partial}/>
    <div className="replay-controls"><button onClick={() => { setTime(0); setPlaying(false); }} disabled={!candles.length}>Restart</button><button onClick={() => setTime((t) => clampReplayIndex(t - 1, candles.length))} aria-label="Step backward − 1 bar" disabled={!candles.length}>− 1 bar</button><button className="play-button" onClick={() => setPlaying((x) => !x)} disabled={!candles.length}>{playing ? "Pause" : "Play"}</button><button onClick={() => setTime((t) => clampReplayIndex(t + 1, candles.length))} aria-label="Step forward + 1 bar" disabled={!candles.length}>+ 1 bar</button><input aria-label="Replay timeline" type="range" min="0" max={Math.max(candles.length - 1, 0)} value={clampReplayIndex(time, candles.length)} onChange={(e) => { setTime(clampReplayIndex(Number(e.target.value), candles.length)); setPlaying(false); }} disabled={!candles.length}/><span className="mono replay-count">{partial.length.toLocaleString()} / {candles.length.toLocaleString()} bars</span></div>
    <p className="replay-note">Keyboard: Space to play or pause; arrow keys to step. Bars after the replay cursor are not included in the chart.</p>
  </section>;
}
