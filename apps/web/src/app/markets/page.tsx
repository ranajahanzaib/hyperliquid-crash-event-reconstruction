import { Shell } from "../components";
type Row = {
  market: string;
  trades: number;
  quoteNotional: number;
  accounts: number;
  open: number;
  close: number;
  low: number;
  high: number;
  returnPct: number;
};
async function load(): Promise<Row[]> {
  try {
    const r = await fetch(
      `${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/markets?limit=182`,
      { cache: "no-store" },
    );
    if (r.ok) return (await r.json()).data;
  } catch {}
  return [];
}
const money = (n: number) =>
  n >= 1e9
    ? `$${(n / 1e9).toFixed(2)}B`
    : n >= 1e6
      ? `$${(n / 1e6).toFixed(1)}M`
      : `$${n.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
export default async function Markets() {
  const rows = await load();
  return (
    <Shell active="/markets">
      <div className="page-heading">
        <div>
          <div className="eyebrow">
            UNIVERSE <span>·</span> OCTOBER 10 UTC
          </div>
          <h1>Market explorer</h1>
          <p className="subtitle">
            Observed execution outcomes across markets present in the source
          </p>
        </div>
      </div>
      <div className="coverage-line">
        <span className="coverage-pill">
          <i />{" "}
          {rows.length ? `${rows.length} MARKETS LOADED` : "DATA NOT PREPARED"}
        </span>
        <span>Return is first-to-last observed execution price</span>
      </div>
      <section className="panel table-panel">
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Market</th>
                <th>Executions</th>
                <th>Notional*</th>
                <th>Accounts</th>
                <th>First price</th>
                <th>Last price</th>
                <th>Observed return</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((x) => (
                <tr key={x.market}>
                  <td className="market-name">{x.market}</td>
                  <td className="mono">{x.trades.toLocaleString()}</td>
                  <td className="mono">{money(x.quoteNotional)}</td>
                  <td className="mono">{x.accounts.toLocaleString()}</td>
                  <td className="mono">{x.open.toPrecision(6)}</td>
                  <td className="mono">{x.close.toPrecision(6)}</td>
                  <td
                    className={`mono ${x.returnPct < 0 ? "negative-text" : "positive-text"}`}
                  >
                    {x.returnPct.toFixed(2)}%
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {!rows.length && (
          <div className="table-empty">
            No processed market data is available. Run{" "}
            <code>cargo run --release -p crash-cli -- prepare</code> to derive
            the table from the verified source files.
          </div>
        )}
        <p className="table-caption">
          * Price × size quote notional proxy across one-per-trade crossed
          executions, including market liquidations and excluding backstop
          transfers. This is not mark-price performance.
        </p>
      </section>
    </Shell>
  );
}
