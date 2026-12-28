// What Weft does when a part of it is cut off, full or newer than the rest: a control plane that stops as a build ends,
// a project whose queue is full while its server is away, and a routing table a server's agent cannot read. On a control
// plane of its own (:4794, its data in the stack's Postgres), whose server reaches it through a wire of the walk's
// (:4793, and :4787 for another server) that may cut it off or say something else.
// Covers: bins/agent/src/{calling,client,client_again,client_answers,remembered,lasting,owed,claimed,unread}
// Covers: crates/application/src/{builds_end,builds_unbuilt,ended} bins/control-plane/src/{stopping,stranded}
// Covers: bins/router/src/load crates/domain/src/{route_table,waits} tools/e2e/relay.mjs
import http from "node:http";
import { area, built, commit, deliver, deployments, done, equal, git, hostOf, includes, PATIENCE, push, put, quietly, repo, sleep, step, until, write } from "../lib.mjs";
import { database, ownControl } from "../own-control.mjs";
import { server } from "../team.mjs";

area("cutoff", "A control plane that stops half way, a queue that is full, a table an agent cannot read", { told: true });
const [WIRE, OTHER, SECRET] = [4793, 4787, "walk-push-secret"];
const { at: AT, start, op, token } = ownControl(4794);
const { url, psql, gone } = await database("weft_walk_cutoff");
const env = { WEFT_DATABASE_URL: url, WEFT_DNS_PRIVATE_ADDRESSES: "1", WEFT_SSH_PRIVATE_ADDRESSES: "1", WEFT_GITHUB_WEBHOOK_SECRET: SECRET };
const there = { token, base: AT };

/** What passes between the server and its control plane, and what is done to it on the way. */
const wire = { asked: () => {}, answers: () => undefined, sends: (q, body) => body };
/**
 * From here on the control plane is of a later release to what comes in at one of `ports`: its table is one no agent of
 * today reads, and never the one an agent says it has, as the ETag is a digest of the bytes it sends (decision 0043).
 * With no ports it is itself again.
 */
const later = (...ports) => {
  const to = (q, path) => ports.includes(q.socket.localPort) && q.url.startsWith(path);
  wire.answers = (q) => (to(q, "/v1/agent/routes") ? '{"routes":"as a later release says them"}' : undefined);
  wire.sends = (q, body) => {
    const has = to(q, "/v1/agent/claim") && JSON.parse(body).routes;
    // As long as it was, so what the call says of its length holds.
    return has ? Buffer.from(body.toString("utf8").replace(JSON.stringify(has), JSON.stringify(has.replace(/\w/g, "0")))) : body;
  };
};
/** What the newest claim at each port is answered on: the control plane may hold it for 20 s. */
const claimed = {};
/** Answers the claim held at `port` now, as the control plane does when a hold ends (`{}`) or the server's table has moved. */
const answerClaim = (port, said) => claimed[port]?.headersSent === false && claimed[port].writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(said));
const passes = () => http.createServer((q, r) => {
  if (q.url === "/v1/agent/claim") claimed[q.socket.localPort] = r;
  const chunks = [];
  q.on("data", (d) => chunks.push(d)).on("end", () => {
    const body = wire.sends(q, Buffer.concat(chunks));
    const other = wire.answers(q);
    if (other !== undefined) return void r.writeHead(200, { "content-type": "application/json" }).end(other);
    const on = http.request(`${AT}${q.url}`, { method: q.method, headers: q.headers, agent: false }, (back) => {
      if (r.headersSent) return void back.destroy();
      r.writeHead(back.statusCode, back.headers);
      back.on("error", () => r.destroy()).pipe(r);
    });
    on.on("error", () => r.destroy());
    r.on("close", () => on.destroy());
    on.end(body, () => wire.asked(q, body.toString("utf8")));
  });
});
const passing = [WIRE, OTHER].map((port) => passes().listen(port, "127.0.0.1"));

