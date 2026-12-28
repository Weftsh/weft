// Two teams as large as each other for the timings (decision 0042, "Fast by construction"): what one has must not cost
// the other. `node web/dashboard/scripts/two-teams.mjs [projects] [servers] [base] [apart] [busy]`, 15 and 5 when left out, fills an
// empty e2e stack that is open to sign-up and has no server of its own (`WEFT_OPEN_SIGN_UP=1 WEFT_E2E_SRV_A=0
// tools/e2e/up.sh`; docs/e2e/210-*) with the teams of `mona` and `hubot`.
// Each has that many projects live on that many servers, a domain of its own on the first three, and a preview whose
// build waits, since no server takes previews. No server runs anything: this plays their agents, builds and all, and
// goes on calling in as them after it says `ready`, so that they stay online, until it is stopped (Ctrl-C). Each call of
// theirs that is refused or cut off from then on is a line with its time and `agent:`, and every minute one says how long
// their reports took.
// Once a minute each says how its apps are. `busy`: they are visited and print something too, and each says so.
// `apart`: cut off, as when the control plane is started again, each server asks again at a moment of
// its own. A real one asks again after five seconds, and so all of them at the same moment; the control plane then ends
// the claim of each at another one (decision 0043).

import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";

import { chromium } from "@playwright/test";

const words = process.argv.slice(2);
const [apart, busy] = ["apart", "busy"].map((word) => words.includes(word));
const given = words.filter((word) => !["apart", "busy"].includes(word));
const [projects, servers] = [given[0] ?? 15, given[1] ?? 5].map(Number);
const base = (given[2] ?? "http://127.0.0.1:4700").replace(/\/$/, "");
const HOLD_SECONDS = 20;
// How long an agent waits after a call that failed (`WEFT_POLL_SECONDS`).
const POLL_MS = 5_000;
const PATIENCE_MS = 60_000;
// The release the agents say they run, which has each claim ask about theirs: this tree's own.
const VERSION = /^version = "(.+)"$/m.exec(readFileSync(new URL("../../../Cargo.toml", import.meta.url), "utf8"))[1];
// What one visit in a minute comes to.
const TOTALS = {
  requests: 1,
  ok: 1,
  redirects: 0,
  client_errors: 0,
  server_errors: 0,
  p50_us: 900,
  p95_us: 900,
  bytes_out: 512,
};
// How often a server says how its apps are and what they were asked, changed or not.
const REPORTS_EVERY_MS = 60_000;
// What a real one that delivers nothing asks for (`MOST_DELIVERING`).
const DELIVERIES = 8;
// A port of this machine that nothing listens on.
const NOBODY = "4799";

let ready = false;
/** How long each report since the last word on them took, in milliseconds. */
let reported = [];
const numbers = (count) => Array.from({ length: count }, (_, i) => i);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** `each` on every one of `all`, eight at a time. */
async function eightAtOnce(all, each) {
  const left = [...all];
  const worker = async () => {
    while (left.length) await each(left.shift());
  };
  await Promise.all(numbers(8).map(worker));
}

async function send(method, path, headersOf, body) {
  const said = body && JSON.stringify(body);
  const headers = { ...headersOf(said), ...(said && { "content-type": "application/json" }) };
  const answer = await fetch(`${base}${path}`, { method, headers, body: said });
  if (!answer.ok) throw new Error(`${method} ${path} answered ${answer.status}: ${await answer.text()}`);
  return Object.assign(await answer.json(), { etag: answer.headers.get("etag") });
}

/** What an agent's call to `path` carries: its server's key, and a signature of its own (decision 0181). */
function signing(key, method, path) {
  const authorization = `Bearer ${key.install}`;
  return (said = "") => {
    const at = Date.now();
    const body = createHash("sha256").update(said).digest("hex");
    const call = ["weft agent call v1", method, path, at, body, authorization].join("\n");
    const signature = sign(null, Buffer.from(call), key.pair.privateKey).toString("base64url");
    const mine = Buffer.from(key.pair.publicKey.export({ format: "jwk" }).x, "base64url").toString("hex");
    return { authorization, "x-weft-call-key": `ed25519:${mine}`, "x-weft-call-signature": `${at}.${signature}` };
  };
}

/**
 * Signs `login` in for the first time, which gives them a team of their own, and then their `weft login`, whose token may
 * read a server's install script as no browser's session may: what sends a call as them.
 */
async function person(browser, login) {
  const page = await (await browser.newContext()).newPage();
  const atGitHub = async () => {
    await page.getByLabel("GitHub login").fill(login);
    await page.getByRole("button", { name: "Sign in" }).click();
  };
  const [verifier, state] = [randomBytes(32).toString("hex"), randomBytes(16).toString("hex")];
  const challenge = createHash("sha256").update(verifier).digest("base64url");
  await page.goto(`${base}/v1/auth/cli?port=${NOBODY}&state=${state}&challenge=${challenge}`);
  await atGitHub();
  // Where the CLI would listen: the code is read from the address the browser is sent to.
  const back = page.waitForRequest((request) => new URL(request.url()).port === NOBODY);
  await page.getByRole("button", { name: "Sign the CLI in" }).click();
  await atGitHub();
  const code = new URL((await back).url()).searchParams.get("code");
  await page.context().close();
  const { token } = await send("POST", "/v1/auth/cli/token", () => ({}), { code, verifier });
  return (method, path, body) => send(method, `/v1/${path}`, () => ({ authorization: `Bearer ${token}` }), body);
}

