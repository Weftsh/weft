// The site's promises (specs/features/site), checked in a real browser against the built pages. `CHROME_PATH`
// picks the browser (GitHub's runners and this repo's sandbox have Google Chrome); otherwise Playwright's own.
import { defineConfig } from "@playwright/test";
import { defineBddConfig } from "playwright-bdd";

const executablePath = process.env.CHROME_PATH || undefined;

const testDir = defineBddConfig({
  featuresRoot: "../../specs/features/site",
  features: "../../specs/features/site/*.feature",
  steps: "tests/steps/*.ts",
  outputDir: ".features-gen",
});

export default defineConfig({
  testDir,
  fullyParallel: true,
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:4410",
    trace: "off",
    launchOptions: { executablePath, args: ["--no-sandbox"] },
  },
  webServer: {
    command: "node --experimental-strip-types tests/serve.mjs",
    url: "http://127.0.0.1:4410/",
    reuseExistingServer: !process.env.CI,
    env: { PORT: "4410" },
  },
});
