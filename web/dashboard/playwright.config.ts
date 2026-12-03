// The dashboard's promises (specs/features/dashboard, decision 0042), run in a real browser against the real
// control plane, which serves the built dashboard from out/, with the GitHub stand-in to sign in through, the
// Hetzner stand-in to make servers in and the Vercel stand-in to import projects from.
// `cargo build -p weft-control-plane` and `pnpm build` first (`cargo xtask gates` does both). `CHROME_PATH`
// picks the browser. The operator's token is made here, for this run, and handed to the control plane through
// its environment: never on a command line.

import { randomBytes } from "node:crypto";

import { defineConfig } from "@playwright/test";
import { defineBddConfig } from "playwright-bdd";

const CONTROL_PLANE = 4710;
const GITHUB = 4711;
const HETZNER = 4712;
const VERCEL = 4713;
process.env.WEFT_TEST_TOKEN ??= randomBytes(32).toString("hex");
// The key the steps use to play a server's agent, through the agent API.
process.env.WEFT_TEST_AGENT_TOKEN ??= randomBytes(32).toString("hex");
process.env.WEFT_TEST_URL = `http://127.0.0.1:${CONTROL_PLANE}`;

const testDir = defineBddConfig({
  featuresRoot: "../../specs/features/dashboard",
  features: "../../specs/features/dashboard/*.feature",
  steps: "tests/steps/*.ts",
  outputDir: ".features-gen",
});

const github = `http://127.0.0.1:${GITHUB}`;
const hetzner = `http://127.0.0.1:${HETZNER}`;
const vercel = `http://127.0.0.1:${VERCEL}`;

export default defineConfig({
  testDir,
  workers: 1,
  fullyParallel: false,
  forbidOnly: true,
  reporter: [["list"]],
  use: {
    baseURL: process.env.WEFT_TEST_URL,
    trace: "off",
    launchOptions: { executablePath: process.env.CHROME_PATH || undefined, args: ["--no-sandbox"] },
  },
  webServer: [
    {
      command: `node ../../tools/e2e/github.mjs ${GITHUB}`,
      url: `${github}/login/oauth/authorize`,
      reuseExistingServer: false,
    },
    {
      command: `node ../../tools/e2e/cloud.mjs ${HETZNER}`,
      // It answers 401 without a token, which Playwright counts as up.
      url: `${hetzner}/v1/servers`,
      reuseExistingServer: false,
    },
    {
      command: `node ../../tools/e2e/vercel.mjs ${VERCEL}`,
      // It answers 403 without a token, which Playwright counts as up.
      url: `${vercel}/v9/projects/storefront`,
      reuseExistingServer: false,
    },
    {
      command: process.env.WEFT_CONTROL_PLANE_BIN ?? "../../target/debug/weft-control-plane",
      url: `${process.env.WEFT_TEST_URL}/`,
      reuseExistingServer: false,
      env: {
        WEFT_TOKEN: process.env.WEFT_TEST_TOKEN,
        WEFT_AGENT_TOKEN: process.env.WEFT_TEST_AGENT_TOKEN,
        WEFT_LISTEN: `127.0.0.1:${CONTROL_PLANE}`,
        WEFT_PUBLIC_URL: process.env.WEFT_TEST_URL,
        WEFT_DASHBOARD_DIR: "out",
        WEFT_GITHUB_URL: github,
        WEFT_GITHUB_API_URL: github,
        WEFT_GITHUB_CLIENT_ID: "stand-in",
        WEFT_GITHUB_CLIENT_SECRET: "stand-in",
        WEFT_HETZNER_API_URL: hetzner,
        WEFT_VERCEL_API_URL: vercel,
      },
    },
  ],
});