let [stop, box, work, host] = [];
const files = (version, build) => ({ "package.json": { name: "cut", private: true, scripts: { build } }, "vercel.json": { outputDirectory: "public" }, "public/index.html": `<h1>cut ${version}</h1>\n` });
const pushed = async (version, build) => { put(work, files(version, build)); await commit(work, version); await push(work, "cut"); };
const deployed = async (options = {}) => (await op(["--json", "deploy", "cut"], { code: 0, ...options })).json();
const id = (made) => (made.deployment ?? made).id;
const shown = async () => (await quietly(() => box.visit(host))).text.trim();
/** The deployment's own word for how it is, once it is `status`. */
const ends = (one, status) => built("cut", { id: one, status, ...there, timeout: 120_000 });
await step("a server is connected to a control plane of its own, and a project of it is live", async () => {
  stop = await start("cutoff", env);
  box = await server({ weft: op }, { name: "cut", address: "127.0.0.37", cgroups: true, env: { WEFT_CONTROL_PLANE: `http://127.0.0.1:${WIRE}` } });
  work = await repo("cut", files("v0", "true"));
  await op("projects create cut --repo acme/cut", { code: 0 });
  await ends(id(await deployed()), "ready");
  host = hostOf((await op("--json projects get cut", { code: 0 })).json().url);
  await until("cut to answer", async () => (await shown()).includes("cut v0"));
}, { timeout: 240_000 });
await step("a build that ends while the control plane is away is ended once it is back, and the app answers all along", async () => {
  await pushed("v1", "sleep 5");
  const one = id(await deployed());
  await until("the server to take it", async () => box.said().includes(`${one}}: taken`), { timeout: 60_000 });
  await stop("SIGKILL");
  // The build takes five seconds, and its end is reported to nobody for a while.
  await sleep(15_000);
  includes(await shown(), "cut v0", "what it serves meanwhile");
  stop = await start("cutoff", env);
  await ends(one, "ready");
  await until("cut v1 to be served", async () => (await shown()).includes("cut v1"));
  write("the deployment made before the control plane went is ready, and served");
}, { timeout: 240_000 });
await step("one that stops in the moment a build is reported leaves no deployment half ended: a good one goes live, a failed one says so", async () => {
  let live;
  for (const [n, after] of [0, 1, 2, 4, 8, 16].entries()) {
    const fails = n % 2 === 1;
    await pushed(`half${n}`, fails ? "echo no good; exit 9" : "true");
    let cut;
    const cutting = new Promise((yes) => (cut = yes));
    wire.asked = (q) => {
      if (!q.url.endsWith("/report") || !q.url.includes("/agent/jobs/")) return;
      wire.asked = () => {};
      setTimeout(() => cut(stop("SIGKILL")), after);
    };
    const one = id(await quietly(() => deployed()));
    await Promise.race([cutting, sleep(90_000 * PATIENCE).then(() => { throw new Error(`no build was reported within ${90 * PATIENCE} s`); })]);
    stop = await start("cutoff", env);
    const ended = await quietly(() => ends(one, fails ? "failed" : "ready"));
    if (fails) includes(ended.error ?? "", "9", "why it failed");
    if (!fails) live = `cut half${n}`;
    await until(`${live} to be served`, async () => (await shown()).includes(live), { timeout: 60_000 });
  }
  equal(await psql("SELECT count(*) FROM revisions WHERE status = 'building'"), "0", "deployments left on their way");
  write("cut off in each of six moments after the report, every deployment ended as its build did, and production is the last good one");
}, { timeout: 400_000 });

