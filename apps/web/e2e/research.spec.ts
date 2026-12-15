import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { readFile } from "node:fs/promises";

test("overview loads and labels automated fixture records", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "October 10, 2025" })).toBeVisible();
  await expect(page.getByText("Observed execution prices", { exact: true })).toBeVisible();
  await expect(page.getByText("AUTOMATED TEST FIXTURE DATA · NOT HISTORICAL SOURCE DATA")).toBeVisible();
  await expect(page.getByText("Historical event reconstruction")).toBeVisible();
  await expect(page.getByText(/historical order-book depth is not available/i)).toBeVisible();
});

test("overview chart controls and secondary modules use synchronized fixture data", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Multi-asset crash chart" })).toBeVisible();
  for (const title of ["Liquidation timeline", "Long vs short liquidations", "Worst-performing markets",
    "Most actively traded markets", "Market drawdown heatmap", "Largest observed executions",
    "Detected event timeline", "Cross-market recovery"]) {
    await expect(page.getByRole("heading", { name: title })).toBeVisible();
  }
  const eth = page.getByRole("button", { name: "ETH", exact: true });
  await expect(eth).toHaveAttribute("aria-pressed", "true");
  await eth.click();
  await expect(eth).toHaveAttribute("aria-pressed", "false");
  await eth.click();
  await page.getByLabel("Price mode").selectOption("index");
  await expect(page.locator(".overview-tooltip")).toContainText("94.50");
  const end = page.getByRole("slider", { name: "Window end" });
  await page.getByRole("button", { name: "Zoom in" }).click();
  await expect(end).not.toHaveValue("11");
  await page.getByRole("button", { name: "Reset view" }).click();
  await expect(end).toHaveValue("11");
  await page.getByLabel("Add market").selectOption("SOL");
  await expect(page.getByRole("button", { name: "SOL", exact: true })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Fullscreen" }).click();
  await expect(page.getByRole("button", { name: "Exit fullscreen" })).toBeVisible();
  await page.getByRole("button", { name: "Exit fullscreen" }).click();
});

test("market search, drill-down, URL state, and CSV export work with observed rows", async ({ page }) => {
  await page.goto("/markets");
  await expect(page.getByRole("heading", { name: "Market explorer" })).toBeVisible();
  await expect(page.getByText("2 MARKETS LOADED")).toBeVisible();
  await page.locator('.market-treemap [role="button"][aria-label="BTC"]').click();
  await expect(page.getByRole("heading", { name: "BTC", exact: true })).toBeVisible();
  await expect(page).toHaveURL(/market=BTC/);
  await page.getByRole("button", { name: "Clear market selection" }).click();
  await page.getByLabel("Search markets").fill("ETH");
  await page.getByRole("button", { name: "Apply filters" }).click();
  await expect(page.getByRole("heading", { name: "1 matching markets" })).toBeVisible();
  await expect(page.locator("#market-table").getByRole("button", { name: "ETH", exact: true })).toBeVisible();
  const downloadPromise = page.waitForEvent("download");
  await page.getByRole("button", { name: "Export filtered CSV" }).click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe("market-explorer.csv");
  const file = await download.path();
  expect(await readFile(file!, "utf8")).toContain('"ETH","8","250000"');
});

