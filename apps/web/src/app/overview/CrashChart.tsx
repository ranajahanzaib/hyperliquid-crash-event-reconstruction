"use client";

import { useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { grouped, money, percent, utc, type Dashboard, type Point } from "./data";

const colors = ["#46d6b0", "#79a8ff", "#eab75e", "#cf8cf4", "#f17e8d", "#76c9e4", "#b9d978", "#e89c77"];
const W = 1000, LEFT = 60, RIGHT = 978, MAIN_TOP = 32, MAIN_BOTTOM = 270;
const panes = [{ top: 302, bottom: 365, label: "Trading volume", key: "volume" }, { top: 391, bottom: 454, label: "Liquidations", key: "liquidation" }] as const;
type Range = [number, number];

export function CrashChart({ data }: { data: Dashboard }) {
  const [points, setPoints] = useState(data.series);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState("");
  const series = useMemo(() => grouped(points), [points]);
  const assets = useMemo(() => [...series.keys()].sort((a, b) => {
    const preferred = ["BTC", "ETH", "SOL", "HYPE"];
    return (preferred.indexOf(a) < 0 ? 99 : preferred.indexOf(a)) - (preferred.indexOf(b) < 0 ? 99 : preferred.indexOf(b)) || a.localeCompare(b);
  }), [series]);
  const times = useMemo(() => data.activity.map(p => p.timestamp_ms), [data.activity]);
  const [selected, setSelected] = useState<string[]>(() => assets.slice(0, 4));
  const [mode, setMode] = useState<"percent" | "index">("percent");
  const [range, setRange] = useState<Range>([0, Math.max(0, times.length - 1)]);
  const [hover, setHover] = useState<number | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const frame = useRef<HTMLElement>(null);
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<{ x: number; range: Range } | null>(null);
  const brushDrag = useRef<{ edge: "start" | "end" | "move"; index: number; range: Range } | null>(null);
  const last = Math.max(0, times.length - 1);
  const volumePeak = Math.max(1, ...data.activity.map(a => a.volume));
  const active = selected.filter(a => series.has(a));
  const clamp = (a: number, b: number): Range => {
    const width = Math.min(last, Math.max(Math.min(3, last), Math.round(b - a)));
    const start = Math.max(0, Math.min(last - width, Math.round(a)));
    return [start, start + width];
  };
  const zoom = (factor: number) => {
    const mid = (range[0] + range[1]) / 2, half = (range[1] - range[0]) * factor / 2;
    setRange(clamp(mid - half, mid + half));
  };
  useEffect(() => {
    const onChange = () => setFullscreen(document.fullscreenElement === frame.current);
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, []);
  useEffect(() => {
    const node = svg.current;
    if (!node) return;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      setRange(([a, b]) => {
        const mid = (a + b) / 2, half = (b - a) * (event.deltaY > 0 ? 1.2 : .8) / 2;
        return clamp(mid - half, mid + half);
      });
    };
    node.addEventListener("wheel", wheel, { passive: false });
    return () => node.removeEventListener("wheel", wheel);
  }, [last]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!times.length || !assets.length) return <div className="table-empty">No observed market series are available. Prepare the source data to view the chart.</div>;
  const start = times[range[0]], end = times[range[1]];
  const x = (t: number) => LEFT + (t - start) / (end - start || 1) * (RIGHT - LEFT);
  const normalize = (coin: string, close: number) => {
    const base = series.get(coin)?.[0]?.close;
    return base && base > 0 ? close / base * 100 - (mode === "percent" ? 100 : 0) : null;
  };
  const visible = active.flatMap(coin => (series.get(coin) ?? []).filter(p => p.timestamp_ms >= start && p.timestamp_ms <= end)
    .map(p => normalize(coin, p.close)).filter((n): n is number => n !== null));
  const lo = visible.length ? Math.min(...visible) : 0, hi = visible.length ? Math.max(...visible) : 1;
  const pad = Math.max((hi - lo) * .08, .1), min = lo - pad, max = hi + pad;
  const y = (v: number) => MAIN_BOTTOM - (v - min) / (max - min) * (MAIN_BOTTOM - MAIN_TOP);
  const activity = data.activity.filter(p => p.timestamp_ms >= start && p.timestamp_ms <= end);
  const volCoin = active[0];
  const volatility = (series.get(volCoin) ?? []).filter(p => p.timestamp_ms >= start && p.timestamp_ms <= end && p.volatility != null);
  const volMax = Math.max(0.000001, ...volatility.map(p => p.volatility ?? 0));
  const hoverTime = hover == null ? null : times[hover];
  const onMove = (event: PointerEvent<SVGSVGElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const pos = (event.clientX - rect.left) / rect.width * W;
    const fraction = Math.max(0, Math.min(1, (pos - LEFT) / (RIGHT - LEFT)));
    const target = start + fraction * (end - start);
    let index = range[0];
    for (let i = range[0] + 1; i <= range[1]; i++) {
      if (Math.abs(times[i] - target) < Math.abs(times[index] - target)) index = i;
    }
    setHover(index);
    if (drag.current) {
      const delta = Math.round((drag.current.x - event.clientX) / rect.width * W / (RIGHT - LEFT) * (drag.current.range[1] - drag.current.range[0]));
      setRange(clamp(drag.current.range[0] + delta, drag.current.range[1] + delta));
    }
  };
  const toggle = (coin: string) => setSelected(old => old.includes(coin) ? old.length > 1 ? old.filter(c => c !== coin) : old : old.length < colors.length ? [...old, coin] : old);
  async function addMarket(coin: string) {
    if (!coin || loading || selected.length >= colors.length) return;
    setLoading(true);
    setLoadError("");
    try {
      const response = await fetch("/api/overview/series?market=" + encodeURIComponent(coin), { cache: "no-store" });
      if (!response.ok) throw new Error();
      const result = await response.json() as { data: Point[] };
      if (!result.data.length) throw new Error();
      setPoints(old => [...old, ...result.data]);
      setSelected(old => old.includes(coin) || old.length >= colors.length ? old : [...old, coin]);
    } catch {
      setLoadError("Market series unavailable. Try another market.");
    } finally {
      setLoading(false);
    }
  }
  async function toggleFullscreen() {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await frame.current?.requestFullscreen();
  }
  const hoverValues = hoverTime == null ? [] : active.map(coin => {
    const point = series.get(coin)?.find(p => p.timestamp_ms === hoverTime);
    return { coin, value: point ? normalize(coin, point.close) : null };
  });
  return <section className="panel overview-chart" ref={frame}>
    <div className="panel-head"><div><div className="panel-kicker">SYNCHRONIZED MARKET PATHS</div><h2>Multi-asset crash chart</h2></div></div>
    <div className="overview-controls">
      <div className="overview-assets" aria-label="Visible markets">{assets.map(coin => <button key={coin} type="button" aria-pressed={active.includes(coin)}
        disabled={!active.includes(coin) && active.length >= colors.length} onClick={() => toggle(coin)}><i style={{ background: active.includes(coin) ? colors[active.indexOf(coin)] : "#8494a7" }} />{coin}</button>)}</div>
      <div className="overview-actions"><label>Price mode <select value={mode} onChange={e => setMode(e.target.value as typeof mode)}><option value="percent">Percent change</option><option value="index">Indexed to 100</option></select></label>
        <label>Add market <select value="" disabled={loading || active.length >= colors.length} onChange={e => void addMarket(e.target.value)}>
          <option value="">Select market</option>{data.markets.filter(m => !series.has(m.coin)).map(m => <option key={m.coin} value={m.coin}>{m.coin}</option>)}
        </select></label>
        <button onClick={() => zoom(.65)}>Zoom in</button><button onClick={() => zoom(1.5)}>Zoom out</button>
        <button onClick={() => setRange([0, last])}>Reset view</button><button onClick={() => void toggleFullscreen()}>{fullscreen ? "Exit fullscreen" : "Fullscreen"}</button></div>
    </div>
    {(loading || loadError) && <p role="status" className="table-caption">{loading ? "Loading market series…" : loadError}</p>}
    <div className="overview-tooltip" aria-live="off"><b>{utc(hoverTime ?? end)}</b>{(hoverTime == null ? active.map(coin => {
      const point = series.get(coin)?.find(p => p.timestamp_ms === end);
      return { coin, value: point ? normalize(coin, point.close) : null };
    }) : hoverValues).map(({ coin, value }) =>
      <span key={coin} style={{ color: colors[active.indexOf(coin)] }}>{coin} {value == null ? "—" : mode === "percent" ? percent(value) : value.toFixed(2)}</span>)}</div>
    <div className="overview-plot-scroll" role="region" aria-label="Synchronized chart plot" tabIndex={0}>
    <svg ref={svg} className="overview-svg" viewBox="0 0 1000 565" role="img" aria-label="Synchronized normalized price, volume, liquidation and volatility charts"
      onPointerMove={onMove} onPointerLeave={() => { if (!drag.current) setHover(null); }}
      onPointerDown={e => { drag.current = { x: e.clientX, range }; e.currentTarget.setPointerCapture(e.pointerId); }}
      onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}>
      <defs><clipPath id="overview-plot"><rect x={LEFT} y={MAIN_TOP} width={RIGHT - LEFT} height={MAIN_BOTTOM - MAIN_TOP} /></clipPath></defs>
      {data.phases.map((phase, i) => {
        const a = Math.max(LEFT, x(phase.from_ms)), b = Math.min(RIGHT, x(phase.to_ms));
        return b > a ? <g key={phase.phase + i}><rect x={a} y={MAIN_TOP} width={b - a} height={MAIN_BOTTOM - MAIN_TOP} fill={colors[i % colors.length]} opacity=".075" />
          {b - a > 65 && <text x={a + 4} y={MAIN_TOP + 12} className="overview-phase-label">{phase.phase.replaceAll("_", " ")}</text>}</g> : null;
      })}
      {[0, .25, .5, .75, 1].map(n => <g key={n}><line x1={LEFT} x2={RIGHT} y1={MAIN_TOP + n * (MAIN_BOTTOM - MAIN_TOP)} y2={MAIN_TOP + n * (MAIN_BOTTOM - MAIN_TOP)} className="overview-gridline" />
        <text x={LEFT - 7} y={MAIN_TOP + n * (MAIN_BOTTOM - MAIN_TOP) + 4} textAnchor="end">{(max - n * (max - min)).toFixed(1)}{mode === "percent" ? "%" : ""}</text></g>)}
      <g clipPath="url(#overview-plot)">{active.map(coin => {
        let d = "", previous: number | null = null;
        for (const p of series.get(coin) ?? []) {
          if (p.timestamp_ms < start || p.timestamp_ms > end) continue;
          const value = normalize(coin, p.close);
          if (value == null) continue;
          d += (previous === null || p.timestamp_ms - previous > 300000 ? "M" : "L") + x(p.timestamp_ms) + " " + y(value) + " ";
          previous = p.timestamp_ms;
        }
        return <path key={coin} d={d} fill="none" stroke={colors[active.indexOf(coin)]} strokeWidth="2.1" vectorEffect="non-scaling-stroke" />;
      })}</g>
      {panes.map(pane => {
        const peak = Math.max(1, ...activity.map(p => p[pane.key] ?? 0));
        const width = Math.max(1, (RIGHT - LEFT) / Math.max(1, range[1] - range[0]) * .75);
        return <g key={pane.key}><text x={LEFT} y={pane.top - 7} className="overview-pane-label">{pane.label} · USDC proxy</text>
          <line x1={LEFT} x2={RIGHT} y1={pane.bottom} y2={pane.bottom} className="overview-gridline" />
          {activity.map(p => <rect key={p.timestamp_ms} x={x(p.timestamp_ms) - width / 2} y={pane.bottom - (p[pane.key] ?? 0) / peak * (pane.bottom - pane.top)} width={width} height={(p[pane.key] ?? 0) / peak * (pane.bottom - pane.top)} fill={pane.key === "volume" ? "#527fbd" : "#c96575"} />)}
          <text x={LEFT - 7} y={pane.top + 8} textAnchor="end">{money(peak)}</text></g>;
      })}
      <text x={LEFT} y="480" className="overview-pane-label">Rolling volatility · {volCoin ?? "—"} · 15m realized</text>
      <line x1={LEFT} x2={RIGHT} y1="545" y2="545" className="overview-gridline" />
      <path d={volatility.map((p, i) => (i ? "L" : "M") + x(p.timestamp_ms) + " " + (545 - (p.volatility ?? 0) / volMax * 59)).join(" ")} fill="none" stroke="#eab75e" strokeWidth="1.8" />
      <text x={LEFT - 7} y="495" textAnchor="end">{percent(volMax * 100)}</text>
      {[0, .25, .5, .75, 1].map(n => <text key={n} x={LEFT + n * (RIGHT - LEFT)} y="562" textAnchor={n === 0 ? "start" : n === 1 ? "end" : "middle"}>{utc(times[range[0] + Math.round(n * (range[1] - range[0]))]).replace(" UTC", "")}</text>)}
      {hoverTime != null && <line x1={x(hoverTime)} x2={x(hoverTime)} y1={MAIN_TOP} y2="545" stroke="#c4d1de" strokeDasharray="4 4" />}
    </svg>
    </div>
    <div className="overview-brush-preview">
      <svg viewBox="0 0 1000 48" preserveAspectRatio="none" aria-hidden="true"
        onPointerDown={e => {
          const rect = e.currentTarget.getBoundingClientRect();
          const index = Math.max(0, Math.min(last, Math.round((e.clientX - rect.left) / rect.width * last)));
          const edge = Math.abs(index - range[0]) < Math.max(2, last * .025) ? "start" :
            Math.abs(index - range[1]) < Math.max(2, last * .025) ? "end" : "move";
          brushDrag.current = { edge, index, range };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={e => {
          const state = brushDrag.current;
          if (!state) return;
          const rect = e.currentTarget.getBoundingClientRect();
          const index = Math.max(0, Math.min(last, Math.round((e.clientX - rect.left) / rect.width * last)));
          const delta = index - state.index;
          setRange(state.edge === "start" ? clamp(index, state.range[1]) :
            state.edge === "end" ? clamp(state.range[0], index) : clamp(state.range[0] + delta, state.range[1] + delta));
        }}
        onPointerUp={() => { brushDrag.current = null; }} onPointerCancel={() => { brushDrag.current = null; }}>
        <rect width="1000" height="48" fill="#111c27" />
        <polyline points={data.activity.map((p, i) => i / Math.max(last, 1) * 1000 + "," + (44 - p.volume / volumePeak * 38)).join(" ")} fill="none" stroke="#607b9c" strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
        <rect x={range[0] / Math.max(last, 1) * 1000} width={(range[1] - range[0]) / Math.max(last, 1) * 1000} height="48" fill="#46d6b0" fillOpacity=".12" stroke="#46d6b0" />
        {[range[0], range[1]].map((v, i) => <rect key={i} x={v / Math.max(last, 1) * 1000 - 3} width="6" height="48" fill="#46d6b0" />)}
      </svg>
    </div>
    <div className="overview-brush"><div><b>Event window</b><span>{utc(start)} – {utc(end)}</span></div>
      <label>Start <input aria-label="Window start" type="range" min={0} max={last} value={range[0]} onChange={e => setRange(clamp(Number(e.target.value), range[1]))} /></label>
      <label>End <input aria-label="Window end" type="range" min={0} max={last} value={range[1]} onChange={e => setRange(clamp(range[0], Number(e.target.value)))} /></label>
    </div>
    <p className="table-caption">Prices are normalized to each market’s first observed five-minute close. Shading marks retrospective BTC reference phases. Drag to pan, scroll to zoom, or adjust the event window.</p>
  </section>;
}
