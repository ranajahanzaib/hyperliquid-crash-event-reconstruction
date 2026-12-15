import { describe, expect, it } from "vitest";
import { jumpClock, MINUTE, visibleWorkspace, type Chunk, type Manifest } from "./workspace-data";

const start = Date.UTC(2025,9,10);
const manifest: Manifest = { fromMs:start,toMs:start+10*MINUTE,chunkMs:5*MINUTE,stepMs:MINUTE,markets:["BTC"],phases:[],
  peakLiquidationMs:null,drawdowns:[],provenance:"fixture" };
const chunk: Chunk = {
  fromMs:start,toMs:start+5*MINUTE,
  candles:[0,1].map(i => ({ market:"BTC",timestampMs:start+i*MINUTE,open:100,high:110+i*100,low:90-i*80,close:100,volume:10,trades:1 })),
  liquidations:[0,1].map(i => ({ timestampMs:start+i*MINUTE,notional:100+i*100,long:100+i*100,short:0,unknown:0,fills:1 })),
  participants:[0,1].map(i => ({ timestampMs:start+i*MINUTE,count:1+i })),
  tape:[0,1].map(i => ({ market:"BTC",timestampMs:start+i*MINUTE+1,tradeId:String(i),price:100,size:1,side:"B" })),
};
describe("point-in-time workspace", () => {
  it("excludes future bars, liquidations, participants and executions even when prefetched", () => {
    const view = visibleWorkspace([chunk],start+MINUTE);
    expect(view.candles).toHaveLength(1);
    expect(view.markets.get("BTC")?.high).toBe(110);
    expect(view.balance.total).toBe(100);
    expect(view.participants).toBe(1);
    expect(view.tape.map(t => t.tradeId)).toEqual(["0"]);
    const later = visibleWorkspace([chunk],start+2*MINUTE);
    expect(later.participants).toBe(3);
    expect(later.markets.get("BTC")!.drawdown).toBeLessThan(view.markets.get("BTC")!.drawdown);
  });
  it("bounds retrospective jump targets to completed minutes", () => {
    expect(jumpClock(manifest,start+123)).toBe(start+MINUTE);
    expect(jumpClock(manifest,start+99*MINUTE)).toBe(manifest.toMs);
  });
});
