import { Shell } from "../components";
import { TradeFlowExplorer } from "./TradeFlowExplorer";

export default function Trades() {
  return <Shell active="/trades">
    <div className="page-heading"><div><div className="eyebrow">CANONICAL EXECUTIONS <span>·</span> HYPERLIQUID · OCTOBER 10, 2025</div><h1>Trade flow investigation</h1><p className="subtitle">Explore crossed market executions, notional distributions, and five-minute activity</p></div></div>
    <TradeFlowExplorer />
  </Shell>;
}
