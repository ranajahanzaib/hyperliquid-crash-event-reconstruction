"use client";

import { useState } from "react";
import type { Finding } from "./research-data";

const money = (value: number) => `$${Math.abs(value).toLocaleString("en-US", { maximumFractionDigits: 0 })}`;

export function ResearchFindings({ findings }: { findings: Finding[] }) {
  const [message, setMessage] = useState("");
  const download = () => {
    const headers = ["Finding", "Statistic", "Window", "Sample size", "Source dataset", "Methodology", "Caveat"];
    const cell = (value: string) => {
      const safe = /^[=+\-@]/.test(value) ? `'${value}` : value;
      return `"${safe.replaceAll('"', '""')}"`;
    };
    const csv = [headers, ...findings.map((finding) => [finding.title, finding.statistic, finding.window, finding.sampleSize, finding.source, finding.methodology, finding.caveat])]
      .map((row) => row.map(cell).join(",")).join("\r\n");
    const url = URL.createObjectURL(new Blob([`\uFEFF${csv}`], { type: "text/csv;charset=utf-8" }));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "research-findings.csv";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    setMessage("CSV downloaded");
  };

  return <div className="research-export"><span className="sr-only" aria-live="polite">{message}</span><button type="button" onClick={download}>Export findings CSV ↓</button></div>;
}

export function ResearchVisual({ finding }: { finding: Finding }) {
  const visual = finding.visual;
  if (visual.kind === "empty") return <div className="research-visual-empty">No observed sample supports this finding.</div>;
  if (visual.kind === "line") {
    const low = Math.min(...visual.values);
    const high = Math.max(...visual.values);
    const span = high - low || 1;
    const points = visual.values.map((value, index) => `${8 + index * 584 / Math.max(visual.values.length - 1, 1)},${92 - (value - low) / span * 78}`).join(" ");
    return <div className="research-visual"><svg viewBox="0 0 600 104" role="img" aria-label={`${visual.label} across observed five-minute candles`}><line x1="8" x2="592" y1="92" y2="92" stroke="#344153"/><polyline points={points} fill="none" stroke="#f06478" strokeWidth="2" vectorEffect="non-scaling-stroke"/></svg><div className="research-visual-caption"><span>Less drawdown</span><span>Worst: {low.toFixed(2)}%</span></div></div>;
  }
  if (visual.kind === "bars") {
    const largest = Math.max(1, ...visual.items.map((item) => item.value));
    return <div className="research-visual research-bars" role="img" aria-label={`${finding.title} bar chart`}>
      {visual.items.map((item) => <div className="research-bar" key={item.label}><div><span>{item.label}</span><b>{visual.format === "money" ? money(item.value) : `${(item.value * 100).toFixed(1)}%`}</b></div><i><span style={{ width: `${Math.max(1, item.value / largest * 100)}%` }} /></i></div>)}
    </div>;
  }
  if (visual.kind === "split") {
    const total = visual.leftValue + visual.rightValue;
    const leftShare = total > 0 ? visual.leftValue / total * 100 : 0;
    return <div className="research-visual research-split" role="img" aria-label={`${visual.leftLabel} liquidation notional ${money(visual.leftValue)}; ${visual.rightLabel} ${money(visual.rightValue)}`}>
      <div><span>{visual.leftLabel} <b>{money(visual.leftValue)}</b></span><span>{visual.rightLabel} <b>{money(visual.rightValue)}</b></span></div><i><span style={{ width: `${leftShare}%` }} /></i><small>{leftShare.toFixed(1)}% long · {(100 - leftShare).toFixed(1)}% short of classified notional</small>
    </div>;
  }
  if (visual.kind === "scatter") {
    const xs = visual.points.map((point) => point.x);
    const ys = visual.points.map((point) => point.y);
    const maxX = Math.max(0.01, ...xs.map(Math.abs));
    const maxY = Math.max(0.01, ...ys.map(Math.abs));
    return <div className="research-visual research-scatter"><svg viewBox="0 0 600 190" role="img" aria-label={`Paired five-minute returns: ${visual.xLabel} and ${visual.yLabel}`}><line x1="300" x2="300" y1="8" y2="166" stroke="#344153" strokeDasharray="3 5"/><line x1="24" x2="584" y1="87" y2="87" stroke="#344153" strokeDasharray="3 5"/>{visual.points.map((point, index) => <circle key={index} cx={300 + point.x / maxX * 260} cy={87 - point.y / maxY * 72} r="2.7" fill="#46d6b0" fillOpacity=".72"/>)}<text x="300" y="185" textAnchor="middle">{visual.xLabel} return (%)</text><text x="12" y="14">{visual.yLabel} return (%)</text></svg><div className="research-visual-caption"><span>{visual.points.length} aligned return pairs</span><span>Adjacent five-minute intervals</span></div></div>;
  }
  return <div className="research-visual research-progress" role="img" aria-label={`${(visual.fraction * 100).toFixed(0)} percent of the observed decline retraced`}><div><span style={{ width: `${visual.fraction * 100}%` }} /><i /></div><small>Halfway retracement reached after the observed trough</small></div>;
}
