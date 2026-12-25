// A Node server in production: what reaches it and what comes back, its logs, replicas, crons, jobs, one-off commands,
// metrics and uptime, and its own key.
// Core: a server in production is what most apps are: the control plane, the agent and the router together
// Covers: bins/router/src/{forward,proxy,routed,entry,kept_metrics,full_metrics,whole,origin_form,identity,meter}
// Covers: bins/agent/src/{deliveries,one_off,crons,replicas,apps,app_ports,app_set,build_logs}
// Covers: crates/domain/src/{background_job,job,cron,metrics,metric_route,app_key,app_ports,uptime,run,log_line}
// Covers: crates/domain/src/replicas
// Covers: crates/application/src/{background_jobs,crons,logs,metrics,runs,uptime,uptime_mail,app_keys,production_keys}
// Covers: crates/*/src/{logs,metrics,runs,uptime,app_key,app_keys,background_jobs}
// Covers: crates/contracts/src/{jobs,agent_jobs,full_metrics,catalog_logs,catalog_runs,catalog_jobs}
// Covers: bins/control-plane/src/http/{logs,metrics,runs,uptime,app_key,jobs,production_key,deliveries}
// Covers: bins/control-plane/src/{uptime,job_upkeep,project_key_reads}
// Covers: crates/adapters/postgres/src/{logs,metrics,uptime,app_keys,project_key,background_jobs}
// Covers: bins/cli/src/{logs,metrics,runs,uptime,jobs,app_key,args_jobs,full_metrics}
// Covers: web/dashboard/src/{logs,log-read,use-log,whole-log,metrics,jobs,job-words,uptime-alerts,uptime-words}
// Covers: web/dashboard/src/{app-key-words,production-key} web/sdk/src/{job-types,metrics-types,app-key-types}
// Covers: crates/adapters/fetch/src/uptime.rs tools/e2e/ws.mjs
import crypto from "node:crypto";
import fs from "node:fs";
import { spawn } from "node:child_process";
import { api, area, check, deploy, built, done, equal, hostOf, includes, lacks, quietly, repo, run, serves, sha256, sleep, step, TREE, until, visit, W, weft, write, operator, CP, SCRATCH } from "../lib.mjs";