await step("one that stops once a build is kept as ready, and before production is moved to it, moves it once it is back", async () => {
  await pushed("moved", "true");
  // Production's place is held in the database, so the control plane is waiting there as it is stopped.
  const holding = psql("BEGIN; LOCK TABLE aliases IN EXCLUSIVE MODE; SELECT pg_sleep(3600)").catch(() => {});
  const one = id(await deployed());
  await until("the build to be kept as ready", async () => (await psql(`SELECT status FROM revisions WHERE id = '${one}'`)) === "ready", { timeout: 60_000 });
  const { status, production, going_live } = (await deployments("cut", there)).find((d) => d.id === one);
  equal(JSON.stringify([status, production, going_live]), '["ready",false,true]', "what the list says of it meanwhile");
  await stop("SIGKILL");
  await psql("SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity WHERE datname = current_database() AND pid <> pg_backend_pid()");
  await holding;
  stop = await start("cutoff", env);
  await until("cut moved to be served", async () => (await shown()).includes("cut moved"), { timeout: 60_000 });
  write("the deployment kept as ready is what production serves");
}, { timeout: 200_000 });

await step("a routing table its agent cannot read: its apps answer on, it asks for word of a release alone, and works again once it can", async () => {
  const claims = [];
  const live = await shown();
  wire.asked = (q, body) => q.url === "/v1/agent/claim" && claims.push(JSON.parse(body).routes_unread);
  later(WIRE);
  let one;
  try {
    // A call for work it had already made is answered first: what is deployed only then waits.
    await until("it to ask for a release", async () => claims.some(Boolean), { timeout: 40_000 });
    includes(claims.find(Boolean), "cannot read its routing table", "why it says it asks");
    claims.length = 0;
    one = id(await deployed());
    await until("it to ask again", async () => claims.length > 1, { timeout: 40_000 });
    equal(claims.filter((c) => !c).length, 0, "claims that ask for work");
    equal(await shown(), live, "what its app answers meanwhile");
    equal((await deployments("cut", there)).find((d) => d.id === one).status, "building", "the deploy that waits for it");
    write(`it says: ${claims.find(Boolean).split(":").slice(0, 1)}`);
  } finally {
    later();
    wire.asked = () => {};
  }
  await ends(one, "ready");
}, { timeout: 200_000 });

