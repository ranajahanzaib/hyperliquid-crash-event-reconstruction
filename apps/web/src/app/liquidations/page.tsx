import { Shell } from "../components";
import { LiquidationExplorer } from "./LiquidationExplorer";

export default function Liquidations() {
  return <Shell active="/liquidations">
    <div className="page-heading"><div><div className="eyebrow">CANONICAL SOURCE <span>·</span> HYPERLIQUID · OCTOBER 2025</div><h1>Liquidation analysis</h1><p className="subtitle">Filter canonical liquidation fills and compare market intensity with observed price movement</p></div></div>
    <LiquidationExplorer />
  </Shell>;
}
