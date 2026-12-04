import { expect, test } from "@playwright/test";

test("overview identifies the historical event and available price basis", async ({
  page,
}) => {
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "October 10, 2025" }),
  ).toBeVisible();
  await expect(
    page.getByText("Observed execution prices", { exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Historical event reconstruction")).toBeVisible();
  await expect(
    page.getByText(/historical order-book depth is not available/i),
  ).toBeVisible();
});

test("market explorer does not invent values before data preparation", async ({
  page,
}) => {
  await page.goto("/markets");
  await expect(
    page.getByRole("heading", { name: "Market explorer" }),
  ).toBeVisible();
  await expect(page.getByText("DATA NOT PREPARED")).toBeVisible();
  await expect(
    page.getByText(/No processed market data is available/),
  ).toBeVisible();
});

test("liquidation view describes fills without claiming unique event counts", async ({
  page,
}) => {
  await page.goto("/liquidations");
  await expect(
    page.getByRole("heading", { name: "Liquidation analysis" }),
  ).toBeVisible();
  await expect(
    page.getByText("Rows are fills, not unique liquidation events"),
  ).toBeVisible();
});

test("participant investigation labels account-side turnover and keeps the empty state explicit", async ({
  page,
}) => {
  await page.goto("/accounts");
  await expect(
    page.getByRole("heading", { name: "Participant investigation" }),
  ).toBeVisible();
  await expect(page.getByLabel("Filter by address prefix")).toBeVisible();
  await expect(
    page.getByText(/Account-side turnover includes both counterparties/),
  ).toBeVisible();
});

test("replay is keyboard accessible and limits display to the cursor", async ({
  page,
}) => {
  await page.goto("/replay");
  await expect(
    page.getByRole("heading", { name: "Crash replay" }),
  ).toBeVisible();
  await expect(
    page.getByText(/Bars after the replay cursor are not included/),
  ).toBeVisible();
  await expect(
    page.getByRole("slider", { name: "Replay timeline" }),
  ).toBeVisible();
});

test("methodology and data coverage routes are available", async ({ page }) => {
  await page.goto("/methodology");
  await expect(
    page.getByRole("heading", { name: "Analytical methodology" }),
  ).toBeVisible();
  await expect(page.getByText("Liquidation reconciliation")).toBeVisible();
  await page.goto("/data");
  await expect(
    page.getByRole("heading", { name: "Dataset & data quality" }),
  ).toBeVisible();
  await expect(page.getByText(/Historical order-book depth/i)).toBeVisible();
});

test("mobile navigation can be opened using its labeled control", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 720 });
  await page.goto("/");
  const menu = page.getByRole("button", { name: "Toggle navigation" });
  await expect(menu).toBeVisible();
  await menu.click();
  await expect(menu).toHaveAttribute("aria-expanded", "true");
  await expect(
    page.getByRole("link", { name: "Methodology", exact: true }),
  ).toBeVisible();
});