/** A server of the team's that takes builds and productions alone. Its agent calls in, and builds what it is given, for good. */
async function server(ask, address) {
  const { id } = await ask("POST", "servers", { host: address, keep_key: true });
  const { script } = await ask("GET", `servers/${id}/install-script`);
  const install = /^\s*WEFT_AGENT_TOKEN=['"]?([^\s'"$]{20,})/m.exec(script)?.[1];
  const key = { install, pair: generateKeyPairSync("ed25519") };
  const agent = (path, body) =>
    send("POST", `/v1/agent/${path}`, signing(key, "POST", `/v1/agent/${path}`), { server: id, ...body });
  const table = `/v1/agent/routes?server=${id}`;
  const hello = {
    version: VERSION,
    memory_mb: 65_536,
    cpus: 4,
    arch: "x86_64",
    address,
    runs: true,
    builds_ahead: true,
  };
  const claim = (more) => agent("claim", { ...hello, ...more });
  await claim();
  await ask("PUT", `servers/${id}/labels`, { labels: "build,prod" });
  // The table this server has, while the claim before was held with it until the hold ran out: only then is it not read
  // again (decision 0043).
  let routes;
  let apps = [];
  const report = async (path, list, said) => {
    const asked = Date.now();
    await agent(path, { [list]: apps.map((app) => ({ ...app, ...said })) });
    reported.push(Date.now() - asked);
  };
  // A real one's lines go before it claims, and what it says of its apps beside that, each kind by itself.
  const beside = (sent) =>
    void sent.catch((error) => ready && console.log(`${new Date().toISOString()} agent: ${error.message}`));
  let told = Date.now() - Math.random() * REPORTS_EVERY_MS;
  const reports = async () => {
    if (!apps.length) return;
    const now = Date.now();
    if (busy) await report("logs", "lines", { process: "web", at: now, text: "ready" });
    if (now - told < REPORTS_EVERY_MS) return;
    told = now;
    if (busy) beside(report("metrics", "minutes", { minute: now - (now % 60_000), totals: TOTALS }));
    beside(report("apps", "apps", { state: "running" }));
  };
  const work = async () => {
    let has = routes;
    if (!has) {
      const read = await send("GET", table, signing(key, "GET", table));
      has = read.etag;
      apps = read.routes.map(({ project, revision }) => ({ project, revision }));
    }
    routes = undefined;
    await reports();
    const asked = Date.now();
    const { job, changed, update } = await claim({ wait_seconds: HOLD_SECONDS, routes: has });
    if (job) await agent(`jobs/${job.id}/report`, { succeeded: true, commit: "a".repeat(40) });
    else if (!changed && !update && Date.now() - asked >= 1000) routes = has;
  };
  // Beside it, as a real one's thread of its own does; no app here queues a job, so none is ever handed out.
  const deliveries = () => agent("deliveries/claim", { most: DELIVERIES, wait_seconds: HOLD_SECONDS });
  const forGood = async (turn) => {
    for (;;) {
      await turn().catch((error) => {
        if (ready) console.log(`${new Date().toISOString()} agent: ${error.message}`);
        return sleep(apart ? Math.random() * HOLD_SECONDS * 1000 : POLL_MS);
      });
    }
  };
  void forGood(work);
  void forGood(deliveries);
}

async function fill(browser, login, network) {
  const ask = await person(browser, login);
  await eightAtOnce(numbers(servers), (i) => server(ask, `${network}.${i + 1}`));
  await eightAtOnce(numbers(projects), async (i) => {
    const name = `${login}-${i}`;
    await ask("POST", "projects", { name, repo: `${login}/app-${i}` });
    await ask("POST", `projects/${name}/deployments`, { branch: "main" });
    if (i < 3) await ask("POST", `projects/${name}/domains`, { domain: `www.${name}.example` });
  });
  await ask("POST", `projects/${login}-0/deployments`, { branch: "feature/waits" });

  // What the timings stand on: as many of each as said, every project live, and the one build that waits.
  const wanted = `${servers} servers online, ${projects} projects live, 1 build waiting`;
  const until = Date.now() + PATIENCE_MS;
  for (let has; has !== wanted; await sleep(500)) {
    if (Date.now() > until) throw new Error(`${login}'s team has ${has}, not ${wanted}`);
    const [online, listed] = await Promise.all([ask("GET", "servers"), ask("GET", "projects")]);
    const count = (all, is) => all.filter(is).length;
    has = `${count(online, (one) => one.status === "online")} servers online, ${count(listed, (one) => one.production)} projects live, ${count(listed, (one) => one.newest?.waits)} build waiting`;
  }
}

const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {});
// What asks whether their productions are up finds them here (`WEFT_UPTIME_VIA`): one that is down has more to write.
createServer((_, answer) => answer.end("up")).listen(8080, "127.0.0.1");
await Promise.all([fill(browser, "mona", "127.0.1"), fill(browser, "hubot", "127.0.2")]);
await browser.close();
ready = true;
console.log(
  `ready: mona and hubot, each with ${projects} projects on ${servers} servers, which call in until this stops`,
);
setInterval(() => {
  const all = reported.sort((a, b) => a - b);
  reported = [];
  if (!all.length) return;
  console.log(`${new Date().toISOString()} ${all.length} reports: ${all[all.length >> 1]} ms, ${all.at(-1)} at most`);
}, 60_000);
