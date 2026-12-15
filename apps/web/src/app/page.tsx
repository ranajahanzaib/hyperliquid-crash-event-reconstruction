import Link from "next/link";
import { Kpi, PriceChart, Shell, type Candle } from "./components";
type Overview = {
  raw: { accountFills: number; participants: number; markets: number };
  executions: { count: number; quoteNotional: number | null; markets: number };
  liquidations: { fills: number; notional: number | null; accounts: number };
  peakLiquidationMinute: { timestamp: string; notional: number } | null;
  btcCandles: Candle[];
};
async function load(): Promise<Overview | null> {
  try {
    const r = await fetch(
      `${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/overview`,
      { cache: "no-store", signal: AbortSignal.timeout(15000) },
    );
    if (!r.ok) return null;
    return await r.json();
  } catch {
    return null;
  }
}
const usd = (n: number | null | undefined) =>
  n == null
    ? "—"
    : n >= 1e9
      ? `$${(n / 1e9).toFixed(2)}B`
      : n >= 1e6
        ? `$${(n / 1e6).toFixed(1)}M`
        : `$${n.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
export default async function Home() {
  const d = await load();
  return (
    <Shell active="/">
      <div className="page-heading">
        <div>
          <div className="eyebrow">
            EVENT STUDY <span>·</span> 24 HOURS <span>·</span> UTC
          </div>
          <h1>October 10, 2025</h1>
          <p className="subtitle">
            Hyperliquid perpetual markets <span className="separator">/</span>{" "}
            Historical event reconstruction
          </p>
        </div>
        <a
          className="source-link"
          href="https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir"
          target="_blank"
          rel="noreferrer"
        >
          SOURCE DATA ↗
        </a>
      </div>
      <div className="coverage-line">
        <span className="coverage-pill">
          <i /> {d ? "SOURCE PROCESSED" : "DATA NOT PREPARED"}
        </span>
        <span>00:00 — 24:00 UTC</span>
        <span className="coverage-divider" />
        <span>Observed execution prices</span>
        <span className="coverage-divider" />
        <span>Order-book history unavailable</span>
      </div>
      <section className="kpi-grid" aria-label="Event summary">
        <Kpi
          label="MARKET NOTIONAL"
          value={usd(d?.executions.quoteNotional)}
          detail="crossed executions incl. market liquidations · quote proxy"
        />
        <Kpi
          label="LIQUIDATION NOTIONAL"
          value={usd(d?.liquidations.notional)}
          detail={
            d
              ? `${d.liquidations.fills.toLocaleString()} canonical liquidation fills`
              : "Dedicated monthly liquidation source"
          }
          tone="negative"
        />
        <Kpi
          label="CANONICAL EXECUTIONS"
          value={d ? d.executions.count.toLocaleString() : "—"}
          detail="Crossed market executions; backstop transfers excluded"
        />
        <Kpi
          label="PARTICIPATING ACCOUNTS"
          value={d ? d.raw.participants.toLocaleString() : "—"}
          detail="Distinct addresses in account-side records"
        />
        <Kpi
          label="AFFECTED MARKETS"
          value={d ? d.raw.markets.toLocaleString() : "—"}
          detail="Markets present in source fills"
        />
        <Kpi
          label="PEAK LIQUIDATION / MIN"
          value={usd(d?.peakLiquidationMinute?.notional)}
          detail={
            d?.peakLiquidationMinute?.timestamp ??
            "Highest observed one-minute fill notional"
          }
          tone="negative"
        />
      </section>
      <section className="panel chart-panel">
        <div className="panel-head">
          <div>
            <div className="panel-kicker">
              PRICE RECONSTRUCTION <span>·</span> BTC-PERP
            </div>
            <h2>Observed market path</h2>
          </div>
          <span className="unit-tag">EXECUTION PRICE · USD</span>
        </div>
        <PriceChart candles={d?.btcCandles ?? []} />
        <div className="chart-legend">
          <span>
            <i className="legend-line" /> BTC close
          </span>
          <span>1-minute aggregation from observed fills</span>
        </div>
      </section>
      <div className="lower-grid">
        <section className="panel event-panel">
          <div className="panel-head">
            <div>
              <div className="panel-kicker">RECONSTRUCTION WINDOWS</div>
              <h2>Investigate the event</h2>
            </div>
          </div>
          <div className="window-list">
            <a href="/replay">
              <span className="window-index">01</span>
              <span>
                <b>Replay</b>
                <small>Walk observed activity forward in UTC</small>
              </span>
              <span className="arrow">↗</span>
            </a>
            <Link href="/markets">
              <span className="window-index">02</span>
              <span>
                <b>Market explorer</b>
                <small>Compare observed execution outcomes</small>
              </span>
              <span className="arrow">↗</span>
            </Link>
            <a href="/liquidations">
              <span className="window-index">03</span>
              <span>
                <b>Liquidation analysis</b>
                <small>Market and backstop fill activity</small>
              </span>
              <span className="arrow">↗</span>
            </a>
          </div>
        </section>
        <section className="panel note-panel">
          <div className="panel-kicker">READING THIS RECONSTRUCTION</div>
          <h2>Observed fills, explicit limits</h2>
          <p>
            Execution candles are reconstructed from single-count market fills.
            They do not represent mark prices. Liquidation records are sourced
            separately and counted as fills, not unique liquidation events.
          </p>
          <p className="note-warning">
            <span>!</span> Historical order-book depth is not available for this
            event. Trade activity is not a depth or liquidity measurement.
          </p>
          <a className="text-link" href="/methodology">
            Read methodology <span>→</span>
          </a>
        </section>
      </div>
      <footer className="page-footer">
        <span>HYPERLIQUID · OCT 10 2025</span>
        <span>
          {d
            ? `${d.raw.accountFills.toLocaleString()} account-side source records`
            : "Awaiting local dataset preparation"}
        </span>
        <span>All times UTC</span>
      </footer>
    </Shell>
  );
}
