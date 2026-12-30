// A control plane's own settings: who may sign up, how fast anyone may ask, what a team may add in a day, addresses it
// will not reach, and the hosted plan. Each on a control plane of its own (:4790, data in memory), beside the stack's.
// Covers: bins/control-plane/src/{config,api_limits,quotas,egress,stripe_settings,cookie_reach,database_settings}
// Covers: bins/control-plane/src/http/{api_limits,allowance,tools/vercel_json} crates/application/src/allowances
// Covers: bins/agent/src/{lines_leaving,client_weft_lines,router_lines} bins/router/src/lines_leaving
// Covers: bins/control-plane/src/{posthog_logs,posthog_log_settings,server_lines,analytics_id} crates/adapters/posthog
// Covers: crates/domain/src/{allowance,sign_up,host_checks,limits,log_line} crates/ports/src/allowances crates/adapters/fakes
import crypto from "node:crypto";
import fs from "node:fs";
import { api, area, ask, check, done, E, equal, includes, quietly, repo, run, step, TREE, until, visit, write } from "../lib.mjs";
import { behindItsOwnCertificate, handsOnTo } from "../own-certificate.mjs";
import { beside, ownControl, PROGRAM } from "../own-control.mjs";
import { Person } from "../team.mjs";

area("limits", "A control plane's limits, sign-up rules and the hosted plan");
const { at: AT, token, settings, start: control, op } = ownControl(4790);
const STRIPE = "http://127.0.0.1:4706";
const POSTHOG = { at: "http://127.0.0.1:4712", got: `${E}/walk/posthog.jsonl`, agent: crypto.randomBytes(32).toString("hex") };
const refuses = async (env, words) => {
  const ran = await run(PROGRAM, [], { cwd: E, env: { ...Object.fromEntries(Object.keys(process.env).filter((k) => /^WEFT_(?!E2E)/.test(k)).map((k) => [k, ""])), ...settings, ...env }, shown: `weft-control-plane (${Object.entries(env).map(([k, v]) => `${k}=${v}`).join(" ")})`, timeout: 8000 });
  equal(ran.code, 1, `starting with ${JSON.stringify(env)}`);
  includes(ran.all, words);
};

await step("a control plane given a setting it cannot use says which and does not start", async () => {
  await refuses({ WEFT_API_LIMIT: "ten/60" }, "WEFT_API_LIMIT");
  await refuses({ WEFT_TOKEN: "short" }, "WEFT_TOKEN");
  await refuses({ WEFT_LISTEN: "somewhere" }, "WEFT_LISTEN");
  await refuses({ WEFT_DATABASE_URL: "mysql://127.0.0.1/weft" }, "postgres");
  await refuses({ WEFT_PUBLIC_URL: "weft.example.com" }, "WEFT_PUBLIC_URL");
});

