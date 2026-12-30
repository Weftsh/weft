// The dashboard's promises (specs/features/dashboard, decision 0042), run in a real browser against the real
// control plane, which serves the built dashboard from out/, with the GitHub stand-in to sign in through (and to
// play Weft's GitHub App), the Hetzner stand-in to make servers in, the Vercel stand-in to import projects from
// and the S3 stand-in to connect a bucket at, the DNS stand-in to check custom domains against, and the SMTP stand-in
// to mail alerts through (decision 0100). That control plane is started anew before each scenario (tests/anew.mjs), so
// each finds one that holds nothing; the stand-ins go on. A second control
// plane bills through the Stripe stand-in (decision 0087), at another loopback address so its sign-in cookie is its
// own, with open sign-up: each scenario there signs in as someone new, whose team, and plan, start from nothing.
// `cargo build -p weft-control-plane` and `pnpm build` first (`cargo xtask gates` does both); `pnpm test` runs the
// features in three shards side by side (tests/shards.mjs), `npx playwright test` in one. `CHROME_PATH`
// picks the browser. The operator's token is made here, for this run, and handed to the control plane through
// its environment: never on a command line.

import { execFileSync } from "node:child_process";
import { generateKeyPairSync, randomBytes } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { defineConfig } from "@playwright/test";
import { defineBddConfig } from "playwright-bdd";

import { CHROME_ARGS } from "./tests/chrome-args.ts";