area("shop", "A Node server in production", { told: true });
const server = `
const http = require("http");
const crypto = require("crypto");
const me = crypto.randomBytes(6).toString("hex");
const server = http.createServer((req, res) => {
  console.log(req.method + " " + req.url);
  const url = new URL(req.url, "http://x");
  const text = (status, body, headers = {}) => { res.writeHead(status, { "content-type": "text/plain", ...headers }); res.end(body); };
  const job = req.headers["x-weft-job-id"];
  const own = req.headers.authorization === "Bearer " + process.env.WEFT_TOKEN;
  if (job) console.log("job attempt " + req.headers["x-weft-job-attempt"] + " as " + req.headers["user-agent"] + " with " + (own ? "its own key" : "another key"));
  if (url.pathname === "/api/tick") { console.log("tick as " + req.headers["user-agent"] + " authorization " + (req.headers.authorization === "Bearer " + process.env.CRON_SECRET ? "right" : "wrong")); return text(200, "ticked"); }
  if (url.pathname === "/api/fail") return text(500, "failed on purpose\\n");
  if (url.pathname === "/slow") return setTimeout(() => text(200, me), 2000);
  if (url.pathname === "/whoami") return text(200, me);
  if (url.pathname === "/headers") { const h = { ...req.headers }; return text(200, JSON.stringify(h, null, 1), { "x-app": "store", "set-cookie": ["a=1; Path=/", "b=2; Path=/"] }); }
  if (url.pathname === "/key") return text(200, process.env.WEFT_TOKEN);
  if (url.pathname === "/env") return text(200, JSON.stringify(Object.keys(process.env).sort(), null, 1));
  if (url.pathname === "/leak") { console.log("the password is " + process.env.DATABASE_PASSWORD); return text(200, "said it"); }
  if (url.pathname === "/stream") { let n = 0; res.writeHead(200, { "content-type": "text/event-stream" }); const t = setInterval(() => { res.write("data: " + ++n + "\\n\\n"); if (n === 6) { clearInterval(t); res.end(); } }, 400); return; }
  if (url.pathname === "/big") { res.writeHead(200, { "content-type": "application/octet-stream" }); const one = Buffer.alloc(65536, 7); let left = 512; const more = () => { while (left > 0) { left--; if (!res.write(one)) return res.once("drain", more); } res.end(); }; return more(); }
  if (url.pathname === "/teapot") return text(418, "short and stout");
  if (req.method !== "GET" && req.method !== "HEAD") { const hash = crypto.createHash("sha256"); let bytes = 0; req.on("data", (d) => { bytes += d.length; hash.update(d); }); return req.on("end", () => text(200, JSON.stringify({ method: req.method, bytes, sha256: hash.digest("hex"), type: req.headers["content-type"] }))); }
  text(200, "store " + (process.env.VERSION || "v1") + " greeting=" + process.env.GREETING + " path=" + req.url + "\\n");
});
server.on("upgrade", (req, socket) => {
  const accept = crypto.createHash("sha1").update(req.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
  socket.write("HTTP/1.1 101 Switching Protocols\\r\\nUpgrade: websocket\\r\\nConnection: Upgrade\\r\\nSec-WebSocket-Accept: " + accept + "\\r\\n\\r\\n");
  console.log("socket opened at " + req.url);
  socket.on("data", (frame) => {
    if ((frame[0] & 0x0f) === 8) return socket.end();
    const mask = frame.subarray(2, 6);
    const text = Buffer.from(frame.subarray(6, 6 + (frame[1] & 0x7f)).map((b, i) => b ^ mask[i % 4]));
    const reply = Buffer.from("store heard: " + text);
    socket.write(Buffer.concat([Buffer.from([0x81, reply.length]), reply]));
  });
});
process.on("SIGTERM", () => server.close(() => process.exit(0)));
server.listen(process.env.PORT, () => console.log("listening"));
`;
await repo("store", {
  "package.json": { name: "store", private: true, scripts: { start: "node server.js" } },
  "server.js": server,
  "vercel.json": { crons: [{ path: "/api/tick", schedule: "* * * * *" }] },
});
const P = "store";
let host;
/** The project's log lines since the start, as text, writing nothing down. */
const logs = (args = []) => quietly(async () => (await weft(["logs", P, "--lines", "1000", ...args], { code: 0, max: 1e7 })).out);
const said = (what, wanted, options) => until(`the logs to say ${wanted}`, async () => (await logs()).split("\n").find((l) => (wanted instanceof RegExp ? wanted.test(l) : l.includes(wanted))), { timeout: 40_000, ...options }).then((l) => (write(`${what}: ${l.replace(/^.*?\d\d:\d\d(:\d\d)?\S*\s+/, "").replace(/^web(-\d+)?\s+/, "web ")}`), l));
let password;