let stop = () => {};
await step("closed to sign-up, someone nobody added is told so, and one the operator adds is let in", async () => {
  fs.writeFileSync(POSTHOG.got, "");
  beside("posthog", "node", [`${TREE}/tools/e2e/posthog.mjs`, "4712", POSTHOG.got]);
  await until("PostHog's stand-in", async () => (await ask(`${POSTHOG.at}/`)).status > 0, { timeout: 10_000, every: 100 });
  stop = await control("strict", {
    WEFT_API_LIMIT: "5/60", WEFT_TEAM_API_LIMIT: "8/60", WEFT_SERVER_API_LIMIT: "30/60", WEFT_AGENT_TOKEN: POSTHOG.agent,
    WEFT_POSTHOG_HOST: POSTHOG.at, WEFT_POSTHOG_KEY: "phc_e2e", WEFT_POSTHOG_LOGS: "1",
  });
  const stranger = new Person("li-ann");
  await quietly(() => stranger.through(`${AT}/v1/auth/github?next=%2F`));
  const me = () => stranger.open(`${AT}/v1/me`, { follow: false });
  equal((await me()).status, 403, "someone on no team");
  await op("members add li-ann", { code: 0 });
  equal((await me()).status, 200, "once added");
});
await step("each token is held to its rate and told when to come back, a team's together to theirs, the operator never", async () => {
  await op("projects create slow --repo acme/slow", { code: 0 });
  const made = async (name) => (await op(["--json", "tokens", "create", "--name", name, "--project", "slow"], { code: 0 })).json().token;
  const [claude, codex] = [await made("claude"), await made("codex")];
  const asks = async (who, times) => {
    const codes = [];
    for (let i = 0; i < times; i += 1) codes.push((await quietly(() => op("deployments list slow", { token: who }))).code);
    return codes;
  };
  equal(await asks(claude, 5), [0, 0, 0, 0, 0], "claude's first five");
  const sixth = await op("deployments list slow", { token: claude, as: "claude", code: 9 });
  includes(sixth.all, /try again in/);
  const raw = await api("GET", "/v1/projects/slow", { base: AT, token: claude, who: "claude" });
  equal(raw.status, 429, "the sixth call");
  check(Number(raw.headers["retry-after"]) > 0, "no Retry-After");
  const theirs = await asks(codex, 5);
  write(`codex, beside claude: exits ${theirs.join(" ")}`);
  check(theirs.includes(9), "the team's agents together were not held to the team's rate");
  equal([...new Set(await asks(token, 20))], [0], "the operator's twenty");
});
await step("a control plane on the internet does not reach into its own network for a bucket or a server", async () => {
  for (const endpoint of ["http://127.0.0.1:5056", "http://169.254.169.254", "http://10.0.0.8:9000", "http://[::1]:5056"]) {
    const said = await op(["storage", "connect", "--endpoint", endpoint, "--region", "us-east-1", "--bucket", "walk-weft", "--access-key-id", "x"], { stdin: "x\n", code: 3 });
    includes(said.all, /not at a public address|is not an S3 endpoint/);
  }
  const made = await op("--json servers connect 127.0.0.1 --user root");
  write(`connecting 127.0.0.1 ended ${made.code}`);
  if (made.code === 0) {
    const id = made.json().id ?? made.json().server?.id;
    const tried = await op(["servers", "install", id]);
    check(tried.code !== 0, "it installed over SSH on this machine");
    includes(tried.all, /public address/i);
  }
});
await step("the log lines an operator has sent to PostHog name a team by the id of its events, never by its own", async () => {
  const claim = { server: "srv_limits", version: "0.1.0", routes_unread: "no file db/team_gh_li-ann/bak_1" };
  const headers = { authorization: `Bearer ${POSTHOG.agent}`, "content-type": "application/json" };
  equal((await ask(`${AT}/v1/agent/claim`, { method: "POST", who: "an agent", headers, body: JSON.stringify(claim) })).status, 200, "the claim");
  const got = () => fs.readFileSync(POSTHOG.got, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
  const said = () => got().find(({ log }) => log?.body.stringValue === "an agent did not take its routing table")?.log;
  await until("the line to reach PostHog", async () => said() !== undefined, { timeout: 20_000 });
  const team = said().attributes.find(({ key }) => key === "team")?.value.stringValue;
  check(/^anon_[0-9a-f]{24}$/.test(team), `the line names its team ${team}`);
  equal(got().find(({ event }) => event === "projects.create")?.distinct_id, team, "the id the team's events go under");
  check(!/team_|li-ann/.test(fs.readFileSync(POSTHOG.got, "utf8")), "a team's own id or a login was sent");
  includes(fs.readFileSync(`${E}/walk/cp-strict.log`, "utf8"), "team=team_default");
});
await step("a server's own Weft lines reach the operator's PostHog only while its team has them switched on", async () => {
  const headers = { authorization: `Bearer ${POSTHOG.agent}`, "content-type": "application/json" };
  const says = async (path, body) => equal((await ask(`${AT}/v1/agent/${path}`, { method: "POST", who: "an agent", headers, body: JSON.stringify({ server: "srv_limits", ...body }) })).status, 200, path);
  const sends = (message) => says("weft-lines", { program: "agent", release: "0.1.20", lines: [{ at: Date.now(), level: "warn", module: "weft_agent::freeze", message }] });
  await says("claim", { version: "0.1.0" });
  const got = (message) => fs.readFileSync(POSTHOG.got, "utf8").includes(message);
  await sends("an app was slow to freeze before");
  const on = await op("servers weft-logs srv_limits on", { code: 0 });
  includes(on.all, "PostHog project of whoever runs it");
  await sends("an app was slow to freeze first");
  includes((await op("servers list", { code: 0 })).all, "switched on to send Weft's own log lines");
  await op("servers weft-logs srv_limits off", { code: 0 });
  await sends("an app was slow to freeze between");
  await op("servers weft-logs srv_limits on", { code: 0 });
  // Lines leave in the order they came: one that should have stayed is there before this one is.
  await sends("an app was slow to freeze last");
  await until("the last line to reach PostHog", async () => got("slow to freeze last"), { timeout: 20_000 });
  equal(["before", "first", "between", "last"].filter((when) => got(`slow to freeze ${when}`)), ["first", "last"], "what PostHog has");
  await op("servers weft-logs srv_9 on", { code: 5 });
  await op("servers weft-logs srv_limits maybe", { code: 3 });
});
await step("a credential after a percent sign in a log line is in nothing that reaches PostHog", async () => {
  const headers = { authorization: `Bearer ${POSTHOG.agent}`, "content-type": "application/json" };
  const said = ["ada@example.com%5Bearer %60a b%60hunter2%3At", "load 5%5bearer%20hunter2", "load %2eyJhbGci%2Bhunter2", "that was all of them"];
  const lines = said.map((message) => ({ at: Date.now(), level: "warn", module: "weft_agent::freeze", message }));
  const body = JSON.stringify({ server: "srv_limits", program: "agent", release: "0.1.20", lines });
  equal((await ask(`${AT}/v1/agent/weft-lines`, { method: "POST", who: "an agent", headers, body })).status, 200, "the lines");
  const got = () => fs.readFileSync(POSTHOG.got, "utf8");
  await until("the last line to reach PostHog", async () => got().includes("that was all of them"), { timeout: 20_000 });
  includes(got(), "[email] [token]");
  includes(got(), "load 5%5bearer%20[token]");
  check(!got().includes("hunter2"), "a part of a credential was sent");
});
await step("the vercel.json check tells PostHog which settings Weft does not support, and no file or domain", async () => {
  const theirs = { functions: { "api/li-billing.ts": { runtime: "edge" } }, "shop.li-corp.com": 1 };
  const answer = await ask(`${AT}/api/tools/vercel-json-check`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ vercel_json: theirs }) });
  equal(answer.status, 200, "the check");
  includes(answer.text, "functions.api/li-billing.ts.runtime");
  const got = () => fs.readFileSync(POSTHOG.got, "utf8");
  const sent = () => got().split("\n").filter(Boolean).map((line) => JSON.parse(line)).find(({ event }) => event === "weft_tool_vercel_json_unsupported");
  await until("the event to reach PostHog", async () => sent() !== undefined, { timeout: 20_000 });
  equal(sent().properties.unsupported_paths, '["functions.*.runtime"]', "the settings that are counted");
  check(!/li-billing|li-corp/.test(got()), "a file's name or a domain was sent");
});
await stop();
await step("an agent asked for its own lines sends that a build failed and which, and not why, and nothing before it was asked", async () => {
  stop = await control("lines", { WEFT_AGENT_TOKEN: POSTHOG.agent, WEFT_POSTHOG_HOST: POSTHOG.at, WEFT_POSTHOG_KEY: "phc_e2e", WEFT_POSTHOG_LOGS: "1" });
  const data = `${E}/data-lines`;
  fs.mkdirSync(data, { recursive: true });
  const agent = beside("agent-lines", `${TREE}/target/debug/weft-agent`, [], {
    WEFT_CONTROL_PLANE: AT, WEFT_SERVER_ID: "srv_lines", WEFT_AGENT_TOKEN: POSTHOG.agent, WEFT_DATA_DIR: data, WEFT_GIT_BASE: "http://127.0.0.1:4701",
    WEFT_RUNTIME: "processes", WEFT_POLL_SECONDS: "1", WEFT_MEMORY_MB: "1024", WEFT_ROUTER_URL: "http://127.0.0.1:9",
  });
  await until("the agent to call in", async () => (await quietly(() => op("servers list"))).all.includes("srv_lines"), { timeout: 30_000 });
  await op("projects create lines --repo acme/lines", { code: 0 });
  // Its build fails, as there is no such branch: the job's end is a warning of the agent's own.
  const fails = async (times) => {
    await op("deploy lines --branch li-no-such-branch", { code: 0 });
    const failed = async () => (await quietly(() => op("--json deployments list lines"))).json().filter(({ status }) => status === "failed").length;
    await until(`${times} failed builds`, async () => (await failed()) === times, { timeout: 60_000 });
  };
  await fails(1);
  await op("servers weft-logs srv_lines on", { code: 0 });
  await fails(2);
  const got = () => fs.readFileSync(POSTHOG.got, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
  const said = () => got().filter(({ log, resource }) => log?.body.stringValue === "failed" && JSON.stringify(resource).includes("weft-agent"));
  await until("the agent's line to reach PostHog", async () => said().length > 0, { timeout: 30_000 });
  equal(said().length, 1, "lines of the two failed builds, the first from before it was asked");
  const of = (name) => said()[0].log.attributes.find(({ key }) => key === name)?.value.stringValue;
  check(/^job_/.test(of("id")) && /^prj_/.test(of("project")) && /^rev_/.test(of("revision")), "the line does not say which job it is about");
  equal([of("kind"), of("server")], ["build", "srv_lines"], "what the line is about");
  check(!/li-no-such-branch|acme/.test(fs.readFileSync(POSTHOG.got, "utf8")), "the branch or the repository was sent");
  includes(fs.readFileSync(`${E}/walk/agent-lines.log`, "utf8"), "li-no-such-branch");
  agent.kill();
}, { timeout: 180_000 });
await step("a router beside an agent asked for its lines sends that an app did not answer and which, and nothing of who asked for what", async () => {
  const [data, routed] = [`${E}/data-lines`, "127.0.0.1:4795"];
  const router = beside("router-lines", `${TREE}/target/debug/weft-router`, [], { WEFT_DATA_DIR: data, WEFT_ROUTER_LISTEN: routed });
  const agent = beside("agent-router-lines", `${TREE}/target/debug/weft-agent`, [], {
    WEFT_CONTROL_PLANE: AT, WEFT_SERVER_ID: "srv_lines", WEFT_AGENT_TOKEN: POSTHOG.agent, WEFT_DATA_DIR: data, WEFT_GIT_BASE: "http://127.0.0.1:4701",
    WEFT_RUNTIME: "processes", WEFT_POLL_SECONDS: "1", WEFT_MEMORY_MB: "1024", WEFT_ROUTER_URL: `http://${routed}`,
  });
  // An app that answers what is no HTTP where it is asked for /li-path.
  await repo("babbles", { Procfile: "web: python3 server.py\n", "server.py": `import os, socket
listener = socket.create_server(("127.0.0.1", int(os.environ["PORT"])))
while True:
    visitor, _ = listener.accept()
    asked = visitor.recv(65536)
    visitor.sendall(b"HTTP/1.1 li-answer\\r\\n\\r\\n" if b"/li-path" in asked else b"HTTP/1.1 200 OK\\r\\nContent-Length: 3\\r\\nConnection: close\\r\\n\\r\\nhi\\n")
    visitor.close()
` });
  await op("projects create babbles --repo acme/babbles", { code: 0 });
  await op("deploy babbles", { code: 0 });
  const url = (await op("--json projects get babbles", { code: 0 })).json().url;
  const host = new URL(url).host;
  await until("the app to answer", async () => (await quietly(() => visit(host, "/", { to: routed }))).status === 200, { timeout: 60_000 });
  equal(fs.statSync(`${data}/lines.sock`).mode & 0o777, 0o600, "who may write to the socket");
  const asked = await visit(host, "/li-path?li-query=1", { to: routed, headers: { cookie: "li-cookie=1", "x-secret": "li-header" } });
  equal(asked.status, 502, "an answer that is no HTTP");
  const got = () => fs.readFileSync(POSTHOG.got, "utf8");
  const said = () => got().split("\n").filter(Boolean).map((line) => JSON.parse(line)).find(({ log, resource }) => log?.body.stringValue === "an app did not answer" && JSON.stringify(resource).includes("weft-router"));
  await until("the router's line to reach PostHog", async () => said() !== undefined, { timeout: 30_000 });
  const of = (name) => said().log.attributes.find(({ key }) => key === name)?.value.stringValue;
  check(/^prj_/.test(of("project")) && /^rev_/.test(of("revision")) && of("server") === "srv_lines", "the line does not say which app on which server");
  includes(fs.readFileSync(`${E}/walk/router-lines.log`, "utf8"), host);
  check(!got().includes(host) && !/li-(path|query|cookie|header|answer)/.test(got()), "the host, or what was asked or answered, was sent");
  await op("servers weft-logs srv_lines off", { code: 0 });
  await until("the socket to go", async () => !fs.existsSync(`${data}/lines.sock`), { timeout: 30_000 });
  router.kill();
  agent.kill();
}, { timeout: 180_000 });
await stop();

const pay = new Person("li-pay");
await step("open to sign-up with rules, a GitHub account made today gets no team of its own; one of 2011 does", async () => {
  const secret = `whsec_${crypto.randomBytes(16).toString("hex")}`;
  beside("stripe", "node", [`${TREE}/tools/e2e/stripe.mjs`, "4706", `${AT}/v1/webhooks/stripe`], { STRIPE_WEBHOOK_SECRET: secret });
  await until("Stripe's stand-in", async () => (await ask(`${STRIPE}/`)).status > 0, { timeout: 10_000, every: 100 });
  stop = await control("hosted", {
    WEFT_OPEN_SIGN_UP: "1", WEFT_SIGN_UP_MIN_ACCOUNT_DAYS: "30", WEFT_PROJECTS_PER_DAY: "2", WEFT_SERVERS_PER_DAY: "1",
    WEFT_STRIPE_SECRET_KEY: "sk_test_stand_in", WEFT_STRIPE_WEBHOOK_SECRET: secret, WEFT_STRIPE_PRICE: "price_weft_plan", WEFT_STRIPE_API: STRIPE,
  });
  const fresh = new Person("li-new");
  await quietly(() => fresh.through(`${AT}/v1/auth/github?next=%2F`));
  const refused = await fresh.open(`${AT}/v1/me`, { follow: false });
  equal(refused.status, 403, "an account an hour old");
  includes(refused.text, /30 days/);
  await quietly(() => pay.through(`${AT}/v1/auth/github?next=%2F`));
  equal((await pay.open(`${AT}/v1/me`, { follow: false })).status, 200, "an account of 2011");
});
const call = (method, at, body) => pay.open(`${AT}${at}`, { method, follow: false, ...(body === undefined ? {} : { body: JSON.stringify(body), headers: { "content-type": "application/json" } }) });
await step("a team adds as many projects and servers in a day as it may, a refused name costing nothing", async () => {
  const add = (name) => call("POST", "/v1/projects", { name, repo: `acme/${name}` });
  equal((await add("one")).status, 201, "the first project");
  equal((await add("one")).status, 409, "the same name");
  equal((await add("two")).status, 201, "the second");
  const third = await add("three");
  equal(third.status, 429, "the third");
  includes(third.text, "2 projects in the last 24 hours");
  const first = await call("POST", "/v1/servers", { host: "203.0.113.10", user: "deploy" });
  equal(first.status, 201, "the first server");
  equal((await call("POST", "/v1/servers", { host: "203.0.113.11", user: "deploy" })).status, 429, "the second");
});
await step("the hosted plan: a link to pay at, the plan on, a failed card, a cancelled plan and what waits for it", async () => {
  const plan = () => call("GET", "/v1/billing");
  equal((await plan()).status, 200, "the plan before");
  const link = (await call("POST", "/v1/billing/checkout", {})).json().url;
  check(link?.startsWith(`${STRIPE}/c/pay/`), `the link is ${link}`);
  await pay.open(link, { method: "POST", follow: false });
  await until("the plan to be on", async () => /"(active|on)"/.test((await plan()).text), { timeout: 20_000 });
  await plan();
  const portal = (await call("POST", "/v1/billing/portal", {})).json().url;
  includes((await pay.open(portal)).text, "Your plan");
  const press = (what) => pay.open(`${portal}/${what}`, { method: "POST", follow: false });
  await press("fail");
  await until("the failed payment to show", async () => /past_due/.test((await plan()).text), { timeout: 20_000 });
  await plan();
  await press("cancel");
  await until("the plan to lapse", async () => /lapsed|canceled/.test((await plan()).text), { timeout: 20_000 });
  await plan();
  equal((await call("POST", "/v1/projects/one/deployments", {})).status, 402, "a deploy with the plan lapsed");
  await call("GET", "/v1/referrals");
});
await step("a webhook Stripe did not sign changes nothing", async () => {
  const forged = await ask(`${AT}/v1/webhooks/stripe`, { method: "POST", who: "not Stripe", body: '{"id":"evt_1","type":"customer.subscription.updated"}', headers: { "content-type": "application/json", "stripe-signature": `t=${Math.floor(Date.now() / 1000)},v1=${"0".repeat(64)}` } });
  equal(forged.status, 400, "a forged webhook");
});
await stop();
await step("a control plane whose Stripe, Vercel and PostHog are behind a certificate that only its SSL_CERT_FILE knows checks its price, imports a project and sends its events, and without that line none of them hears from it", async () => {
  const heard = [];
  const hands = Object.fromEntries(Object.entries({ Stripe: 4706, Vercel: 4703, PostHog: 4712 }).map(([whose, port]) => [whose, handsOnTo(port, () => heard.push(whose), "127.0.0.1")]));
  const proxy = await behindItsOwnCertificate(4805, (asked, answer) => {
    const whose = /^\/(batch|i)\//.test(asked.url) ? "PostHog" : /^\/v(9|10)\//.test(asked.url) ? "Vercel" : "Stripe";
    hands[whose](asked, answer);
  }, "127.0.0.1");
  const env = {
    WEFT_STRIPE_SECRET_KEY: "sk_test_stand_in", WEFT_STRIPE_WEBHOOK_SECRET: "whsec_walk", WEFT_STRIPE_PRICE: "price_weft_plan", WEFT_STRIPE_API: proxy,
    WEFT_VERCEL_API_URL: proxy, WEFT_POSTHOG_HOST: proxy, WEFT_POSTHOG_KEY: "phc_e2e",
  };
  const imports = (code) => op("import vercel storefront", { env: { VERCEL_TOKEN: "good-token" }, code });
  const log = (name) => fs.readFileSync(`${E}/walk/cp-${name}.log`, "utf8");
  stop = await control("vendors-proxied", { ...env, SSL_CERT_FILE: `${E}/ca/ca.pem` });
  includes(log("vendors-proxied"), "teams are billed through Stripe at price_weft_plan", "what it says of the price");
  await imports(0);
  await until("PostHog to be told", async () => heard.includes("PostHog"), { timeout: 20_000, every: 100 });
  equal([...new Set(heard)].sort(), ["PostHog", "Stripe", "Vercel"], "who was asked through the proxy");
  await stop();
  heard.length = 0;
  stop = await control("vendors-unproxied", { ...env, SSL_CERT_FILE: undefined });
  includes(log("vendors-unproxied"), /Stripe could not be reached.*UnknownIssuer/, "what it says of the price");
  includes((await imports(7)).all, "UnknownIssuer", "what the refusal says");
  equal(heard, [], "who was asked");
  await stop();
}, { timeout: 60_000 });

done();
