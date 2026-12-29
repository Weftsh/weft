// Where an app runs, and what follows it there: a preview promoted from one server to another, a release command, moves
// off a server of apps that cannot run, what waits for a project that is taken down, and a worker that is stopped.
// Covers: crates/application/src/{placing,promoting,release_command,moving,moving_target,removing_made,whereabouts}
// Covers: crates/application/src/rebuilds crates/domain/src/{placement,moves}
// Covers: bins/control-plane/src/{project_deletion,moving} crates/adapters/postgres/src/{project_deletion,moves}
// Covers: bins/control-plane/src/{project_stops,http/project_stop} bins/agent/src/stopped crates/domain/src/project_stop
// Covers: bins/agent/src/moving web/dashboard/src/{running-list,running-words,stop-project,start-project}
import { address, area, check, commit, CP, deploy, done, equal, git, heard, hostOf, includes, lacks, push, put, quietly, repo, sleep, step, until, weft, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn } from "../browser.mjs";
import { newcomer, server } from "../team.mjs";

area("places", "Promotions, moves and takedowns: what follows an app", { told: true });
let ora, live, tries, released;
let unanswered;
const mine = () => ({ token: ora.token, as: "pl-ora" });
const said = (one) => one.error ?? one.reason ?? JSON.stringify(one).slice(0, 400);
const app = (version) => `const fs = require("fs");
const at = (f) => { try { return fs.readFileSync(f, "utf8").trim(); } catch { return "none"; } };
const jobs = [];
require("http").createServer((q, r) => {
  if (q.method === "POST") { jobs.push(q.url); console.log("job " + q.url); return r.end("ok"); }
  if (q.url === "/api/tick") { console.log("cron ticked in ${version}"); return r.end("ok"); }
  if (q.url === "/jobs") return r.end(jobs.length + "\\n");
  if (q.url === "/greeting") return r.end((process.env.GREETING ?? "none") + "\\n");
  if (q.url === "/released") return r.end(at("released.txt") + "\\n");
  r.end("${version}\\n");
}).listen(process.env.PORT);
`;
const pkg = { name: "pl", private: true, scripts: { start: "node server.js" } };
const crons = { crons: [{ path: "/api/tick", schedule: "* * * * *" }] };
/** Asks `project`'s production, at whichever server, what it answers at `at`. */
const at = async (box, project, path = "/") => quietly(async () => box.visit(await address(project, mine()), path, { timeout: 20_000 }));
const answers = (box, project, wanted, path) => until(`${project} to answer ${wanted}`, async () => { const a = await at(box, project, path); return a.status === 200 && a.text === `${wanted}\n`; }, { timeout: 90_000 });
const branch = async (name, files, on) => {
  const work = await repo(name, files.main);
  await git(work, "checkout", "-q", "-b", on);
  put(work, files.branch);
  await commit(work, on);
  await push(work, name, on);
  return work;
};
const jobsOf = async (project) => { const list = (await quietly(() => ora.weft(["--json", "jobs", "list", project], { code: 0 }))).json(); return list.jobs ?? list; };

