"use client";

import { hierarchy, treemap } from "d3";
import { FormEvent, useMemo, useState } from "react";

export type SparkPoint = { timestampMs: number; close: number; high: number; low: number };
export type MarketRow = { market: string; trades: number; quoteNotional: number; accounts: number; open: number; close: number; low: number; high: number; returnPct: number; liquidations: number; liquidationNotional: number; sparkline: SparkPoint[] };
type SortKey = "market" | "trades" | "quoteNotional" | "liquidations" | "liquidationNotional" | "accounts" | "returnPct";
type ColumnKey = Exclude<SortKey, "market">;
export type MarketExplorerState = { query: string; market: string; minNotional: string; maxNotional: string; minReturn: string; maxReturn: string; sort: string; direction: "asc" | "desc"; page: number; area: string; color: string; selected: string[] };
type Props = { rows: MarketRow[]; initial: MarketExplorerState };
type TreeItem = MarketRow | { children: MarketRow[] };

const money = (n: number) => n >= 1e9 ? `$${(n / 1e9).toFixed(2)}B` : n >= 1e6 ? `$${(n / 1e6).toFixed(1)}M` : `$${n.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
const fieldLabels: Record<ColumnKey, string> = { trades: "Executions", quoteNotional: "Notional", liquidations: "Liq. fills", liquidationNotional: "Liq. notional", accounts: "Accounts", returnPct: "Return" };
const defaultColumns: ColumnKey[] = ["trades", "quoteNotional", "liquidationNotional", "accounts", "returnPct"];
const sortKeys: SortKey[] = ["market", "trades", "quoteNotional", "liquidations", "liquidationNotional", "accounts", "returnPct"];
const isSort = (value: string): value is SortKey => sortKeys.includes(value as SortKey);

function worstDrawdown(row: MarketRow) {
  let peak = -Infinity, worst = 0;
  for (const point of row.sparkline) { peak = Math.max(peak, point.high); if (peak > 0) worst = Math.min(worst, (point.low / peak - 1) * 100); }
  return Number.isFinite(worst) ? worst : 0;
}

function Sparkline({ row, large = false }: { row: MarketRow; large?: boolean }) {
  const values = row.sparkline.map(point => point.close);
  if (!values.length) return <span className="market-spark-empty">No candles</span>;
  const min = Math.min(...values), max = Math.max(...values), span = max - min || 1, width = large ? 520 : 112, height = large ? 94 : 34, pad = 3;
  const points = values.map((value, i) => `${pad + i * (width - pad * 2) / Math.max(values.length - 1, 1)},${height - pad - (value - min) / span * (height - pad * 2)}`).join(" ");
  return <svg className={large ? "market-spark large" : "market-spark"} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`${row.market} five-minute observed price trajectory`}><polyline points={points} fill="none" stroke={row.returnPct < 0 ? "#e66d7c" : "#46d6b0"} strokeWidth={large ? 2 : 1.5} vectorEffect="non-scaling-stroke"/></svg>;
}

function persist(state: MarketExplorerState) {
  const params = new URLSearchParams();
  const values: Record<string, string> = {
    q: state.query, market: state.market, minNotional: state.minNotional, maxNotional: state.maxNotional,
    minReturn: state.minReturn, maxReturn: state.maxReturn, sort: state.sort, direction: state.direction,
    page: String(state.page), area: state.area, color: state.color, selected: state.selected.join(","),
  };
  for (const [key, value] of Object.entries(values)) if (value) params.set(key, value);
  const search = params.toString();
  window.history.replaceState(null, "", `${window.location.pathname}${search ? `?${search}` : ""}`);
}

function csvCell(value: unknown) { return `"${String(value ?? "").replaceAll('"', '""')}"`; }