await step("a hundred deploys of a project wait for a server that is away; one more is refused with nothing made of it, and no other project is", async () => {
  await repo("aside", { "index.html": "<h1>aside</h1>\n" });
  await op("projects create aside --repo acme/aside", { code: 0 });
  await box.stop(["running"]);
  const count = (project) => psql(`SELECT count(*) FROM revisions WHERE project = (SELECT id FROM projects WHERE name = '${project}')`).then(Number);
  const before = await count("cut");
  await quietly(async () => {
    for (let n = 0; n < 100; n += 10) {
      const ran = await Promise.all(Array.from({ length: 10 }, () => op("deploy cut")));
      equal(ran.filter((r) => r.code !== 0).map((r) => r.all), [], `refused among deploys ${n + 1} to ${n + 10}`);
    }
  });
  equal((await count("cut")) - before, 100, "deploys that wait");
  const over = await op("deploy cut", { code: 6 });
  includes(over.all, "100", "what it says");
  equal((await count("cut")) - before, 100, "deploys that wait, after one more was refused");
  await op("deploy aside", { code: 0 });
  // A push past it is no error to GitHub, and the team is told.
  await pushed("a push too many", "true");
  const said = await deliver("push", { ref: "refs/heads/main", after: await git(work, "rev-parse", "HEAD"), deleted: false, repository: { full_name: "acme/cut" } }, { base: AT, secret: SECRET });
  equal([said.status, said.json().deployments], [202, []], "GitHub's push");
  includes((await quietly(() => op("activity", { code: 0, max: 1e6 }))).out, /skipped a push to main of cut[^:]*\n\s*this project has 100 deploys/, "the activity log");
  await box.starts();
  await until("the first of them to end", async () => Number(await psql("SELECT count(*) FROM revisions WHERE status = 'building' AND project = (SELECT id FROM projects WHERE name = 'cut')")) < 99, { timeout: 90_000 });
  await op("deploy cut", { code: 0 });
  write("once the server is back and one has ended, another is taken");
}, { timeout: 300_000 });
await step("an app moves off a server though its next server, and then its own, cannot read their tables for a while, and no visitor is refused", async () => {
  await op("projects delete cut", { code: 0 });
  const hosts = [];
  for (const name of ["moves", "follows"]) {
    await repo(name, { "package.json": { name, private: true, scripts: { start: "node server.js" } }, "server.js": `require("http").createServer((q, r) => r.end("${name}\\n")).listen(process.env.PORT);\n` });
    await op(`projects create ${name} --repo acme/${name}`, { code: 0 });
    await built(name, { id: id((await op(`--json deploy ${name}`, { code: 0 })).json()), ...there });
    hosts.push(hostOf((await op(`--json projects get ${name}`, { code: 0 })).json().url));
  }
  await op("projects delete aside", { code: 0 });
  const other = await server({ weft: op }, { name: "cuu", address: "127.0.0.40", cgroups: true, env: { WEFT_CONTROL_PLANE: `http://127.0.0.1:${OTHER}` } });
  const holds = async (one) => { const list = (await quietly(() => op("--json servers list", { code: 0 }))).json(); return ((list.servers ?? list).find((s) => s.id === one.id).apps ?? []).length; };
  const unread = {};
  wire.asked = (q, body) => { if (q.url === "/v1/agent/claim") unread[q.socket.localPort] ??= JSON.parse(body).routes_unread; };
  // `one`, behind `port`, cannot read its table until 20 s after its last heartbeat, and has read it 5 s later. Quiet for 30 s it
  // would have failed, as nothing asks a router at a loopback address, and its apps be started elsewhere (decision 0177). Its
  // last heartbeat may be 20 s old as its turn comes, so the claim it holds is ended first, and it makes another.
  const cannotRead = async (one, port, meanwhile = async () => {}) => {
    const beat = async () => Number(await psql(`SELECT last_seen FROM servers WHERE id = '${one.id}'`));
    const from = Date.now();
    answerClaim(port, {});
    await until("its agent to call in", async () => (await beat()) >= from, { timeout: 30_000, every: 100 });
    delete unread[port];
    later(port);
    answerClaim(port, { changed: true });
    await until("its agent to say that it cannot read its table", async () => unread[port], { timeout: 30_000, every: 100 });
    includes(unread[port], "cannot read its routing table", "why it says it asks");
    await meanwhile();
    await sleep(Math.max(0, (await beat()) + 20_000 - Date.now()));
  };
  let [end, missed] = [false, []];
  const visitor = (async () => { while (!end) { for (const h of hosts) { const a = await quietly(() => box.visit(h, "/", { timeout: 40_000 })).catch((e) => ({ status: String(e.message) })); if (a.status !== 200) missed.push(`${h.split("-")[0]} ${a.status} ${String(a.text ?? "").slice(0, 80).trim()}`); } await sleep(80); } })();
  try {
    // Which of the two goes first is as their projects' ids fell, made up for the run.
    await cannotRead(other, OTHER, () => op(["servers", "drain", box.id], { code: 0, short: (out) => out.replace(/^Moving \S+ from/, "Moving one of its apps from") }));
    equal(await holds(other), 0, "apps on the server that cannot read its table");
    // Its table back now, and not once the next one has called in: that takes up to 5 s more, and it would be quiet for 30.
    later();
    await cannotRead(box, WIRE);
    later();
    await until("both apps to be on the other server", async () => (await holds(other)) === 2, { timeout: 150_000, every: 1000 });
    await until("the other server to answer for both", async () => (await Promise.all(hosts.map((h) => quietly(() => other.visit(h))))).every((a) => a.status === 200), { timeout: 60_000 });
  } finally {
    later();
    wire.asked = () => {};
    end = true;
    await visitor;
  }
  equal([...new Set(missed)], [], "what visitors were answered beside the apps' own");
  equal(await psql("SELECT what FROM activity WHERE what ~ '^started (moves|follows).* again'"), "", "apps started elsewhere as of a server that failed, and not moved");
  await other.stop();
  write("both moved once each side could read its table again, and every visitor was answered");
}, { timeout: 400_000 });

await box?.die();
await stop?.();
for (const one of passing) { one.close(); one.closeAllConnections(); }
await gone();
done();
