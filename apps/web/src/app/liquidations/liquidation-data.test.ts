import { describe, expect, it } from "vitest";
import { buildLiquidationFilterParams, formatLiquidationNotional, formatLiquidationShare, formatLiquidationTime } from "./liquidation-data";

describe("liquidation filters and formatting", () => {
  it("converts date bounds to a UTC inclusive start and exclusive next-day end", () => {
    const params = buildLiquidationFilterParams({ market: "BTC", from: "2025-10-10", to: "2025-10-10", side: "long", method: "market", min: "25", max: "100", account: " 0xabc " });
    expect(params.get("from_ms")).toBe(String(Date.UTC(2025, 9, 10)));
    expect(params.get("to_ms")).toBe(String(Date.UTC(2025, 9, 11)));
    expect(params.get("account")).toBe("0xabc");
    expect(params.get("method")).toBe("market");
  });

  it("formats notional, percentage shares, zero denominators, and UTC timestamps", () => {
    expect(formatLiquidationNotional(2_500_000)).toBe("$2.5M");
    expect(formatLiquidationShare(1, 4)).toBe("25.0%");
    expect(formatLiquidationShare(1, 0)).toBe("—");
    expect(formatLiquidationTime(Date.UTC(2025, 9, 10, 12, 30))).toBe("2025-10-10 12:30 UTC");
  });
});
