"use client";

import { useCallback, useEffect, useState } from "react";

type Account = { address: string; accountFillRows: number; markets: number; accountSideTurnover: number | null; realizedPnl: number | null; fees: number | null; liquidationFills: number; liquidationNotional: number };
type Listing = { data: Account[]; count: number; limit: number; offset: number; hasMore: boolean; warning: string };
type SortKey = "address" | "fillRows" | "markets" | "turnover" | "realizedPnl" | "fees" | "liquidationFills" | "liquidationNotional";
const columns: [SortKey, string][] = [["address", "Source address"], ["fillRows", "Fill rows"], ["markets", "Markets"], ["turnover", "Account-side turnover"], ["realizedPnl", "Realized PnL*"], ["fees", "Fees*"], ["liquidationFills", "Liquidation fills"], ["liquidationNotional", "Liquidation notional"]];
const money = (value: number | null) => value == null ? "—" : `${value < 0 ? "−" : ""}$${Math.abs(value).toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
const shortAddress = (value: string) => value.length > 20 ? `${value.slice(0, 10)}…${value.slice(-8)}` : value;

export function AccountsExplorer() {
  const [prefix, setPrefix] = useState("");
  const [input, setInput] = useState("");
  const [sort, setSort] = useState<SortKey>("turnover");
  const [order, setOrder] = useState<"asc" | "desc">("desc");
  const [offset, setOffset] = useState(0);
  const [listing, setListing] = useState<Listing | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState("");
  const limit = 50;
  const load = useCallback(async (nextPrefix: string, nextSort: SortKey, nextOrder: "asc" | "desc", nextOffset: number) => {
    const params = new URLSearchParams({ resource: "list", limit: String(limit), offset: String(nextOffset), sort: nextSort, order: nextOrder });
    if (nextPrefix) params.set("prefix", nextPrefix);
    const response = await fetch(`/api/accounts?${params}`, { cache: "no-store" });
    if (!response.ok) throw new Error("Participant data is unavailable.");
    return await response.json() as Listing;
  }, []);

  useEffect(() => {
    let active = true;
    void load(prefix, sort, order, offset).then(result => { if (active) { setListing(result); setError(""); } }).catch(() => { if (active) { setListing(null); setError("Participant data is unavailable. Prepare the dataset and start the API service."); } }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [load, prefix, sort, order, offset]);

  const selectSort = (nextSort: SortKey) => { setOffset(0); if (nextSort === sort) setOrder(order === "asc" ? "desc" : "asc"); else { setSort(nextSort); setOrder(nextSort === "address" ? "asc" : "desc"); } };
  const copy = async (address: string) => { try { await navigator.clipboard.writeText(address); setCopied(address); window.setTimeout(() => setCopied(""), 1600); } catch { setError("Clipboard access is unavailable in this browser."); } };

  return <>
    <form className="account-search" onSubmit={event => { event.preventDefault(); setOffset(0); setPrefix(input.trim()); }}>
      <label htmlFor="account-prefix">Filter by address prefix</label><input id="account-prefix" type="search" placeholder="0x…" value={input} onChange={event => setInput(event.target.value)} spellCheck={false} />
      <button type="submit" disabled={loading}>Search</button>{prefix && <button className="secondary-button" type="button" onClick={() => { setInput(""); setPrefix(""); setOffset(0); }}>Clear</button>}
    </form>
    <div className="coverage-line"><span className="coverage-pill"><i />{loading ? "LOADING PARTICIPANTS" : listing?.count ? `${listing.count} ACCOUNTS SHOWN` : "NO MATCHING ACCOUNTS"}</span><span>Page {Math.floor(offset / limit) + 1} · Sorted by {columns.find(([key]) => key === sort)?.[1].replace("*", "").toLowerCase()} ({order})</span></div>
    {error && <p className="account-error" role="alert">{error}</p>}
    <section className="panel table-panel"><div className="table-scroll"><table><thead><tr>{columns.map(([key, label]) => <th key={key}><button className="sort-heading" type="button" onClick={() => selectSort(key)} aria-label={`Sort by ${label}`}>{label}{sort === key ? order === "asc" ? " ↑" : " ↓" : ""}</button></th>)}<th>Copy</th></tr></thead>
      <tbody>{listing?.data.map(account => <tr key={account.address}><td className="mono"><a className="account-address" href={`/accounts/${encodeURIComponent(account.address)}`} title={account.address}>{shortAddress(account.address)}</a></td><td className="mono">{account.accountFillRows.toLocaleString()}</td><td className="mono">{account.markets.toLocaleString()}</td><td className="mono">{money(account.accountSideTurnover)}</td><td className="mono">{money(account.realizedPnl)}</td><td className="mono">{money(account.fees)}</td><td className="mono">{account.liquidationFills.toLocaleString()}</td><td className="mono negative-text">{money(account.liquidationNotional)}</td><td><button className="copy-button" type="button" onClick={() => void copy(account.address)}>{copied === account.address ? "Copied" : "Copy"}</button></td></tr>)}</tbody></table></div>
      {!loading && !listing?.data.length && !error && <div className="table-empty">No participant rows match this prefix. Try a shorter address prefix such as <code>0xabc</code>.</div>}
      <div className="pagination"><span>{listing?.warning ?? "Addresses are pseudonymous source identifiers."} Realized PnL and fees are source-row totals, not complete account profitability.</span><button type="button" disabled={offset === 0 || loading} onClick={() => setOffset(Math.max(0, offset - limit))}>Previous</button><button type="button" disabled={!listing?.hasMore || loading} onClick={() => setOffset(offset + limit)}>Next</button></div>
      <p className="table-caption">Account-side turnover includes both counterparties to a market execution and must not be added to unique market volume. Realized PnL and fees are source-row totals, not complete account profitability.</p>
    </section>
  </>;
}
