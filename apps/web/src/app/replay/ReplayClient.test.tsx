import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import ReplayClient from "./ReplayClient";
import { MINUTE, type Manifest } from "./workspace-data";

const start = Date.UTC(2025,9,10);
const manifest: Manifest = { fromMs:start,toMs:start+3*MINUTE,chunkMs:5*MINUTE,stepMs:MINUTE,markets:["BTC","ETH"],
  phases:[{phase:"selloff",timestampMs:start+MINUTE}],peakLiquidationMs:start+MINUTE,
  drawdowns:[{market:"BTC",timestampMs:start+2*MINUTE}],provenance:"Fixture" };
const chunk = { fromMs:start,toMs:start+5*MINUTE,
  candles:[0,1,2].flatMap(i => ["BTC","ETH"].map(market => ({market,timestampMs:start+i*MINUTE,open:100,high:105,low:95-i,close:100+i,volume:10,trades:2}))),
  liquidations:[],participants:[{timestampMs:start,count:2},{timestampMs:start+MINUTE,count:1}],tape:[] };

afterEach(() => vi.unstubAllGlobals());
describe("ReplayClient", () => {
  it("steps, jumps and scrubs with a single buffered chunk", async () => {
    const fetcher = vi.fn(async () => ({ ok:true,json:async () => chunk }));
    vi.stubGlobal("fetch",fetcher);
    render(<ReplayClient manifest={manifest}/>);
    await screen.findByText("1 / 3 minutes");
    await waitFor(() => expect(screen.getByText("Participants").nextSibling).toHaveTextContent("2"));
    fireEvent.click(screen.getByRole("button",{name:"Step forward"}));
    await screen.findByText("2 / 3 minutes");
    expect(screen.getByText("Participants").nextSibling).toHaveTextContent("3");
    fireEvent.click(screen.getByRole("button",{name:"Max drawdown"}));
    await screen.findByText("3 / 3 minutes");
    fireEvent.click(screen.getByRole("button",{name:"Restart"}));
    await screen.findByText("1 / 3 minutes");
    fireEvent.change(screen.getByRole("slider",{name:"Replay timeline"}),{target:{value:"2"}});
    await waitFor(() => expect(screen.getByText("2 / 3 minutes")).toBeInTheDocument());
    expect(fetcher).toHaveBeenCalledTimes(1);
  });
});
