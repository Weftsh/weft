// The site's promises (specs/features/site), checked in a real browser against the built pages with
// `/api/tools/*` proxied to weft-control-plane (same Rust handlers Caddy reaches in production).
// `CHROME_PATH` picks the browser; `cargo build -p weft-control-plane` first (`cargo xtask` does).

import { randomBytes } from "node:crypto";

import { defineConfig } from "@playwright/test";
import { defineBddConfig } from "playwright-bdd";

import { PAGES } from "./src/content";

const executablePath = process.env.CHROME_PATH || undefined;
const TOOLS_PORT = 4790;
const TOOLS_DNS_PORT = 4791;
const TOOLS_ORIGIN = `http://127.0.0.1:${TOOLS_PORT}`;
process.env.WEFT_TOOLS_ORIGIN = TOOLS_ORIGIN;
process.env.WEFT_SITE_TOOLS_TOKEN ??= randomBytes(32).toString("hex");

/** The site as it is the day the first app of the marketplace can be installed (tests/first-available.ts). */
const FIRST_AVAILABLE = { tag: /@first-available/, port: 4411, root: "node_modules/.first-available/" };

const testDir = defineBddConfig({
  featuresRoot: "../../specs/features/site",
  features: "../../specs/features/site/*.feature",
  steps: "tests/steps/*.ts",
  outputDir: ".features-gen",
});

export default defineConfig({
  testDir,
  fullyParallel: true,
  // A scenario that opens every page has longer the more pages there are, so adding a page never uses up its limit.
  timeout: 15_000 + 1_500 * Object.keys(PAGES).length,
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:4410",
    trace: "off",
    // The last keeps Chrome from hanging when a page is resized (docs/solutions/chrome-page-answers-nothing.md).
    launchOptions: { executablePath, args: ["--no-sandbox", "--disable-main-frame-before-activation"] },
  },
  projects: [
    { name: "today", grepInvert: FIRST_AVAILABLE.tag },
    {
      name: "first-available",
      grep: FIRST_AVAILABLE.tag,
      use: { baseURL: `http://127.0.0.1:${FIRST_AVAILABLE.port}` },
    },
  ],
  webServer: [
    {
      command: process.env.WEFT_CONTROL_PLANE_BIN ?? "../../target/debug/weft-control-plane",
      url: `${TOOLS_ORIGIN}/healthz`,
      reuseExistingServer: !process.env.CI,
      env: {
        WEFT_TOKEN: process.env.WEFT_SITE_TOOLS_TOKEN,
        WEFT_LISTEN: `127.0.0.1:${TOOLS_PORT}`,
        WEFT_PUBLIC_URL: TOOLS_ORIGIN,
        // It publishes its names, as weft.sh's does: the domain check says a CNAME only where one would resolve.
        WEFT_DNS_LISTEN: `127.0.0.1:${TOOLS_DNS_PORT}`,
      },
    },
    {
      command: "node --experimental-strip-types tests/serve.mjs",
      url: "http://127.0.0.1:4410/",
      reuseExistingServer: !process.env.CI,
      env: { PORT: "4410", WEFT_TOOLS_ORIGIN: TOOLS_ORIGIN },
    },
    {
      command:
        "astro build --silent --config tests/first-available.astro.ts && node --experimental-strip-types tests/serve.mjs",
      url: `http://127.0.0.1:${FIRST_AVAILABLE.port}/`,
      reuseExistingServer: !process.env.CI,
      env: { PORT: String(FIRST_AVAILABLE.port), WEFT_SITE_ROOT: FIRST_AVAILABLE.root },
    },
  ],
});
