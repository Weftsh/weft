// Where an app runs, and what follows it there: a preview promoted from one server to another, a release command, moves
// off a server of apps that cannot run, and what waits for a project that is taken down.
import { address, area, check, commit, deploy, done, equal, git, includes, lacks, push, put, quietly, repo, sleep, step, until, weft, write } from "../lib.mjs";
import { newcomer, server } from "../team.mjs";

area("places", "Promotions, moves and takedowns: what follows an app");
let ora, live, tries;
let unanswered = [];
const mine = () => ({ token: ora.token, as: "pl-ora" });
const said = (one) => one.error ?? one.reason ?? JSON.stringify(one).slice(0, 400);
const app = (version) => `const fs = require("fs");
const at = (f) => { try { return fs.readFileSync(f, "utf8").trim(); } catch { return "none"; } };
const jobs = [];
require("http").createServer((q, r) => {
  if (q.method === "POST") { jobs.push(q.url); console.log("job " + q.url); return r.end("ok"); }
  if (q.url === "/api/tick") { console.log("cron ticked in ${version}"); return r.end("ok"); }
  if (q.url === "/jobs") return r.end(jobs.length + "\\n");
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
  for (const n of [1, 2, 3]) await ora.weft(["jobs", "enqueue", "pl-shop", "--path", `/api/late/${n}`, "--delay", "6"], { code: 0 });
  let [stop, sent] = [false, 0];
  const missed = [];
  const out = [];
  const visitors = (async () => { while (!stop) { sent += 1; const a = await at(live, "pl-shop").catch((e) => ({ status: String(e.message) })); if (a.status !== 200) { missed.push(`${a.status} ${String(a.text ?? "").slice(0, 80)}`); out[1] = Date.now(); out[0] ??= out[1]; } await sleep(60); } })();
  await ora.weft(["promote", "pl-shop", preview.id], { code: 0 });
  await answers(live, "pl-shop", "shop v2");
  await until("its three jobs to be done", async () => (await jobsOf("pl-shop")).filter((j) => (j.state ?? j.status) === "done").length === 3, { timeout: 60_000 });
  stop = true;
  await visitors;
  unanswered = missed;
  // How long differs from one run to the next, so it is said where a person watches and not in the transcript.
  if (missed.length > 0) console.log(`[places] ${missed.length} of ${sent} visitors were not answered, for ${((out[1] - out[0]) / 1000).toFixed(1)} s: ${[...new Set(missed)].join(" | ")}`);
  check(missed.every((one) => one.startsWith("503 This app is not ready on this server yet")), `visitors were answered otherwise: ${[...new Set(missed)].join(" | ")}`);
  write("the preview, built on the server for previews, answers as production on production's, and its jobs were delivered");
  await ora.weft("rollback pl-shop", { code: 0 });
  await answers(live, "pl-shop", "shop v1");
}, { timeout: 300_000 });
await step("and no visitor of production's goes unanswered meanwhile", async () => {
  equal(unanswered.length, 0, "visitors told that the app is not ready on this server yet");
}, { known: "production names the preview's build at once and builds it only then, where its server has none: 503 for as long as the build takes" });
await step("promoted in a project that never deployed production, it is placed: it answers, its jobs come and its cron runs", async () => {
  await branch("pl-first", { main: { "a.txt": "x" }, branch: { "package.json": pkg, "server.js": app("first v1"), "vercel.json": crons } }, "idea");
  await ora.weft("projects create pl-first --repo acme/pl-first", { code: 0 });
  const preview = await deploy("pl-first", ["--branch", "idea"], mine());
  await ora.weft(["promote", "pl-first", preview.id], { code: 0 });
  await answers(live, "pl-first", "first v1");
  await ora.weft("jobs enqueue pl-first --path /api/one", { code: 0 });
  await answers(live, "pl-first", "1", "/jobs");
  await until("its cron to run", async () => /cron ticked in first v1/.test((await quietly(() => ora.weft("logs pl-first --lines 400", { max: 1e6 }))).out), { timeout: 100_000, every: 2000 });
  write("its cron ran");
  // Its production a deployment of its own again: `drains` is where one that a preview shares moves.
  await repo("pl-first", { "package.json": pkg, "server.js": app("first v1"), "vercel.json": crons });
  await deploy("pl-first", [], mine());
}, { timeout: 300_000 });
await step("a release command runs once for each deployment, not again where it is built again; one that fails keeps the deployment off", async () => {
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
  // Moved to the other server, it is built again there, and released no second time.
  await ora.weft(["servers", "label", tries.id, "prod,preview"], { code: 0 });
  await ora.weft(["servers", "drain", live.id], { code: 0 });
  await answers(tries, "pl-rel", "rel v1");
  const logs = await until("its build's log", async () => (await quietly(() => ora.weft(["logs", "pl-rel", "--lines", "1000"], { code: 0, max: 1e6 }))).out);
  const ran = logs.split("\n").filter((l) => l.includes(one.id) && l.includes("RELEASE RAN") && !l.includes("echo")).length;
  const log = (await quietly(() => ora.weft(["deployments", "logs", "pl-rel", one.id, "--lines", "1000"], { max: 1e6 }))).out;
  const times = Math.max(ran, log.split("\n").filter((l) => /RELEASE RAN$/.test(l.trim())).length);
  equal(times, 1, "times the release ran for the first deployment");
  write(`what the release wrote in the build's folder, where it was built again: ${(await at(tries, "pl-rel", "/released")).text.trim()}`);
}, { timeout: 400_000 });
await step("a server is drained to its end though one of its apps has no deployment that works, and another is taken down", async () => {
  await until("the first server to hold nothing", async () => { const list = (await quietly(() => ora.weft("--json servers list", { code: 0 }))).json(); return ((list.servers ?? list).find((s) => s.id === live.id).apps ?? []).length === 0; }, { timeout: 150_000, every: 2000 });
  await ora.weft(["servers", "undrain", live.id], { code: 0 });
  await repo("pl-never", { "package.json": { ...pkg, scripts: { start: "node server.js", build: "exit 4" } }, "server.js": app("never") });
  await ora.weft("projects create pl-never --repo acme/pl-never", { code: 0 });
  await deploy("pl-never", [], { ...mine(), status: "failed" });
  await quietly(() => until("a job of pl-shop's to wait", async () => (await ora.weft("jobs enqueue pl-shop --path /api/after --delay 20")).code === 0));
  await ora.weft(["servers", "label", live.id, "prod,preview"], { code: 0 });
  await weft(["abuse", "takedown", "pl-shop", "--reason", "walked"], { code: 0 });
  await ora.weft(["servers", "drain", tries.id], { code: 0 });
  await until("the second server to hold nothing", async () => { const list = (await quietly(() => ora.weft("--json servers list", { code: 0 }))).json(); return ((list.servers ?? list).find((s) => s.id === tries.id).apps ?? []).length === 0; }, { timeout: 200_000, every: 2000 });
  await answers(live, "pl-first", "first v1");
  await answers(live, "pl-rel", "rel v1");
  write("every app it held is off it, the one with nothing to run and the one taken down too");
  const log = (await quietly(() => ora.weft("activity", { code: 0, max: 1e6 }))).out;
  write([...new Set(log.split("\n").filter((l) => /pl-never|pl-shop/.test(l) && /mov|run|start/i.test(l)).map((l) => l.trim().replace(/^.*?(?=(weft|moved|pl-))/i, "")))].slice(0, 6).join("\n"));
}, { timeout: 500_000 });
await step("a project taken down keeps its jobs; they are delivered once it is restored", async () => {
  equal((await at(live, "pl-shop")).status, 404, "the project taken down, to a visitor");
  const waiting = (await jobsOf("pl-shop")).find((j) => j.path === "/api/after");
  write(`its job is ${waiting.state ?? waiting.status}`);
  check((waiting.state ?? waiting.status) !== "dead", "the job was given up while nobody could take it");
  await weft("abuse restore pl-shop", { code: 0 });
  await answers(live, "pl-shop", "shop v1");
  await until("the job to be done", async () => ((await jobsOf("pl-shop")).find((j) => j.path === "/api/after") ?? {}).state === "done" || /done/.test(JSON.stringify((await jobsOf("pl-shop")).find((j) => j.path === "/api/after"))), { timeout: 120_000, every: 1000 });
  write("restored, it answers, and its job is done");
}, { timeout: 250_000 });
await step("a project deleted says what stays in the team's bucket", async () => {
  const gone = await ora.weft("projects delete pl-never", { code: 0 });
  includes(gone.all, /bucket/, "what it says");
  lacks((await ora.weft("projects list", { code: 0 })).out, "pl-never");
});
await live?.stop();
await tries?.stop();
done();