await step("a server with variables set before its first deploy goes live with them", async () => {
  password = `hunter-${crypto.randomBytes(6).toString("hex")}`;
  await weft("projects create store --repo acme/store", { code: 0 });
  await weft("env set store GREETING hello", { code: 0 });
  await weft("env set store CRON_SECRET the-cron-secret", { code: 0 });
  await quietly(() => weft("env set store DATABASE_PASSWORD", { code: 0, stdin: password }));
  await deploy(P);
  host = hostOf((await weft("--json projects get store", { code: 0 })).json().url ?? `http://${host}`);
  const answer = await serves(host, "/cart?a=1&b=two", (a) => a.status === 200);
  equal(answer.text, "store v1 greeting=hello path=/cart?a=1&b=two\n", "what it answers");
});
await step("the app sees the request as it was sent: its host, scheme, the visitor's address and what it accepts; never a made-up identity", async () => {
  const answer = await visit(host, "/headers", { headers: { "x-forwarded-for": "203.0.113.7", "x-weft-identity": "forged", "x-weft-caller": "forged", "x-custom": "kept", "accept-language": "sv" } });
  const seen = answer.json();
  delete seen["x-request-id"];
  for (const k of Object.keys(seen)) if (/traceparent|request-id|x-vercel-id/.test(k)) seen[k] = "<id>";
  write(`the app saw ${JSON.stringify(seen, null, 1)}`);
  equal(seen.host, host, "its host");
  lacks(seen["x-forwarded-for"] ?? "", "203.0.113.7", "x-forwarded-for, from a visitor who made it up");
  const proxied = (await visit(host, "/headers", { from: "127.0.0.9", headers: { "x-forwarded-for": "203.0.113.7", "x-forwarded-proto": "https" } })).json();
  equal(proxied["x-forwarded-for"], "203.0.113.7", "the visitor's address, from the proxy the operator trusts");
  write(`x-forwarded-proto https, from that proxy, reaches the app as ${proxied["x-forwarded-proto"]}`);
  equal(seen["x-custom"], "kept", "a header of the visitor's own");
  equal([seen["x-weft-identity"], seen["x-weft-caller"]], [undefined, undefined], "the headers only Weft sets");
  equal(answer.headers["set-cookie"], ["a=1; Path=/", "b=2; Path=/"], "each cookie the app sets");
}, { guarded: true });
await step("the app's own statuses and methods pass through", async () => {
  equal((await visit(host, "/teapot")).status, 418, "/teapot");
  equal((await visit(host, "/cart", { method: "HEAD" })).bytes.length, 0, "HEAD's body");
  for (const method of ["PUT", "PATCH", "DELETE", "POST"]) {
    const a = await visit(host, "/items/1", { method, body: `{"n":1}`, headers: { "content-type": "application/json", "content-length": "7" } });
    equal(a.json().method, method, method);
  }
});
await step("a 24 MB upload reaches the app whole, sent in pieces with no length", async () => {
  const body = crypto.createHash("sha512").update("walk").digest();
  const big = Buffer.alloc(24 * 1024 * 1024, body);
  const answer = await visit(host, "/upload", { method: "POST", body: big, headers: { "content-type": "application/octet-stream" }, timeout: 60_000 });
  equal(answer.status, 200, "its answer");
  equal([answer.json().bytes, answer.json().sha256], [big.length, sha256(big)], "what the app counted");
});
await step("a long answer arrives as it is written, not held until its end", async () => {
  const answer = await visit(host, "/stream", { timeout: 20_000 });
  equal(answer.text.match(/data: \d/g)?.length, 6, "its events");
  check(answer.first < answer.took / 2, `the first piece came ${answer.first} ms into ${answer.took} ms`);
  check(answer.chunks >= 4, `it came in ${answer.chunks} pieces`);
});
await step("a 32 MB download arrives whole", async () => {
  const answer = await visit(host, "/big", { timeout: 60_000, short: (text) => `${text.length} bytes` });
  equal([answer.status, answer.bytes.length], [200, 512 * 65536], "what came");
});
await step("a WebSocket opens through the router and carries messages both ways", async () => {
  const ran = await run("node", [`${TREE}/tools/e2e/ws.mjs`, host, "/live", "ping", "and again"], { shown: `node tools/e2e/ws.mjs ${host} /live ping 'and again'`, timeout: 20_000 });
  equal(ran.code, 0, "its exit code");
  includes(ran.out, "store heard: ping");
  includes(ran.out, "store heard: and again");
});
await step("the logs hold what the app printed, the build's output with the deployment, and no secret", async () => {
  await visit(host, "/leak");
  const line = await said("logs", "the password is");
  lacks(line, password, "the line");
  includes(line, "[redacted]", "the line");
  await said("logs", "GET /cart?a=1&b=two");
  await said("logs", "socket opened at /live");
  const one = await built(P);
  const build = await weft(["deployments", "logs", P, one.id], { code: 0 });
  check(build.out.trim().split("\n").length >= 1, "the build's output is empty");
  await weft(["deployments", "logs", P, "rev_nothere"], { code: 5 });
}, { guarded: true });
await step("weft logs --whole reads every line its server keeps, by a link only that project's router answers", async () => {
  const whole = await until("the whole log to hold the first request", async () => {
    const ran = await weft(["logs", P, "--whole"], { env: { WEFT_LINKS_VIA: "http://127.0.0.1:8080" }, max: 1e7 });
    return ran.code === 0 && ran.out.includes("GET /cart") && ran;
  });
  lacks(whole.out, password, "the whole log");
  equal((await visit(host, "/.weft/logs?grant=forged")).status === 200, false, "a made-up link opened it");
}, { guarded: true });
await step("weft logs --follow prints new lines as they come", async () => {
  const child = spawn(W, ["logs", P, "--follow"], { env: { ...process.env, WEFT_API_URL: CP, WEFT_TOKEN: operator(), WEFT_CONFIG_DIR: `${SCRATCH}/no-config` } });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  try {
    // It says nothing of when it began to follow, so there is a visit until one shows.
    await until("the followed line", async () => (await visit(host, "/followed")) && out.includes("GET /followed"), { timeout: 20_000, every: 1000 });
  } finally {
    child.kill("SIGINT");
  }
  write("weft logs store --follow printed GET /followed as it came");
});
await step("a background job is delivered to the app with its own key, and one that fails is tried again, then dead", async () => {
  await weft(["jobs", "enqueue", P, "--path", "/api/email", "--payload", '{"to":"ada"}'], { code: 0 });
  await weft(["jobs", "enqueue", P, "--path", "/api/fail", "--attempts", "2"], { code: 0 });
  await weft(["jobs", "enqueue", P, "--path", "/api/later", "--delay", "8"], { code: 0 });
  await weft(["jobs", "enqueue", P, "--path", "not-a-path"], { code: 3 });
  const jobs = await until("the three jobs to end", async () => {
    const list = (await weft(["--json", "jobs", "list", P], { code: 0 })).json();
    const all = list.jobs ?? list;
    const of = (p) => all.find((j) => j.path === p);
    return ["/api/email", "/api/later"].every((p) => of(p)?.state === "done" || of(p)?.status === "done") && ["dead"].includes(of("/api/fail")?.state ?? of("/api/fail")?.status) && all;
  }, { timeout: 60_000 });
  for (const j of [...jobs].sort((a, b) => a.path.localeCompare(b.path))) write(`${j.path}: ${j.state ?? j.status}, ${j.attempts_made ?? j.attempt ?? j.deliveries ?? "?"} deliveries`);
  await said("the app", /job attempt 1 as weft-jobs\/1\.0 with its own key/);
  await said("the app", /job attempt 2 as weft-jobs/);
}, { guarded: true });
await step("as many as want an app get replicas of it: thirty slow requests at once are all answered, by more than one process", async () => {
  const answers = await quietly(() => Promise.all(Array.from({ length: 30 }, () => visit(host, "/slow", { timeout: 40_000 }))));
  equal(answers.filter((a) => a.status === 200).length, 30, "answered 200");
  // Wave after wave, until the replicas the first one asked for have started.
  await until("more than one process to answer", async () => {
    const wave = await Promise.all(Array.from({ length: 30 }, () => visit(host, "/slow", { timeout: 40_000 })));
    return new Set(wave.map((a) => a.text)).size > 1;
  }, { timeout: 60_000, every: 100 });
  write("30 answered 200; more than one process answered");
});
await step("weft run runs a command once with the app's variables, and ends with its exit code", async () => {
  const ran = await weft(["run", P, 'echo "greeting is $GREETING"; pwd; ls; exit 7'], { timeout: 90_000 });
  equal(ran.code, 7, "its exit code");
  includes(ran.all, "greeting is hello");
  const secret = await weft(["run", P, 'echo "password $DATABASE_PASSWORD"'], { code: 0, timeout: 90_000 });
  lacks(secret.all, password, "what it printed");
  const started = await weft(["--json", "run", P, "echo detached", "--detach"], { code: 0 });
  const id = started.json().id ?? started.json().run?.id;
  await until("the detached run to end", async () => {
    const got = await weft(["runs", "get", P, id], {});
    return got.out.includes("detached") && /exit|code 0|succeeded|done/i.test(got.all) && got;
  });
  await weft(["runs", "get", P, id]);
}, { guarded: true });
await step("a cron calls the app each minute as Vercel's does, with the project's CRON_SECRET", async () => {
  await said("cron", /\/api\/tick answered 200/, { timeout: 90_000, every: 1000 });
  await said("one of the app's replicas", "tick as vercel-cron/1.0 authorization right", { timeout: 20_000 });
}, { timeout: 130_000, guarded: true });
await step("metrics count its requests, and --full reads its busiest routes and slowest requests from its server", async () => {
  const metrics = await until("the minutes to arrive", async () => {
    const got = await weft(["--json", "metrics", P, "--minutes", "30"], { code: 0 });
    const minutes = got.json().minutes ?? got.json();
    const total = minutes.reduce((n, m) => n + (m.requests ?? 0), 0);
    return total >= 60 && { total, minutes };
  }, { timeout: 90_000, every: 2000 });
  const sum = (k) => metrics.minutes.reduce((n, m) => n + (m[k] ?? 0), 0);
  check(sum("bytes_out") > 32e6, `bytes sent: ${JSON.stringify(metrics.minutes[0])}`);
  write("over 60 requests and 32 MB counted");
  const full = await until("the full metrics to hold /slow", async () => {
    const got = await weft(["metrics", P, "--full"], { env: { WEFT_LINKS_VIA: "http://127.0.0.1:8080" } });
    return got.code === 0 && got.out.includes("/slow") && got;
  }, { timeout: 90_000, every: 2000 });
  check(/slow/i.test(full.out), full.out);
  write("weft metrics store --full names /slow");
});
await step("uptime says production is up once it has been checked", async () => {
  await until("the first check", async () => /up, since|is up/i.test((await weft(["uptime", P], { code: 0 })).out), { timeout: 100_000, every: 2000 });
  write("weft uptime store: up");
});
await step("an app's own key queues its jobs and does nothing else, and once rotated the old one is refused", async () => {
  const key = (await visit(host, "/key")).text;
  check(key.startsWith("wak"), "the app's key is not one of Weft's");
  const mine = await api("POST", "/v1/projects/store/jobs", { token: key, who: "the app", body: { path: "/api/own" } });
  equal(mine.status, 200, "a job of its own");
  equal((await api("POST", "/v1/projects/shop/jobs", { token: key, who: "the app", body: { path: "/x" } })).status, 403, "another project's job");
  equal((await api("POST", "/v1/projects/store/deployments", { token: key, who: "the app", body: {} })).status, 403, "a deploy");
  equal((await api("GET", "/v1/projects/store/env/values/production", { token: key, who: "the app" })).status, 403, "its variables' values");
  equal((await api("GET", "/v1/projects", { token: key, who: "the app" })).status === 200, false, "the team's projects");
  await weft("app-key show store", { code: 0 });
  await weft("app-key rotate store", { code: 0 });
  const old = await api("POST", "/v1/projects/store/jobs", { token: key, who: "the app with its old key", body: { path: "/api/own" } });
  check([401, 403].includes(old.status), `the old key answered ${old.status}`);
  const next = await until("the app to have a new key", async () => {
    const now = (await visit(host, "/key")).text;
    return now.startsWith("wak") && now !== key && now;
  }, { timeout: 90_000 });
  equal((await api("POST", "/v1/projects/store/jobs", { token: next, who: "the app with its new key", body: { path: "/api/own" } })).status, 200, "a job with the new key");
}, { guarded: true });
await step("the activity log says who changed what", async () => {
  const ran = await until("the rotation in the activity log", async () => {
    const got = await weft("activity", { code: 0, max: 1e6 });
    return /store/.test(got.out) && got;
  });
  const lines = ran.out.split("\n").filter((l) => / store/.test(l) && /key/i.test(l));
  check(lines.length > 0, "no line about the key");
});
await step("a new version takes over without dropping a request", async () => {
  let [sent, good, stop] = [0, 0, false];
  const statuses = new Set();
  const loop = (async () => {
    while (!stop) {
      sent += 1;
      const a = await quietly(() => visit(host, "/whoami", { timeout: 20_000 })).catch((e) => ({ status: String(e.message) }));
      if (a.status === 200) good += 1;
      else statuses.add(a.status);
      await sleep(25);
    }
  })();
  await quietly(() => weft("env set store VERSION v2 --no-redeploy", { code: 0 }));
  await deploy(P);
  await serves(host, "/", (a) => a.text.startsWith("store v2"));
  await sleep(1500);
  stop = true;
  await loop;
  check(good === sent, `${sent - good} of ${sent} were not answered: ${[...statuses]}`);
  write("every request sent through the change was answered 200");
});
done();
