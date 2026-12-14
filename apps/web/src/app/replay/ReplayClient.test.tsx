import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import ReplayClient from "./ReplayClient";
import type { Candle } from "../components";

const candles: Candle[] = [0, 1, 2].map(index => ({ time: Date.UTC(2025, 9, 10, 0, index), open: 100, high: 105, low: 95, close: 100 + index, volume: 10, trades: 2 }));

describe("ReplayClient", () => {
  it("steps and scrubs the cursor without exposing later bars", () => {
    render(<ReplayClient candles={candles}/>);
    expect(screen.getByText("1 / 3 bars")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Step forward/ }));
    expect(screen.getByText("2 / 3 bars")).toBeInTheDocument();
    const slider = screen.getByRole("slider", { name: "Replay timeline" });
    fireEvent.change(slider, { target: { value: "2" } });
    expect(screen.getByText("3 / 3 bars")).toBeInTheDocument();
  });

  it("starts and pauses playback using the labeled control", () => {
    render(<ReplayClient candles={candles}/>);
    const controls = screen.getByText("1 / 3 bars").parentElement!;
    fireEvent.click(within(controls).getByRole("button", { name: "Play" }));
    expect(within(controls).getByRole("button", { name: "Pause" })).toBeInTheDocument();
    fireEvent.click(within(controls).getByRole("button", { name: "Pause" }));
    expect(within(controls).getByRole("button", { name: "Play" })).toBeInTheDocument();
  });
});
