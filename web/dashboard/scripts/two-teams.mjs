// Two teams as large as each other for the timings (decision 0042, "Fast by construction"): what one has must not cost
// the other. `node web/dashboard/scripts/two-teams.mjs [projects] [servers] [base]`, 15 and 5 when left out, fills an
// empty e2e stack that is open to sign-up and has no server of its own (`WEFT_OPEN_SIGN_UP=1 WEFT_E2E_SRV_A=0
// tools/e2e/up.sh`; docs/e2e.md, flow 210) with the teams of `mona` and `hubot`.
// Each has that many projects live on that many servers, a domain of its own on the first three, and a preview whose
// build waits, since no server takes previews. No server runs anything: this plays their agents, builds and all, and
// goes on calling in as them after it says `ready`, so that they stay online, until it is stopped (Ctrl-C).

import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { createServer } from "node:http";

import { chromium } from "@playwright/test";

const [projects, servers] = [process.argv[2] ?? 15, process.argv[3] ?? 5].map(Number);
const base = (process.argv[4] ?? "http://127.0.0.1:4700").replace(/\/$/, "");
const HOLD_SECONDS = 20;
const PATIENCE_MS = 60_000;
// A port of this machine that nothing listens on.
const NOBODY = "4799";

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
  const claim = (more) => agent("claim", { memory_mb: 65_536, cpus: 4, arch: "x86_64", address, ...more });
  await claim();
  await ask("PUT", `servers/${id}/labels`, { labels: "build,prod" });
  const work = async () => {
    // A claim is held only from an agent that has its table as it is now: it reads that first, as a real one does.
    const { etag } = await send("GET", table, signing(key, "GET", table));
    const { job } = await claim({ wait_seconds: HOLD_SECONDS, routes: etag });
    if (job) await agent(`jobs/${job.id}/report`, { succeeded: true, commit: "a".repeat(40) });
  };
  // Cut off, as when the control plane is started again, it asks again: each server at a moment of its own from then on,
  // as those that were not set up together do.
  const forGood = async () => {
    for (;;) await work().catch(() => sleep(Math.random() * HOLD_SECONDS * 1000));
  };
  void forGood();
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
console.log(
  `ready: mona and hubot, each with ${projects} projects on ${servers} servers, which call in until this stops`,
);
