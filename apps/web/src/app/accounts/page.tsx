import { Shell } from "../components";

type Account = {
  address: string;
  accountFillRows: number;
  markets: number;
  accountSideTurnover: number | null;
  realizedPnl: number | null;
  fees: number | null;
  liquidationFills: number;
  liquidationNotional: number;
};
type Search = Promise<{ prefix?: string | string[] }>;

async function load(prefix: string): Promise<Account[]> {
  try {
    const suffix = prefix ? `&prefix=${encodeURIComponent(prefix)}` : "";
    const response = await fetch(
      `${process.env.CRASH_API_URL ?? "http://localhost:8080"}/api/v1/accounts?limit=100${suffix}`,
      { cache: "no-store" },
    );
    if (response.ok) return (await response.json()).data;
  } catch {
    // Empty state is explicit until local data and the API are available.
  }
  return [];
}

const money = (value: number | null) => {
  if (value == null) return "—";
  const formatted = Math.abs(value).toLocaleString(undefined, {
    maximumFractionDigits: 0,
  });
  return value < 0 ? `-$${formatted}` : `$${formatted}`;
};

export default async function Accounts({
  searchParams,
}: {
  searchParams: Search;
}) {
  const params = await searchParams;
  const prefix = typeof params.prefix === "string" ? params.prefix : "";
  const rows = await load(prefix);
  return (
    <Shell active="/accounts">
      <div className="page-heading">
        <div>
          <div className="eyebrow">
            PARTICIPANTS <span>·</span> ACCOUNT-SIDE RECORDS
          </div>
          <h1>Participant investigation</h1>
          <p className="subtitle">
            Pseudonymous source addresses observed during the UTC event window
          </p>
        </div>
      </div>
      <form className="account-search" action="/accounts">
        <label htmlFor="account-prefix">Filter by address prefix</label>
        <input
          id="account-prefix"
          name="prefix"
          type="search"
          placeholder="0x…"
          defaultValue={prefix}
          spellCheck={false}
        />
        <button type="submit">Search</button>
        {prefix && <a href="/accounts">Clear</a>}
      </form>
      <div className="coverage-line">
        <span className="coverage-pill">
          <i />{" "}
          {rows.length
            ? `${rows.length} ${rows.length === 1 ? "ACCOUNT" : "ACCOUNTS"} SHOWN`
            : "NO MATCHING ACCOUNTS"}
        </span>
        <span>Ranked by account-side turnover</span>
      </div>
      <section className="panel table-panel">
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Source address</th>
                <th>Fill rows</th>
                <th>Markets</th>
                <th>Account-side turnover</th>
                <th>Realized PnL*</th>
                <th>Fees*</th>
                <th>Liquidation fills</th>
                <th>Liquidation notional</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((account) => (
                <tr key={account.address}>
                  <td className="mono">
                    <a
                      className="account-address"
                      href={`/accounts?prefix=${account.address}`}
                    >
                      {account.address}
                    </a>
                  </td>
                  <td className="mono">
                    {account.accountFillRows.toLocaleString()}
                  </td>
                  <td className="mono">{account.markets.toLocaleString()}</td>
                  <td className="mono">{money(account.accountSideTurnover)}</td>
                  <td className="mono">{money(account.realizedPnl)}</td>
                  <td className="mono">{money(account.fees)}</td>
                  <td className="mono">
                    {account.liquidationFills.toLocaleString()}
                  </td>
                  <td className="mono negative-text">
                    {money(account.liquidationNotional)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {!rows.length && (
          <div className="table-empty">
            No participant rows are available. Prepare the local dataset, or
            search for an address prefix such as <code>0xabc</code>.
          </div>
        )}
        <p className="table-caption">
          Account-side turnover includes both counterparties to a market
          execution and must not be added to unique market volume. Realized PnL
          and fees are source-row totals, not complete account profitability.
          Addresses are pseudonymous identifiers; no identity or intent is
          inferred.
        </p>
      </section>
    </Shell>
  );
}
