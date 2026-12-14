import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AccountsExplorer } from "./AccountsExplorer";

describe("AccountsExplorer request states", () => {
  it("announces its loading state while account data is pending", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    render(<AccountsExplorer/>);
    expect(screen.getByText("LOADING PARTICIPANTS")).toBeInTheDocument();
  });

  it("shows an alert and clears the loading state when the account request fails", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false }));
    render(<AccountsExplorer/>);
    expect(await screen.findByRole("alert")).toHaveTextContent("Participant data is unavailable.");
    expect(await screen.findByText("NO MATCHING ACCOUNTS")).toBeInTheDocument();
  });
});