test("participant listing drills through to an individual account", async ({ page }) => {
  await page.goto("/accounts");
  await expect(page.getByRole("heading", { name: "Participant investigation" })).toBeVisible();
  await expect(page.getByLabel("Filter by address prefix")).toBeVisible();
  await expect(page.getByText(/Account-side turnover includes both counterparties/)).toBeVisible();
  await page.getByRole("link", { name: /0x11111111/ }).click();
  await expect(page.getByRole("heading", { name: "Participant investigation" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Realized PnL timeline" })).toBeVisible();
  await expect(page.getByText("$400", { exact: true })).toBeVisible();
});

test("liquidation filters and chart selection stay synchronized with the fill table", async ({ page }) => {
  await page.goto("/liquidations");
  await expect(page.getByRole("heading", { name: "Liquidation analysis" })).toBeVisible();
  await expect(page.getByText("Rows are fills, not unique liquidation events")).toBeVisible();
  await page.locator(".liq-filters select").first().selectOption("BTC");
  await page.getByRole("button", { name: "Apply filters" }).click();
  await expect(page.getByText("1 observed fills")).toBeVisible();
  const chartBucket = page.locator(".liquidation-chart [role=button]").first();
  await chartBucket.click();
  await expect(page.locator(".liq-table-head .unit-tag")).toHaveText("2025-10-10 00:00 UTC");
  await expect(page.getByRole("button", { name: "Clear interval selection" })).toBeVisible();
  await expect(page.locator(".table-panel tbody tr").first().locator("td").nth(1)).toHaveText("BTC");
});

test("replay supports playback, keyboard stepping, and timeline scrubbing", async ({ page }) => {
  await page.goto("/replay");
  await expect(page.getByRole("heading", { name: "Crash replay" })).toBeVisible();
  await expect(page.getByText(/At cursor T, future bars are omitted/)).toBeVisible();
  await expect(page.getByRole("slider", { name: "Replay timeline" })).toBeVisible();
  await expect(page.getByText("1 / 10 minutes")).toBeVisible();
  await page.getByRole("button", { name: /Step forward/ }).click();
  await expect(page.getByText("2 / 10 minutes")).toBeVisible();
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press("ArrowRight");
  await expect(page.getByText("3 / 10 minutes")).toBeVisible();
  await page.getByRole("slider", { name: "Replay timeline" }).fill("1");
  await expect(page.getByText("1 / 10 minutes")).toBeVisible();
  await page.getByRole("button", { name: "Peak liquidation" }).click();
  await expect(page.getByText("7 / 10 minutes")).toBeVisible();
  await page.getByLabel("Market", { exact: true }).selectOption("ETH");
  await expect(page.getByRole("heading", { name: "ETH candlestick chart" })).toBeVisible();
  await page.getByLabel("Jump to phase").selectOption("0");
  await expect(page.getByText("5 / 10 minutes")).toBeVisible();
  await page.getByRole("button", { name: "Max drawdown" }).click();
  await expect(page.getByText("8 / 10 minutes")).toBeVisible();
  await page.getByRole("button", { name: "Fullscreen" }).click();
  await page.getByRole("button", { name: "Exit fullscreen" }).click();
  await page.getByRole("button", { name: "Play" }).click();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await page.getByRole("button", { name: "Pause" }).click();
});

test("methodology and data coverage routes are available", async ({ page }) => {
  await page.goto("/methodology");
  await expect(page.getByRole("heading", { name: "Analytical methodology" })).toBeVisible();
  await expect(page.getByText("Liquidation reconciliation")).toBeVisible();
  await page.goto("/data");
  await expect(page.getByRole("heading", { name: "Dataset & data quality" })).toBeVisible();
  await expect(page.getByText(/Historical order-book depth/i)).toBeVisible();
});

test("mobile navigation opens and links remain keyboard reachable", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 720 });
  await page.goto("/");
  const menu = page.getByRole("button", { name: "Toggle navigation" });
  await expect(menu).toBeVisible();
  await menu.focus();
  await page.keyboard.press("Enter");
  await expect(menu).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("link", { name: "Methodology", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toHaveAttribute("aria-expanded", "false");
});

test("key routes pass WCAG 2.2 AA checks across supported viewport widths", async ({ page }) => {
  test.setTimeout(180_000);
  const viewports = [320, 768, 1024, 1440, 1920];
  const routes = ["/", "/markets", "/liquidations", "/accounts", "/replay", "/data"];
  const failures: { route: string; width: number; violations: { id: string; details: string[] }[] }[] = [];
  for (const width of viewports) {
    await page.setViewportSize({ width, height: 900 });
    for (const route of routes) {
      await page.goto(route);
      await expect(page.getByText("AUTOMATED TEST FIXTURE DATA · NOT HISTORICAL SOURCE DATA")).toBeVisible();
      const results = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"]).analyze();
      if (results.violations.length) failures.push({ route, width, violations: results.violations.map(item => ({ id: item.id, details: item.nodes.map(node => `${node.target.map(String).join(" > ")} ${JSON.stringify(node.any.map(check => check.data))}`) })) });
    }
  }
  expect(failures).toEqual([]);
});