export function MarketExplorer({ rows, initial }: Props) {
  const [state, setState] = useState<MarketExplorerState>(initial);
  const [columns, setColumns] = useState<ColumnKey[]>(defaultColumns);
  const [compareMode, setCompareMode] = useState(false);
  const [focusMarket, setFocusMarket] = useState<string | null>(initial.market || null);
  const [pageSize, setPageSize] = useState(25);

  const filtered = useMemo(() => {
    const query = state.query.trim().toLowerCase(), minNotional = Number(state.minNotional), maxNotional = Number(state.maxNotional), minReturn = Number(state.minReturn), maxReturn = Number(state.maxReturn);
    return rows.filter(row => {
      if (state.market && row.market.toLowerCase() !== state.market.toLowerCase()) return false;
      if (query && !row.market.toLowerCase().includes(query)) return false;
      if (state.minNotional && row.quoteNotional < minNotional) return false;
      if (state.maxNotional && row.quoteNotional > maxNotional) return false;
      if (state.minReturn && row.returnPct < minReturn) return false;
      if (state.maxReturn && row.returnPct > maxReturn) return false;
      return true;
    }).sort((a, b) => {
      const key = isSort(state.sort) ? state.sort : "quoteNotional", aValue = a[key], bValue = b[key];
      const compare = typeof aValue === "string" ? aValue.localeCompare(String(bValue)) : Number(aValue) - Number(bValue);
      return compare * (state.direction === "asc" ? 1 : -1);
    });
  }, [rows, state]);

  const maxPages = Math.max(1, Math.ceil(filtered.length / pageSize));
  const currentPage = Math.min(state.page, maxPages);
  const visibleRows = filtered.slice((currentPage - 1) * pageSize, currentPage * pageSize);
  const selectedRows = rows.filter(row => state.selected.includes(row.market));

  const tiles = useMemo(() => {
    if (!filtered.length) return [];
    const root = hierarchy<TreeItem>({ children: filtered }, item => "children" in item ? item.children : null)
      .sum(item => "market" in item ? Math.max(state.area === "liquidationNotional" ? item.liquidationNotional : item.quoteNotional, 0.01) : 0)
      .sort((a, b) => (b.value ?? 0) - (a.value ?? 0));
    return treemap<TreeItem>().size([1000, 440]).paddingInner(2).round(true)(root).leaves().map(node => ({ row: node.data as MarketRow, x: node.x0, y: node.y0, width: node.x1 - node.x0, height: node.y1 - node.y0 }));
  }, [filtered, state.area]);

  const colorMagnitude = Math.max(1, ...filtered.map(row => Math.abs(state.color === "drawdown" ? worstDrawdown(row) : row.returnPct)));
  const colorFor = (row: MarketRow) => {
    const value = state.color === "drawdown" ? worstDrawdown(row) : row.returnPct;
    const strength = Math.min(.9, .25 + Math.abs(value) / colorMagnitude * .65);
    const rgb = value < 0 ? "230,109,124" : "70,214,176";
    return `rgba(${rgb},${strength})`;
  };

  function update(next: MarketExplorerState) { setState(next); persist(next); }
  function apply(e: FormEvent<HTMLFormElement>) { e.preventDefault(); update({ ...state, page: 1 }); }
  function reset() {
    const next = { ...state, query: "", market: "", minNotional: "", maxNotional: "", minReturn: "", maxReturn: "", page: 1, selected: [] };
    setFocusMarket(null); update(next);
  }
  function sortBy(key: SortKey) {
    const direction = state.sort === key && state.direction === "desc" ? "asc" : "desc";
    update({ ...state, sort: key, direction, page: 1 });
  }
  function toggleColumn(key: ColumnKey) { setColumns(value => value.includes(key) ? value.filter(item => item !== key) : [...value, key]); }
  function toggleSelection(market: string) {
    const selected = state.selected.includes(market) ? state.selected.filter(item => item !== market) : [...state.selected, market].slice(-4);
    update({ ...state, selected });
    setCompareMode(true);
  }
  function selectMarket(market: string) {
    setFocusMarket(market);
    const next = { ...state, market, page: 1 };
    update(next);
    window.setTimeout(() => document.getElementById("market-table")?.scrollIntoView({ behavior: "smooth", block: "start" }), 0);
  }
  function exportCsv() {
    const header = ["market", "executions", "quote_notional_proxy", "accounts", "return_pct", "low", "high", "liquidation_fills", "liquidation_notional_proxy"];
    const content = [header, ...filtered.map(row => [row.market, row.trades, row.quoteNotional, row.accounts, row.returnPct, row.low, row.high, row.liquidations, row.liquidationNotional])].map(line => line.map(csvCell).join(",")).join("\r\n");
    const url = URL.createObjectURL(new Blob([content], { type: "text/csv;charset=utf-8" }));
    const anchor = document.createElement("a"); anchor.href = url; anchor.download = "market-explorer.csv"; anchor.click(); URL.revokeObjectURL(url);
  }

  const focused = focusMarket ? rows.find(row => row.market === focusMarket) : null;
  const columnValue = (row: MarketRow, column: ColumnKey) => {
    switch (column) {
      case "trades": return row.trades.toLocaleString();
      case "quoteNotional": return money(row.quoteNotional);
      case "liquidations": return row.liquidations.toLocaleString();
      case "liquidationNotional": return money(row.liquidationNotional);
      case "accounts": return row.accounts.toLocaleString();
      case "returnPct": return `${row.returnPct.toFixed(2)}%`;
    }
  };

  return <>
    <div className="coverage-line"><span className="coverage-pill"><i/> {rows.length ? `${rows.length} MARKETS LOADED` : "DATA NOT PREPARED"}</span><span>Return is first-to-last observed execution price</span><span className="coverage-divider"/><span>Tree area: {state.area === "quoteNotional" ? "execution notional" : "liquidation notional"}</span></div>
    {focused && <section className="panel market-focus"><div><div className="panel-kicker">SELECTED MARKET <span>·</span> DETAIL VIEW</div><h2>{focused.market}</h2><Sparkline row={focused} large/><p>Observed range {focused.low.toPrecision(6)}–{focused.high.toPrecision(6)} · {focused.returnPct.toFixed(2)}% return · {worstDrawdown(focused).toFixed(2)}% peak-to-trough drawdown</p></div><div className="market-focus-stats"><span>Execution notional <b>{money(focused.quoteNotional)}</b></span><span>Liquidation notional <b>{money(focused.liquidationNotional)}</b></span><span>Liquidation fills <b>{focused.liquidations.toLocaleString()}</b></span><button type="button" onClick={() => { setFocusMarket(null); update({ ...state, market: "", page: 1 }); }}>Clear market selection</button></div></section>}

    <section className="panel market-control-panel" aria-label="Market filters"><form className="market-controls" onSubmit={apply}>
      <label className="market-search">Search markets<input type="search" placeholder="Search symbol…" value={state.query} onChange={e => setState({ ...state, query: e.target.value })}/></label>
      <label>Min notional<input type="number" min="0" step="any" placeholder="No minimum" value={state.minNotional} onChange={e => setState({ ...state, minNotional: e.target.value })}/></label>
      <label>Max notional<input type="number" min="0" step="any" placeholder="No maximum" value={state.maxNotional} onChange={e => setState({ ...state, maxNotional: e.target.value })}/></label>
      <label>Min return %<input type="number" step="any" placeholder="Any" value={state.minReturn} onChange={e => setState({ ...state, minReturn: e.target.value })}/></label>
      <label>Max return %<input type="number" step="any" placeholder="Any" value={state.maxReturn} onChange={e => setState({ ...state, maxReturn: e.target.value })}/></label>
      <label>Sort by<select value={state.sort} onChange={e => update({ ...state, sort: e.target.value, page: 1 })}><option value="quoteNotional">Execution notional</option><option value="liquidationNotional">Liquidation notional</option><option value="returnPct">Observed return</option><option value="trades">Executions</option><option value="liquidations">Liquidation fills</option><option value="accounts">Accounts</option><option value="market">Market name</option></select></label>
      <label>Order<select value={state.direction} onChange={e => update({ ...state, direction: e.target.value as "asc" | "desc", page: 1 })}><option value="desc">Descending</option><option value="asc">Ascending</option></select></label>
      <div className="market-control-actions"><button type="submit">Apply filters</button><button type="button" className="secondary-button" onClick={reset}>Reset</button></div>
    </form><div className="market-toolbar"><label className="market-check"><input type="checkbox" checked={compareMode} onChange={e => setCompareMode(e.target.checked)}/> Comparison mode</label><label className="market-check">Treemap area<select value={state.area} onChange={e => { const next = { ...state, area: e.target.value }; setState(next); persist(next); }}><option value="quoteNotional">Execution notional</option><option value="liquidationNotional">Liquidation notional</option></select></label><label className="market-check">Color by<select value={state.color} onChange={e => { const next = { ...state, color: e.target.value }; setState(next); persist(next); }}><option value="returnPct">Observed return</option><option value="drawdown">Peak-to-trough drawdown</option></select></label><details className="column-picker"><summary>Columns</summary><div>{defaultColumns.map(key => <label key={key}><input type="checkbox" checked={columns.includes(key)} onChange={() => toggleColumn(key)}/>{fieldLabels[key]}</label>)}</div></details><button type="button" className="export-button" onClick={exportCsv} disabled={!filtered.length}>Export filtered CSV</button></div></section>

    {compareMode && <section className="panel compare-panel"><div className="panel-head"><div><div className="panel-kicker">SIDE-BY-SIDE</div><h2>Market comparison</h2></div><span className="unit-tag">Select up to 4 markets</span></div>{selectedRows.length ? <div className="compare-grid">{selectedRows.map(row => <article key={row.market}><div className="compare-title"><b>{row.market}</b><button type="button" aria-label={`Remove ${row.market} from comparison`} onClick={() => toggleSelection(row.market)}>×</button></div><Sparkline row={row}/><dl><div><dt>Execution notional</dt><dd>{money(row.quoteNotional)}</dd></div><div><dt>Liquidation notional</dt><dd>{money(row.liquidationNotional)}</dd></div><div><dt>Return</dt><dd className={row.returnPct < 0 ? "negative-text" : "positive-text"}>{row.returnPct.toFixed(2)}%</dd></div><div><dt>Peak-to-trough</dt><dd className="negative-text">{worstDrawdown(row).toFixed(2)}%</dd></div></dl></article>)}</div> : <p className="table-empty">Choose markets in the table to compare their observed activity.</p>}</section>}

    <section className="panel treemap-panel"><div className="panel-head"><div><div className="panel-kicker">MARKET UNIVERSE <span>·</span> {filtered.length} MATCHING</div><h2>Market notional treemap</h2></div><span className="unit-tag">Click a tile to focus that market</span></div>{tiles.length ? <div className="treemap-scroll"><svg viewBox="0 0 1000 440" role="group" aria-label="Interactive market treemap" className="market-treemap">{tiles.map(({ row, x, y, width, height }) => <g key={row.market} role="button" tabIndex={0} aria-label={`Focus ${row.market}. Execution notional ${money(row.quoteNotional)}, liquidation notional ${money(row.liquidationNotional)}, return ${row.returnPct.toFixed(2)} percent, drawdown ${worstDrawdown(row).toFixed(2)} percent`} onClick={() => selectMarket(row.market)} onKeyDown={e => { if (e.key === "Enter" || e.key === " ") selectMarket(row.market); }}><rect x={x} y={y} width={width} height={height} rx="2" fill={colorFor(row)} stroke={focusMarket === row.market ? "#fff" : "#101720"} strokeWidth={focusMarket === row.market ? 3 : 1}/>{width > 72 && height > 34 && <><text x={x + 7} y={y + 17} fill="#f4f7fa" fontSize={Math.min(13, Math.max(9, width / 11))} fontWeight="600">{row.market}</text>{width > 112 && height > 54 && <text x={x + 7} y={y + 34} fill="#f0f4f8" fontSize="9">{money(state.area === "quoteNotional" ? row.quoteNotional : row.liquidationNotional)}</text>}</>}<title>{row.market} · Execution {money(row.quoteNotional)} · Liquidation {money(row.liquidationNotional)} · Return {row.returnPct.toFixed(2)}% · Drawdown {worstDrawdown(row).toFixed(2)}%</title></g>)}</svg></div> : <div className="table-empty">No markets match the current filters.</div>}<div className="market-treemap-legend"><span><i className="negative-swatch"/> Negative return / drawdown</span><span><i className="positive-swatch"/> Positive return</span><span>Tile area follows selected notional measure</span></div></section>

    <section className="panel table-panel market-table-panel" id="market-table"><div className="panel-head market-table-head"><div><div className="panel-kicker">MARKET RANKING</div><h2>{filtered.length} matching markets</h2></div><label className="page-size">Rows<select value={pageSize} onChange={e => { setPageSize(Number(e.target.value)); update({ ...state, page: 1 }); }}><option value={25}>25</option><option value={50}>50</option><option value={100}>100</option></select></label></div><div className="table-scroll"><table><thead><tr><th>Market</th><th>Trajectory</th>{columns.map(column => <th key={column}><button type="button" className="sort-heading" onClick={() => sortBy(column)}>{fieldLabels[column]}{state.sort === column ? state.direction === "asc" ? " ↑" : " ↓" : ""}</button></th>)}{compareMode && <th>Compare</th>}</tr></thead><tbody>{visibleRows.map(row => <tr key={row.market} className={focusMarket === row.market ? "focused-market-row" : ""}><td><button type="button" className="market-link" onClick={() => selectMarket(row.market)}>{row.market}</button></td><td><Sparkline row={row}/></td>{columns.map(column => <td key={column} className={`mono ${column === "returnPct" ? row.returnPct < 0 ? "negative-text" : "positive-text" : ""}`}>{columnValue(row, column)}</td>)}{compareMode && <td><input type="checkbox" aria-label={`Compare ${row.market}`} checked={state.selected.includes(row.market)} onChange={() => toggleSelection(row.market)}/></td>}</tr>)}</tbody></table></div>{!visibleRows.length && <div className="table-empty">No processed market data is available or matches these filters.</div>}<div className="pagination"><span>Page {currentPage} of {maxPages} · {filtered.length} markets</span><button type="button" disabled={currentPage <= 1} onClick={() => update({ ...state, page: currentPage - 1 })}>Previous</button><button type="button" disabled={currentPage >= maxPages} onClick={() => update({ ...state, page: currentPage + 1 })}>Next</button></div><p className="table-caption">* Price × size quote notional proxy across one-per-trade crossed executions, including market liquidations and excluding backstop transfers. Market price trajectory shows observed five-minute candles, not mark-price performance.</p></section>
  </>;
}
