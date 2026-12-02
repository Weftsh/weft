// The site's promises, checked in a real browser against the built pages. `CHROME_PATH` picks the browser
// (GitHub's runners and this repo's sandbox have Google Chrome); otherwise Playwright's own.
import { defineConfig } from "@playwright/test";

const executablePath = process.env.CHROME_PATH || undefined;

export default defineConfig({
  testDir: "tests",
  testMatch: "*.spec.ts",
  fullyParallel: true,
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:4410",
    trace: "off",
    launchOptions: { executablePath, args: ["--no-sandbox"] },
  },
  webServer: {
    command: "node tests/serve.mjs",
    url: "http://127.0.0.1:4410/",
    reuseExistingServer: !process.env.CI,
    env: { PORT: "4410" },
  },
});