await step("a team with a server for production and one for previews", async () => {
  ora = await newcomer("pl-ora");
  live = await server(ora, { name: "u", address: "127.0.0.21", cgroups: true });
  tries = await server(ora, { name: "v", address: "127.0.0.22", cgroups: true });
  await ora.weft(["servers", "label", live.id, "prod"], { code: 0 });
  await ora.weft(["servers", "label", tries.id, "preview"], { code: 0 });
});
await step("a preview promoted is built where production runs, with visitors coming and jobs waiting", async () => {
  await branch("pl-shop", { main: { "package.json": pkg, "server.js": app("shop v1"), "vercel.json": crons }, branch: { "server.js": app("shop v2") } }, "next");
  await ora.weft("projects create pl-shop --repo acme/pl-shop", { code: 0 });
  await deploy("pl-shop", [], mine());
  await answers(live, "pl-shop", "shop v1");
  const preview = await deploy("pl-shop", ["--branch", "next"], mine());
  await heard("pl-shop", { id: preview.id, ...mine() });
  for (const n of [1, 2, 3]) await ora.weft(["jobs", "enqueue", "pl-shop", "--path", `/api/late/${n}`, "--delay", "6"], { code: 0 });
  let [stop, sent] = [false, 0];
  const missed = [];
  const out = [];
  const visitors = (async () => { while (!stop) { sent += 1; const a = await at(live, "pl-shop").catch((e) => ({ status: String(e.message) })); if (a.status !== 200) { missed.push(`${a.status} ${String(a.text ?? "").slice(0, 80)}`); out[1] = Date.now(); out[0] ??= out[1]; } await sleep(60); } })();
  try {
    await ora.weft(["promote", "pl-shop", preview.id], { code: 0 });
    await answers(live, "pl-shop", "shop v2");
    await until("its three jobs to be done", async () => (await jobsOf("pl-shop")).filter((j) => (j.state ?? j.status) === "done").length === 3, { timeout: 60_000 });
    unanswered = missed;
    await heard("pl-shop", mine());
  } finally {
    // What it serves again is what the steps after this one look for, however this one ended.
    stop = true;
    await visitors;
    await ora.weft("rollback pl-shop", { code: 0 });
  }
  // How long differs from one run to the next, so it is said where a person watches and not in the transcript.
  if (missed.length > 0) console.log(`[places] ${missed.length} of ${sent} visitors were not answered, for ${((out[1] - out[0]) / 1000).toFixed(1)} s: ${[...new Set(missed)].join(" | ")}`);
  check(missed.every((one) => one.startsWith("503 This app is not ready on this server yet")), `visitors were answered otherwise: ${[...new Set(missed)].join(" | ")}`);
  write("the preview, built on the server for previews, answers as production on production's, and its jobs were delivered");
  await answers(live, "pl-shop", "shop v1");
}, { timeout: 300_000 });
await step("and no visitor of production's goes unanswered meanwhile", async () => {
  check(unanswered, "nothing was promoted, so nobody was kept waiting for it");
  equal(unanswered.length, 0, "visitors told that the app is not ready on this server yet");
});
await step("promoted on the dashboard, a preview is said to be on its way, at 1280 and 375; production then has its own variables, and the preview stays as it was", async () => {
  const slow = { ...pkg, scripts: { ...pkg.scripts, build: "sleep 8" } };
  await branch("pl-page", { main: { "package.json": slow, "server.js": app("page v1") }, branch: { "server.js": app("page v2") } }, "next");
  await ora.weft("projects create pl-page --repo acme/pl-page", { code: 0 });
  for (const [environment, value] of [["production", "in production"], ["preview", "in previews"]]) await ora.weft(["env", "set", "pl-page", "GREETING", value, "--environment", environment], { code: 0 });
  await deploy("pl-page", [], mine());
  await answers(live, "pl-page", "page v1");
  const preview = await deploy("pl-page", ["--branch", "next"], mine());
  const headers = { "x-weft-protection-bypass": (await ora.weft("--json bypass create pl-page", { code: 0 })).json().token };
  // The preview at its branch's address, on the server for previews: its version, and the value it was given.
  const previewed = () => quietly(() => Promise.all(["/", "/greeting"].map(async (path) => { const a = await tries.visit(hostOf(preview.url), path, { headers }); return `${a.status} ${a.text.trim()}`; })));
  const itsOwn = ["200 page v2", "200 in previews"];
  await until("the preview to answer with its own value", async () => JSON.stringify(await previewed()) === JSON.stringify(itsOwn));
  const page = await person();
  await signIn(page, "pl-ora");
  await page.goto(`${CP}/project/?name=pl-page`);
  await settled(page);
  // Each deployment's row, the newest first: production's own build of the preview gets one above the preview's.
  const row = (n) => page.locator("li:has([data-deploy-header])").nth(n);
  const says = async (n) => (await row(n).locator("[data-deploy-header]").innerText()).split("\n").filter((word) => !/ago$|^just now$/.test(word)).join(" ");
  await row(0).getByRole("button", { name: /^Promote/ }).click();
  await row(2).waitFor();
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    equal([await says(0), await says(1), await says(2)], ["Building next", "Running next", "Running Production main"], `the rows at ${width}: its build, the preview, and what production serves until that is ready`);
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `places-promoting-${width}`);
  }
  equal((await at(live, "pl-page")).text, "page v1\n", "what production serves meanwhile");
  await answers(live, "pl-page", "page v2");
  equal((await at(live, "pl-page", "/greeting")).text, "in production\n", "the value production's own build of it runs with");
  // The table that made it production's would have brought the preview's address along to this server.
  equal((await quietly(() => live.visit(hostOf(preview.url), "/", { headers }))).status, 404, "the preview's address on production's server");
  // The page reads again by itself: nobody reloads it.
  // Read in the moment before the server says what its app does, it says "Ready" and is not read again.
  let last;
  await until("the page to say that production is the preview's build", async () => /^(Running|Ready) Production next$/.test((last = await says(0))), { timeout: 30_000 })
    .catch((error) => { throw new Error(`${error.message}; its first row says: ${last}`); });
  await shot(page, "places-promoted-375");
  equal(await previewed(), itsOwn, "the preview at its own address, once promoted");
  equal(page.met, [], "errors in their browser");
  await page.context().close();
}, { timeout: 200_000, guarded: true });
await step("promoted in a project that never deployed production, it is placed: it answers, its jobs come and its cron runs", async () => {
  await branch("pl-first", { main: { "a.txt": "x" }, branch: { "package.json": pkg, "server.js": app("first v1"), "vercel.json": crons } }, "idea");
  await ora.weft("projects create pl-first --repo acme/pl-first", { code: 0 });
  const preview = await deploy("pl-first", ["--branch", "idea"], mine());
  await heard("pl-first", { id: preview.id, ...mine() });
  try {
    await ora.weft(["promote", "pl-first", preview.id], { code: 0 });
    await answers(live, "pl-first", "first v1");
    await ora.weft("jobs enqueue pl-first --path /api/one", { code: 0 });
    await answers(live, "pl-first", "1", "/jobs");
    await until("its cron to run", async () => /cron ticked in first v1/.test((await quietly(() => ora.weft("logs pl-first --lines 400", { max: 1e6 }))).out), { timeout: 100_000, every: 2000 });
    write("its cron ran");
  } finally {
    // Its production a deployment of its own again: `drains` is where one that a preview shares moves.
    await repo("pl-first", { "package.json": pkg, "server.js": app("first v1"), "vercel.json": crons });
    await deploy("pl-first", [], mine());
  }
}, { timeout: 300_000 });
await step("a release command runs before a deployment goes live; one that fails keeps the deployment off", async () => {
  const release = (then) => ({ "package.json": pkg, "server.js": app("rel v1"), Procfile: `web: node server.js\nrelease: echo released-by-release >> released.txt; echo RELEASE RAN; ${then}\n` });
  await repo("pl-rel", release("true"));
  await ora.weft("projects create pl-rel --repo acme/pl-rel", { code: 0 });
  const one = await deploy("pl-rel", [], mine());
  await answers(live, "pl-rel", "rel v1");
  await answers(live, "pl-rel", "released-by-release", "/released");
  await repo("pl-rel", { ...release("exit 3"), "server.js": app("rel v2") });
  const two = await deploy("pl-rel", [], { ...mine(), status: "failed" });
  write(`a release that fails: ${said(two)}`);
  await answers(live, "pl-rel", "rel v1");
  released = one.id;
}, { timeout: 300_000 });
await step("a server is drained to its end though one of its apps has no deployment that works, and another is taken down", async () => {
  await repo("pl-never", { "package.json": { ...pkg, scripts: { start: "node server.js", build: "exit 4" } }, "server.js": app("never") });
  await ora.weft("projects create pl-never --repo acme/pl-never", { code: 0 });
  await deploy("pl-never", [], { ...mine(), status: "failed" });
  await quietly(() => until("a job of pl-shop's to wait", async () => (await ora.weft("jobs enqueue pl-shop --path /api/after --delay 20")).code === 0));
  await weft(["abuse", "takedown", "pl-shop", "--reason", "walked"], { code: 0 });
  await ora.weft(["servers", "label", tries.id, "prod,preview"], { code: 0 });
  // Once is enough: an app that has just moved is not moved again until its old server has stopped forwarding, ten minutes on.
  // Its apps go in the order of their projects' ids, made up for the run: which is first says nothing.
  await ora.weft(["servers", "drain", live.id], { code: 0, short: (out) => out.replace(/^Moving \S+( previews)? from/, "Moving one of its apps from") });
  await until("it to hold nothing", async () => { const list = (await quietly(() => ora.weft("--json servers list", { code: 0 }))).json(); return ((list.servers ?? list).find((s) => s.id === live.id).apps ?? []).length === 0; }, { timeout: 200_000, every: 2000 });
  await answers(tries, "pl-first", "first v1");
  await answers(tries, "pl-rel", "rel v1");
  write("every app it held is off it, the one with nothing to run and the one taken down too");
  const log = (await quietly(() => ora.weft("activity", { code: 0, max: 1e6 }))).out;
  write([...new Set(log.split("\n").filter((l) => /moved pl-(never|shop)/.test(l)).map((l) => l.trim().replace(/^.*?(?=moved pl-)/, "")))].sort().join("\n"));
}, { timeout: 400_000 });
await step("what was released is not released again where it is built again", async () => {
  const ran = (said) => said.split("\n").filter((l) => /RELEASE RAN$/.test(l.trim()) && !l.includes("echo")).length;
  const logs = await until("its build's log", async () => (await quietly(() => ora.weft(["logs", "pl-rel", "--lines", "1000"], { code: 0, max: 1e6 }))).out);
  const log = (await quietly(() => ora.weft(["deployments", "logs", "pl-rel", released, "--lines", "1000"], { max: 1e6 }))).out;
  equal(Math.max(ran(logs.split("\n").filter((l) => l.includes(released)).join("\n")), ran(log)), 1, "times the release ran for the first deployment");
  write(`what the release wrote in the build's folder, where it was built again: ${(await at(tries, "pl-rel", "/released")).text.trim()}`);
});
await step("a project taken down keeps its jobs; they are delivered once it is restored", async () => {
  equal((await at(tries, "pl-shop")).status, 404, "the project taken down, to a visitor");
  const waiting = (await jobsOf("pl-shop")).find((j) => j.path === "/api/after");
  write(`its job is ${waiting.state ?? waiting.status}`);
  check((waiting.state ?? waiting.status) !== "dead", "the job was given up while nobody could take it");
  await weft("abuse restore pl-shop", { code: 0 });
  await answers(tries, "pl-shop", "shop v1");
  await until("the job to be done", async () => ((await jobsOf("pl-shop")).find((j) => j.path === "/api/after") ?? {}).state === "done" || /done/.test(JSON.stringify((await jobsOf("pl-shop")).find((j) => j.path === "/api/after"))), { timeout: 120_000, every: 1000 });
  write("restored, it answers, and its job is done");
}, { timeout: 250_000, guarded: true });
await step("a worker stopped while a deploy of it builds writes nothing after its project says stopped, and writes again once it is started", async () => {
  const worker = (version) => `setInterval(() => console.log("${version} " + process.env.GREETING + " " + Date.now()), 1000);\n`;
  /** What the worker wrote after the moment `since`, the oldest first: when, and in which version with which variable. */
  const wrote = async (since) => {
    const list = (await quietly(() => ora.weft("--json logs pl-work --lines 1000", { code: 0, max: 1e6 }))).json();
    const found = list.lines.map((l) => /^(v\d \S+) (\d{13})$/.exec(l.text.trim())).filter(Boolean).map(([, who, at]) => ({ who, at: Number(at) }));
    return found.filter((l) => l.at > since).sort((a, b) => a.at - b.at);
  };
  const work = await repo("pl-work", { "package.json": { name: "pl-work", private: true }, Procfile: "worker: node worker.js\n", "worker.js": worker("v1") });
  await ora.weft("projects create pl-work --repo acme/pl-work", { code: 0 });
  await ora.weft("env set pl-work GREETING ahoy", { code: 0 });
  await deploy("pl-work", [], mine());
  await until("the worker to write", async () => (await wrote(0)).length > 0, { timeout: 60_000, every: 1000 });
  put(work, { "package.json": { name: "pl-work", private: true, scripts: { build: "sleep 10" } }, "worker.js": worker("v2") });
  await commit(work, "v2");
  await push(work, "pl-work");
  const next = (await quietly(() => ora.weft("--json deploy pl-work", { code: 0 }))).json();
  const builds = async () => (await quietly(() => ora.weft(["deployments", "logs", "pl-work", next.id]))).out.includes("sleep 10");
  await until("its deploy to build", builds, { timeout: 60_000, every: 500 });
  await ora.weft("projects stop pl-work", { code: 0 });
  const stood = async () => (await quietly(() => ora.weft("--json projects get pl-work", { code: 0 }))).json().stopped;
  await until("the project to say stopped", async () => (await stood()).state === "stopped", { timeout: 90_000, every: 200 });
  const stopped = Date.now();
  // As long as the build and a worker's first line would take, and what was written until then to come in.
  await sleep(15_000);
  equal((await wrote(stopped)).length, 0, "lines the worker wrote after its project said stopped");
  check((await wrote(0)).every((l) => l.who === "v1 ahoy"), "the deploy from before the stop started its worker");
  write("stopped as its next version was built, the worker wrote its last line before the project said stopped");
  await ora.weft("projects start pl-work", { code: 0 });
  const [first] = await until("the worker to write again", async () => { const more = await wrote(stopped); return more.length > 0 && more; }, { timeout: 60_000, every: 1000 });
  equal(first.who, "v1 ahoy", "the version and the variable it starts again with");
  await ora.weft("projects start pl-work", { code: 0 });
}, { timeout: 420_000 });
await step("an app stopped on its project's Settings tab says so there and in the list, to its visitors too, until it is started there", async () => {
  const page = await person();
  await quietly(() => signIn(page, "pl-ora"));
  const go = async (path) => { await page.goto(`${CP}${path}`); await settled(page); };
  const line = (label) => page.getByRole("listitem", { name: label, exact: true });
  await go("/project/?name=pl-first&tab=settings");
  await line("Stop project").getByRole("button", { name: "Stop pl-first" }).click();
  const dialog = page.getByRole("alertdialog");
  includes(await dialog.innerText(), "Its visitors see that it is stopped, and a push does not start it.", "what it asks");
  await dialog.getByRole("button", { name: "Stop pl-first" }).click();
  // Nobody loads the page again: it says so by itself once every server has said that nothing of it runs there.
  await page.getByText(/^pl-first was stopped by pl-ora .*, and nothing of it runs\.$/).waitFor({ timeout: 90_000 });
  equal((await at(tries, "pl-first")).status, 503, "what a visitor gets");
  for (const width of [375, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    equal(await sideways(page), 0, `pixels past the edge at ${width}`);
    await shot(page, `places-stopped-${width}`);
  }
  await go("/");
  const row = page.getByRole("list", { name: "Projects" }).getByRole("listitem").filter({ hasText: "pl-first" });
  includes(await row.innerText(), "Stopped · by pl-ora", "what the list says");
  equal(await row.getByRole("link").count(), 1, "links of its row, its name's alone");
  await go("/project/?name=pl-first&tab=settings");
  await line("Start project").getByRole("button", { name: "Start pl-first" }).click();
  await line("Stop project").waitFor({ timeout: 10_000 });
  await answers(tries, "pl-first", "first v1");
  write("stopped on the page, it answers 503; started there, it answers as before");
}, { timeout: 250_000 });
await step("a project deleted says what stays in the team's bucket", async () => {
  const gone = await ora.weft("projects delete pl-never", { code: 0 });
  includes(gone.all, /bucket/, "what it says");
  lacks((await ora.weft("projects list", { code: 0 })).out, "pl-never");
});
await live?.stop();
await tries?.stop();
await close();
done();