// Which shard of the run this is (tests/shards.mjs): each has its control planes and stand-ins on ports of its own,
// twenty up from the last, and its own folder for what Playwright writes.
const SHARD = Number(process.env.WEFT_TEST_SHARD ?? "1");
const port = (n: number) => 4710 + (SHARD - 1) * 20 + n;
const CONTROL_PLANE = port(0);
const GITHUB = port(1);
const HETZNER = port(2);
const VERCEL = port(3);
const S3 = port(4);
const BILLED = port(5);
const STRIPE = port(6);
const DNS = port(7);
const DNS_RECORDS = port(8);
const SMTP = port(9);
// Chrome's debugging port, beside the pipe Playwright drives it through: tests/unanswered.ts asks it there what it was
// doing when a scenario runs out of its time. Only this machine reaches it.
const CHROME = port(10);
const ANEW = port(11);
process.env.WEFT_TEST_TOKEN ??= randomBytes(32).toString("hex");
// The key the steps use to play a server's agent, through the agent API.
process.env.WEFT_TEST_AGENT_TOKEN ??= randomBytes(32).toString("hex");
process.env.WEFT_TEST_URL = `http://127.0.0.1:${CONTROL_PLANE}`;
// Where the fixture `anew` asks for a new control plane.
process.env.WEFT_TEST_ANEW ??= `http://127.0.0.1:${ANEW}/`;
process.env.WEFT_TEST_HETZNER = `http://127.0.0.1:${HETZNER}`;
process.env.WEFT_TEST_S3 = `http://127.0.0.1:${S3}`;
process.env.WEFT_TEST_DNS = `http://127.0.0.1:${DNS_RECORDS}`;
process.env.WEFT_TEST_BILLED_URL = `http://127.0.0.2:${BILLED}`;
// What the Stripe stand-in signs its events with and the billed control plane checks them by: made for this run.
process.env.WEFT_TEST_STRIPE_WEBHOOK ??= `whsec_${randomBytes(16).toString("hex")}`;
// Weft's GitHub App's private key, made for this run in a folder of its own, readable by this user alone: the
// control plane signs with it and the GitHub stand-in checks what it signed (decision 0045).
process.env.WEFT_TEST_APP_KEY ??= (() => {
  const path = join(mkdtempSync(join(tmpdir(), "weft-app-")), "app-key.pem");
  const { privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  writeFileSync(path, privateKey.export({ type: "pkcs8", format: "pem" }), { mode: 0o600 });
  return path;
})();
const app = { WEFT_GITHUB_APP_ID: "1", WEFT_GITHUB_APP_KEY: process.env.WEFT_TEST_APP_KEY };
// What the steps sign GitHub's deliveries with (tests/steps/deleted-branch.ts): made for this run.
process.env.WEFT_TEST_GITHUB_WEBHOOK ??= randomBytes(32).toString("hex");
// The SMTP stand-in's password, and an authority and the certificate it signed for the stand-in, made for this run in
// a folder of its own, readable by this user alone (keys never in the repo); its mail lands in `mail/` there, where
// the steps read it (WEFT_TEST_MAIL).
process.env.WEFT_TEST_SMTP_PASSWORD ??= randomBytes(16).toString("hex");
process.env.WEFT_TEST_SMTP_DIR ??= (() => {
  const dir = mkdtempSync(join(tmpdir(), "weft-smtp-"));
  const openssl = (...args: string[]) => execFileSync("openssl", args, { cwd: dir, stdio: "ignore" });
  const ec = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes"];
  openssl("req", "-x509", ...ec, "-days", "2", "-subj", "/CN=Weft test", "-keyout", "ca.key", "-out", "ca.pem");
  openssl("req", "-new", ...ec, "-subj", "/CN=localhost", "-keyout", "smtp.key", "-out", "smtp.csr");
  const ext = ["subjectAltName=DNS:localhost", "basicConstraints=CA:FALSE", "extendedKeyUsage=serverAuth"];
  writeFileSync(join(dir, "smtp.ext"), `${ext.join("\n")}\n`);
  const signed = ["-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-days", "2", "-extfile", "smtp.ext"];
  openssl("x509", "-req", "-in", "smtp.csr", ...signed, "-out", "smtp.pem");
  return dir;
})();
const smtpDir = process.env.WEFT_TEST_SMTP_DIR;
process.env.WEFT_TEST_MAIL = join(smtpDir, "mail");

const controlPlane = process.env.WEFT_CONTROL_PLANE_BIN ?? "../../target/debug/weft-control-plane";

const testDir = defineBddConfig({
  featuresRoot: "../../specs/features/dashboard",
  features: "../../specs/features/dashboard/*.feature",
  steps: "tests/steps/*.ts",
  outputDir: ".features-gen",
});

const github = `http://127.0.0.1:${GITHUB}`;
const hetzner = `http://127.0.0.1:${HETZNER}`;
const vercel = `http://127.0.0.1:${VERCEL}`;
const stripe = `http://127.0.0.1:${STRIPE}`;
/** How each control plane signs people in: through the GitHub stand-in. Custom domains are checked (decision 0098)
 * through the DNS stand-in, never the machine's own resolver, and HTTPS on a port where nothing listens. */
const signIn = {
  WEFT_DASHBOARD_DIR: "out",
  WEFT_DOMAIN_RESOLVER: `127.0.0.1:${DNS}`,
  WEFT_DOMAIN_HTTPS_PORT: "9",
  WEFT_GITHUB_URL: github,
  WEFT_GITHUB_API_URL: github,
  WEFT_GITHUB_CLIENT_ID: "stand-in",
  WEFT_GITHUB_CLIENT_SECRET: "stand-in",
};

export default defineConfig({
  testDir,
  outputDir: `test-results/shard-${SHARD}`,
  workers: 1,
  // The shards split the scenarios between them one by one, not file by file: of whole files they held 58, 58 and 39
  // and the run waited on the larger. Each shard still runs its own one at a time.
  fullyParallel: true,
  forbidOnly: true,
  reporter: [["list"], ["./tests/unanswered.ts", { port: CHROME }], ["./tests/near-limit.ts"]],
  use: {
    baseURL: process.env.WEFT_TEST_URL,
    trace: "off",
    launchOptions: {
      executablePath: process.env.CHROME_PATH || undefined,
      args: [...CHROME_ARGS, `--remote-debugging-port=${CHROME}`],
    },
  },
  webServer: [
    {
      command: `node ../../tools/e2e/github.mjs ${GITHUB}`,
      url: `${github}/login/oauth/authorize`,
      reuseExistingServer: false,
      env: { ...app, WEFT_E2E_SETUP_URL: `${process.env.WEFT_TEST_URL}/v1/github/installed` },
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
      command: `node ../../tools/e2e/s3.mjs ${S3}`,
      // It answers 403 to a request that is not signed, which Playwright counts as up.
      url: process.env.WEFT_TEST_S3,
      reuseExistingServer: false,
    },
    {
      command: `node ../../tools/e2e/dns.mjs ${DNS} ${DNS_RECORDS}`,
      url: `${process.env.WEFT_TEST_DNS}/_stand-in/asked`,
      reuseExistingServer: false,
    },
    {
      command: `node ../../tools/e2e/smtp.mjs ${SMTP} ${smtpDir}/smtp.key ${smtpDir}/smtp.pem ${smtpDir}/mail`,
      // Over TLS from the first byte, so no URL to fetch: up once it takes a connection.
      port: SMTP,
      reuseExistingServer: false,
      env: { SMTP_PASSWORD: process.env.WEFT_TEST_SMTP_PASSWORD },
    },
    {
      // It has five seconds to answer each time it is started.
      command: `node tests/anew.mjs ${ANEW} ${process.env.WEFT_TEST_URL}/ 5 ${controlPlane}`,
      url: `http://127.0.0.1:${ANEW}/`,
      reuseExistingServer: false,
      env: {
        WEFT_TOKEN: process.env.WEFT_TEST_TOKEN,
        WEFT_AGENT_TOKEN: process.env.WEFT_TEST_AGENT_TOKEN,
        WEFT_LISTEN: `127.0.0.1:${CONTROL_PLANE}`,
        WEFT_PUBLIC_URL: process.env.WEFT_TEST_URL,
        ...signIn,
        ...app,
        // The other control plane has none: its sign-in page says nothing of one.
        WEFT_DEMO: "1",
        WEFT_GITHUB_APP_SLUG: "weft-test",
        WEFT_GITHUB_WEBHOOK_SECRET: process.env.WEFT_TEST_GITHUB_WEBHOOK,
        WEFT_HETZNER_API_URL: hetzner,
        // Same stand-in speaks DigitalOcean's /v2 paths (tools/e2e/cloud.mjs).
        WEFT_DIGITALOCEAN_API_URL: hetzner,
        WEFT_VERCEL_API_URL: vercel,
        // The S3 stand-in is on this machine, which a hosted control plane would refuse (decision 0046).
        WEFT_STORAGE_PRIVATE_ENDPOINTS: "1",
        // Uptime checks (decision 0055) go to a stand-in on this machine, never out to whatever a name resolves to.
        WEFT_UPTIME_VIA: github,
        // Alerts are mailed through the SMTP stand-in, its certificate checked against this run's authority.
        WEFT_SMTP_URL: `smtps://e2e:${process.env.WEFT_TEST_SMTP_PASSWORD}@localhost:${SMTP}`,
        WEFT_ALERTS_FROM: "alerts@weft.test",
        WEFT_SMTP_CA: join(smtpDir, "ca.pem"),
      },
    },
    {
      command: `node ../../tools/e2e/stripe.mjs ${STRIPE} ${process.env.WEFT_TEST_BILLED_URL}/v1/webhooks/stripe`,
      // It answers 401 without a key, which Playwright counts as up.
      url: `${stripe}/v1/prices/price_weft_plan`,
      reuseExistingServer: false,
      // A paid checkout's events come three seconds after the person is back: the Plan tab must not wait for them.
      env: { STRIPE_WEBHOOK_SECRET: process.env.WEFT_TEST_STRIPE_WEBHOOK, STRIPE_EVENTS_AFTER_MS: "3000" },
    },
    {
      command: controlPlane,
      url: `${process.env.WEFT_TEST_BILLED_URL}/`,
      reuseExistingServer: false,
      env: {
        WEFT_TOKEN: process.env.WEFT_TEST_TOKEN,
        WEFT_LISTEN: `127.0.0.2:${BILLED}`,
        WEFT_PUBLIC_URL: process.env.WEFT_TEST_BILLED_URL,
        ...signIn,
        WEFT_OPEN_SIGN_UP: "1",
        // The stand-in takes any key that starts `sk_test_`: this one is no secret.
        WEFT_STRIPE_SECRET_KEY: "sk_test_stand_in",
        WEFT_STRIPE_WEBHOOK_SECRET: process.env.WEFT_TEST_STRIPE_WEBHOOK,
        WEFT_STRIPE_PRICE: "price_weft_plan",
        WEFT_STRIPE_API: stripe,
      },
    },
  ],
});
