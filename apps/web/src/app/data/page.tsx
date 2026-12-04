import { Shell } from "../components";
type Quality = {
  accountFillRows: number;
  canonicalExecutionRows: number;
  liquidationRows: number;
  nonpositiveExecutionPrices: number;
  tradeIdCollisions: number;
  liquidationRowCountDifference: number;
  unknownLiquidationMethods: number;
  unknownLiquidationSides: number;
  marketExecutionNotional: number | null;
  canonicalLiquidationNotional: number | null;
  publishedDailyNotionalReference: number;
  publishedReferenceDifference: number | null;
  publishedReferenceDifferencePct: number | null;
  deduplication: string;
  liquidationSource: string;
};
async function load(): Promise<Quality | null> {
  try {
    const r = await fetch(
      `${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/data/quality`,
      { cache: "no-store" },
    );
    if (r.ok) return await r.json();
  } catch {
    /* unavailable until the local analytical database is prepared */
  }
  return null;
}
const usd = (n: number | null) =>
  n == null ? "—" : `$${(n / 1e9).toFixed(2)}B`;
export default async function DataPage() {
  const q = await load();
  const items: [string, string][] = q
    ? [
        ["Account-side input rows", q.accountFillRows.toLocaleString()],
        [
          "Canonical market executions",
          q.canonicalExecutionRows.toLocaleString(),
        ],
        ["Canonical liquidation fills", q.liquidationRows.toLocaleString()],
        [
          "Nonpositive execution prices",
          q.nonpositiveExecutionPrices.toLocaleString(),
        ],
        ["Conflicting trade identifiers", q.tradeIdCollisions.toLocaleString()],
        [
          "Liquidation row-count difference",
          q.liquidationRowCountDifference.toLocaleString(),
        ],
        [
          "Unknown liquidation methods",
          q.unknownLiquidationMethods.toLocaleString(),
        ],
        [
          "Unknown liquidation position sides",
          q.unknownLiquidationSides.toLocaleString(),
        ],
      ]
    : [];
  return (
    <Shell active="/data">
      <div className="page-heading">
        <div>
          <div className="eyebrow">
            PROVENANCE <span>·</span> VALIDATION
          </div>
          <h1>Dataset & data quality</h1>
          <p className="subtitle">
            Processing status, source reconciliation, and explicit coverage
          </p>
        </div>
      </div>
      <div className="coverage-line">
        <span className="coverage-pill">
          <i /> {q ? "LOCAL DATABASE READY" : "DATA NOT PREPARED"}
        </span>
        <span>Historical window: 2025-10-10 UTC</span>
      </div>
      <div className="quality-grid">
        {items.length ? (
          items.map(([label, value]) => (
            <div className="panel quality-item" key={label}>
              <span>{label}</span>
              <b className="mono">{value}</b>
            </div>
          ))
        ) : (
          <section className="panel quality-empty">
            <h2>Local analytical tables are unavailable</h2>
            <p>
              Prepare the two verified Parquet sources to populate runtime
              counts, validation metrics, and observed coverage. The figures
              shown here are never example data.
            </p>
            <code>cargo run --release -p crash-cli -- prepare</code>
          </section>
        )}
      </div>
      {q && (
        <>
          <section className="panel method-box">
            <div className="panel-kicker">PUBLISHED-TOTAL CHECK</div>
            <h2>Crossed execution notional reconciliation</h2>
            <div className="comparison-grid">
              <div>
                <small>Computed from this snapshot</small>
                <b className="mono">{usd(q.marketExecutionNotional)}</b>
              </div>
              <div>
                <small>Dataset card reference</small>
                <b className="mono">{usd(q.publishedDailyNotionalReference)}</b>
              </div>
              <div>
                <small>Difference</small>
                <b className="mono negative-text">
                  {q.publishedReferenceDifferencePct == null
                    ? "—"
                    : `${q.publishedReferenceDifferencePct.toFixed(2)}%`}
                </b>
              </div>
            </div>
            <p>
              The published total is a validation reference. The observed
              crossed-fill calculation is reported as computed; it is not
              adjusted to match the card summary.
            </p>
            <p>
              Canonical liquidation notional in this snapshot:{" "}
              <b className="mono">{usd(q.canonicalLiquidationNotional)}</b>.
              Crash-fill flags and canonical liquidation rows differ by{" "}
              {q.liquidationRowCountDifference.toLocaleString()} rows.
            </p>
          </section>
          <section className="panel method-box">
            <h2>Current inclusion rules</h2>
            <p>{q.deduplication}</p>
            <p>{q.liquidationSource}</p>
          </section>
        </>
      )}
      <section className="panel method-box">
        <h2>Coverage limits</h2>
        <ul>
          <li>Execution-derived prices do not equal mark or oracle prices.</li>
          <li>No October 10 historical order-book depth is available.</li>
          <li>
            Liquidation rows are fills; a single event may contain several
            fills.
          </li>
          <li>
            Complete balances, leverage history, and causal labels are
            unavailable.
          </li>
        </ul>
      </section>
    </Shell>
  );
}
