"use client";

import { useEffect, useRef, useState } from "react";
import {
  CandlestickSeries, ColorType, HistogramSeries, LineSeries, PriceScaleMode, createChart, createSeriesMarkers,
  type IChartApi, type ISeriesApi, type ISeriesMarkersPluginApi, type SeriesMarker, type Time, type UTCTimestamp,
} from "lightweight-charts";
import { intervalMs, number, utc, type Candle, type Interval, type Investigation } from "./investigation-data";

type ChartRefs = {
  chart: IChartApi; candles: ISeriesApi<"Candlestick">; vwap: ISeriesApi<"Line">;
  markers: ISeriesMarkersPluginApi<Time>;
};

export function TradingChart({ candles, interval, setInterval, research, loading, error }: {
  candles: Candle[]; interval: Interval; setInterval: (value: Interval) => void;
  research: Investigation | null; loading: boolean; error: string;
}) {
  const host = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLElement>(null);
  const refs = useRef<ChartRefs | null>(null);
  const [hover, setHover] = useState<Candle | null>(null);
  const [scale, setScale] = useState("normal");
  const [showVwap, setShowVwap] = useState(true);
  const [showEvents, setShowEvents] = useState(true);
  const [showLiquidations, setShowLiquidations] = useState(true);
  const [fullscreen, setFullscreen] = useState(false);

  useEffect(() => {
    const element = host.current;
    if (!element || !candles.length || loading || error) return;
    const chart = createChart(element, {
      autoSize: true, height: 410,
      layout: { background: { type: ColorType.Solid, color: "#0d141d" }, textColor: "#9aa8b9", panes: { separatorColor: "#263343" } },
      grid: { vertLines: { color: "#202b38" }, horzLines: { color: "#202b38" } },
      timeScale: { timeVisible: true, secondsVisible: false, borderColor: "#344153" },
      rightPriceScale: { borderColor: "#344153" },
      crosshair: { mode: 0 },
    });
    const price = chart.addSeries(CandlestickSeries, {
      upColor: "#46d6b0", downColor: "#e66d7c", borderVisible: false,
      wickUpColor: "#46d6b0", wickDownColor: "#e66d7c",
    });
    const volume = chart.addSeries(HistogramSeries, { priceFormat: { type: "volume" }, priceLineVisible: false }, 1);
    const vwap = chart.addSeries(LineSeries, { color: "#eab75e", lineWidth: 2, priceLineVisible: false, lastValueVisible: false });
    const time = (ms: number) => (ms / 1000) as UTCTimestamp;
    price.setData(candles.map(c => ({ time: time(c.timestampMs), open: c.open, high: c.high, low: c.low, close: c.close })));
    volume.setData(candles.map(c => ({ time: time(c.timestampMs), value: c.baseVolume, color: c.close >= c.open ? "#318e78" : "#a84e5b" })));
    vwap.setData(candles.filter(c => c.vwap !== null).map(c => ({ time: time(c.timestampMs), value: c.vwap! })));
    const markers = createSeriesMarkers(price);
    refs.current = { chart, candles: price, vwap, markers };
    const lookup = new Map(candles.map(c => [c.timestampMs / 1000, c]));
    chart.subscribeCrosshairMove(param => setHover(typeof param.time === "number" ? lookup.get(param.time) ?? null : null));
    chart.timeScale().fitContent();
    return () => { refs.current = null; chart.remove(); };
  }, [candles, loading, error]);

  useEffect(() => {
    const current = refs.current;
    if (!current) return;
    current.candles.priceScale().applyOptions({ mode: scale === "log" ? PriceScaleMode.Logarithmic : scale === "percent" ? PriceScaleMode.Percentage : PriceScaleMode.Normal });
    current.vwap.applyOptions({ visible: showVwap });
    const available = new Set(candles.map(c => c.timestampMs));
    const bucket = (ms: number) => Math.floor(ms / intervalMs[interval]) * intervalMs[interval];
    const markers: SeriesMarker<Time>[] = [];
    if (showEvents && research) {
      for (const event of research.markers) {
        const ms = bucket(event.timestampMs);
        if (available.has(ms)) markers.push({ time: (ms / 1000) as UTCTimestamp, position: "aboveBar", color: "#eab75e", shape: "circle", text: event.label });
      }
    }
    if (showLiquidations && research) {
      const peaks = research.series.filter(p => (p.liquidationNotional ?? 0) > 0)
        .sort((a, b) => (b.liquidationNotional ?? 0) - (a.liquidationNotional ?? 0)).slice(0, 8);
      const seen = new Set<number>();
      for (const p of peaks) {
        const ms = bucket(p.timestampMs);
        if (available.has(ms) && !seen.has(ms)) {
          seen.add(ms);
          markers.push({ time: (ms / 1000) as UTCTimestamp, position: "belowBar", color: "#e66d7c", shape: "arrowUp", text: "Liq." });
        }
      }
    }
    markers.sort((a, b) => Number(a.time) - Number(b.time));
    current.markers.setMarkers(markers);
  }, [candles, interval, research, scale, showVwap, showEvents, showLiquidations, loading, error]);

  useEffect(() => {
    const onChange = () => setFullscreen(document.fullscreenElement === frame.current);
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, []);

  async function toggleFullscreen() {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await frame.current?.requestFullscreen();
  }
  const shown = hover && candles.includes(hover) ? hover : candles.at(-1);
  return <section className="panel investigation-chart" ref={frame}>
    <div className="panel-head"><div><div className="panel-kicker">OBSERVED EXECUTIONS</div><h2>Price and volume</h2></div></div>
    <div className="investigation-controls">
      <label>Interval <select value={interval} onChange={e => setInterval(e.target.value as Interval)}>
        {(["1m", "5m", "15m", "1h"] as Interval[]).map(i => <option key={i}>{i}</option>)}
      </select></label>
      <label>Price scale <select value={scale} onChange={e => setScale(e.target.value)}>
        <option value="normal">Linear</option><option value="log">Logarithmic</option><option value="percent">Percent</option>
      </select></label>
      <label><input type="checkbox" checked={showVwap} onChange={e => setShowVwap(e.target.checked)} /> VWAP</label>
      <label><input type="checkbox" checked={showEvents} onChange={e => setShowEvents(e.target.checked)} /> Events</label>
      <label><input type="checkbox" checked={showLiquidations} onChange={e => setShowLiquidations(e.target.checked)} /> Liquidations</label>
      <button type="button" onClick={() => refs.current?.chart.timeScale().fitContent()}>Reset view</button>
      <button type="button" onClick={() => void toggleFullscreen()}>{fullscreen ? "Exit fullscreen" : "Fullscreen"}</button>
    </div>
    {shown && !loading && <div className="investigation-ohlc" aria-live="off">
      <span>{utc(shown.timestampMs)}</span><span>O {number(shown.open, 6)}</span><span>H {number(shown.high, 6)}</span>
      <span>L {number(shown.low, 6)}</span><span>C {number(shown.close, 6)}</span><span>VWAP {number(shown.vwap, 6)}</span>
      <span>Volume {number(shown.baseVolume)}</span>
    </div>}
    {loading ? <div className="table-empty" role="status">Loading candle history…</div> :
      error ? <div className="table-empty" role="alert">{error}</div> :
      !candles.length ? <div className="table-empty">No observed candles are available for this market.</div> :
      <div ref={host} className="investigation-chart-host" aria-label="Interactive candlestick and volume chart" />}
    <p className="table-caption">Scroll to zoom and drag to pan. VWAP is calculated per candle. Liquidation markers show the largest five-minute buckets.</p>
  </section>;
}
