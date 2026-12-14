import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: true,
  retries: process.env.CI ? 2 : 0,
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL: "http://127.0.0.1:3100",
    trace: "retain-on-failure",
    ...devices["Desktop Chrome"],
  },
  webServer: [
    {
      command: "node e2e/fixture-api.mjs",
      url: "http://127.0.0.1:8182/health",
      reuseExistingServer: false,
      timeout: 30_000,
    },
    {
      command:
        "NEXT_PUBLIC_E2E_FIXTURES=true pnpm build && cp -R .next/static .next/standalone/apps/web/.next/ && if [ -d public ]; then cp -R public .next/standalone/apps/web/; fi && cd .next/standalone/apps/web && PORT=3100 HOSTNAME=127.0.0.1 node server.js",
      url: "http://127.0.0.1:3100",
      env: { CRASH_API_URL: "http://127.0.0.1:8182" },
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
});
