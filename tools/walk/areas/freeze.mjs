// An idle app freezes, and wakes for the next visitor; replicas, and an app that asks for more than there is.
// Covers: crates/domain/src/{freeze,wake,lifecycle,replicas} crates/contracts/src/wake
// Covers: bins/router/src/{waking,lifecycle} bins/agent/src/{claims,freezing,limits,over_memory,over_memory_kept,reconciling,replicas,snapshots,turns,upstreams} bins/cli/src/over_memory
// Covers: web/dashboard/src/{freeze,freeze-words}
import fs from "node:fs";
import net from "node:net";
import { address, area, built, check, commit, deploy, deployments, done, E, equal, heard, hostOf, includes, PATIENCE, push, put, repo, serves, sleep, step, together, until, visit, weft, write } from "../lib.mjs";

area("freeze", "Idle apps freeze and wake", { told: true });
const app = `const boot = Date.now();
module.exports = require("node:http").createServer((q, r) => { r.setHeader("content-type", "text/plain"); r.end("nap v1 " + q.url + " pid"); });
// Two seconds to start, in which a visitor may leave.
setTimeout(() => module.exports.listen(process.env.PORT), 2000);
// Every second it runs, started or restored, the time goes into a file beside it, which outlives a freeze.
setInterval(() => require("node:fs").appendFileSync("ran-at.txt", Date.now() + "\\n"), 1000);`;
await step("a project says when its production and previews freeze, and refuses a time that is none", async () => {
  await repo("nap", { "server.js": app, "package.json": { name: "nap", scripts: { start: "node server.js" } } });
  await weft("projects create nap --repo acme/nap", { code: 0 });
  await weft("projects update nap --freeze-production 1 --freeze-previews 1", { code: 0 });
  await weft("projects update nap --freeze-production soon");
  await weft("projects get nap", { code: 0 });
  // Its front page rendered by a function that is told nothing of who asks, and kept for a second.
  const page = { "config.json": { version: 3, routes: [{ src: "/", dest: "/page" }] }, "static/robots.txt": "",
    "functions/page.func/.vc-config.json": { runtime: "nodejs22.x", handler: "index.js", launcherType: "Nodejs" },
    "functions/page.func/index.js": `module.exports = (q, r) => r.end("rendered\\n");`,
    "functions/page.prerender-config.json": { expiration: 1, allowHeader: [] } };
  // One that sleeps until a deploy goes on beside it, and one whose deploy waits 20 seconds for it to listen.
  for (const [name, after] of [["drowsy", 0], ["tardy", 20_000]]) {
    await repo(name, { "server.js": app.replace("2000", after), "package.json": { name, scripts: { start: "node server.js" } } });
    await weft(`projects create ${name} --repo acme/${name}`, { code: 0 });
  }
  await weft("projects update drowsy --freeze-production 1", { code: 0 });
  await repo("dozer", { "vercel.json": { buildCommand: "mkdir -p .vercel && cp -a prebuilt .vercel/output" },
    ...Object.fromEntries(Object.entries(page).map(([name, text]) => [`prebuilt/${name}`, text])) });
  await weft("projects create dozer --repo acme/dozer", { code: 0 });
  await weft("projects update dozer --freeze-production 1", { code: 0 });
});
let [live, nap, dozer] = [];
await step("an app nobody visits for its minute is frozen", async () => {
  live = await deploy("nap");
  await deploy("dozer");
  await deploy("drowsy");
  dozer = await address("dozer");
  await serves(dozer, "/", (a) => a.status === 200 && a.text.includes("rendered"));
  nap = await address("nap");
  await serves(nap, "/", (a) => a.status === 200);
  await until("nap to freeze", async () => /frozen|asleep|sleep/i.test((await weft("deployments list nap")).out), { timeout: 140_000, every: 3000 });
  await weft("deployments list nap", { code: 0 });
}, { timeout: 200_000 });
const frozen = async () => /frozen|asleep|sleep/i.test((await weft("deployments list nap")).out);
await step("a frozen app wakes while another app's deploy waits for that app to listen", async () => {
  const drowsy = await address("drowsy");
  await until("drowsy to freeze", async () => /frozen|asleep|sleep/i.test((await weft("deployments list drowsy")).out), { timeout: 140_000, every: 3000 });
  const said = (await weft("--json deploy tardy", { code: 0 })).json();
  const { id } = said.deployment ?? said;
  await until("tardy's deploy to wait for it", async () => /Waiting on \d+/.test((await weft(`deployments logs tardy ${id}`)).out), { timeout: 60_000 });
  const from = Date.now();
  equal((await visit(drowsy, "/beside")).status, 200, "what drowsy's visitor is answered");
  check(Date.now() - from < 8_000 * PATIENCE, `waking took ${Date.now() - from} ms`);
  equal((await deployments("tardy"))[0].status, "building", "tardy's deploy, once drowsy was awake");
  await built("tardy", { id });
}, { timeout: 280_000 });
await step("a visitor who leaves while it wakes does not keep it up: it is frozen again after its minute", async () => {
  const socket = net.connect(8080, "127.0.0.1");
  await new Promise((yes) => socket.once("connect", yes));
  socket.write(`GET /gone HTTP/1.1\r\nhost: ${nap}\r\n\r\n`);
  await sleep(400);
  socket.destroy();
  const gone = Date.now();
  // By the app's own lines. Its state is said once a turn of the agent, and one whose wake waited behind another app's
  // deploy may be frozen again before it was ever said awake; what it printed since that turn goes with it.
  const builds = `${E}/data-a/builds`;
  const file = fs.readdirSync(builds).map((project) => `${builds}/${project}/${live.id}/ran-at.txt`).find((one) => fs.existsSync(one));
  check(file, "nap wrote down no time it ran");
  const ranAt = () => Number(fs.readFileSync(file, "utf8").trim().split("\n").at(-1));
  await until("nap to run for the visitor who had gone", async () => ranAt() > gone, { timeout: 90_000, every: 1000 });
  // "Frozen" may still be what was said before it woke, so its lines have to have stopped too.
  await until("nap to freeze again", async () => Date.now() - ranAt() > 10_000 && (await frozen()), { timeout: 140_000, every: 3000 });
  write("woken for a visitor who had gone, it froze again");
}, { timeout: 240_000 });
await step("its next visitor wakes it and is answered, not turned away; so are twenty who come at once", async () => {
  const from = Date.now();
  const answers = await together(Array.from({ length: 20 }, (_, i) => () => visit(nap, `/wake/${i}`)));
  equal([...new Set(answers.map((a) => a.status))], [200], "the statuses of twenty visitors at once");
  check(answers.every((a, i) => a.text.includes(`/wake/${i} `)), "a visitor was given another's answer");
  check(Date.now() - from < 10_000 * PATIENCE, `waking took ${Date.now() - from} ms`);
  const list = await deployments("nap");
  equal(list[0].id, live.id, "the deployment that woke");
  await until("nap to be said awake", async () => !/frozen|asleep/i.test((await weft("deployments list nap")).out), { timeout: 60_000 });
}, { guarded: true });
await step("an uptime check of a frozen app whose front page is prerendered is answered with the page, and wakes nothing", async () => {
  const asleep = async () => /frozen|asleep|sleep/i.test((await weft("deployments list dozer")).out);
  await until("dozer to freeze", asleep, { timeout: 140_000, every: 3000 });
  const got = await visit(dozer, "/", { headers: { "user-agent": "Weft-Uptime/1" } });
  equal([got.status, got.text.trim(), got.headers["x-vercel-cache"]], [200, "rendered", "STALE"], "what the check is answered");
  // What an app does is said with the server's next claim, held up to 20 seconds.
  await sleep(25_000);
  check(await asleep(), "the check woke it");
  equal((await visit(dozer, "/")).text.trim(), "rendered", "what a visitor is answered");
  // That page was a kept one, so its wake may still wait behind another app's deploy, past the visit's idle minute. Visitors
  // who go on coming keep the app up until it is said to be.
  await until("the visitor to have woken it", async () => (await visit(dozer, "/")) && !(await asleep()), { timeout: 60_000, every: 1000 });
}, { timeout: 200_000 });
await step("a frozen app whose snapshot its server cannot read wakes for its visitor, and its log says why it starts afresh", async () => {
  const drowsy = await address("drowsy");
  await until("drowsy to freeze again", async () => /frozen|asleep|sleep/i.test((await weft("deployments list drowsy")).out), { timeout: 140_000, every: 3000 });
  const { id } = (await deployments("drowsy"))[0];
  const app = JSON.parse(fs.readFileSync(`${E}/data-a/frozen.json`, "utf8")).find((one) => one.endsWith(`/${id}`));
  check(app, "its server does not have drowsy frozen");
  const web = `${app.replace("/", ".")}.web`;
  // A link that points to itself: there, and no read of it works. It takes the place of the record there is where apps are
  // containers and a snapshot was taken; where they are plain processes there is none.
  const kept = `${E}/data-a/snapshots/${web}.json`;
  fs.mkdirSync(`${E}/data-a/snapshots`, { recursive: true, mode: 0o700 });
  fs.symlinkSync(kept, `${kept}.walk`);
  fs.renameSync(`${kept}.walk`, kept);
  equal((await visit(drowsy, "/afresh")).status, 200, "what the visitor who wakes it is answered");
  const said = `could not read the snapshot of ${web}, so it starts afresh: `;
  await until("its log to say why", async () => (await weft("logs drowsy --lines 200", { code: 0 })).out.includes(said), { timeout: 60_000, every: 2000 });
  check(!fs.lstatSync(kept, { throwIfNoEntry: false }), "the snapshot that could not be read is still there");
}, { timeout: 280_000 });
await step("an app told never to freeze stays up", async () => {
  await weft("projects update nap --freeze-production never", { code: 0 });
  await sleep(75_000);
  const said = (await weft("deployments list nap", { code: 0 })).out;
  check(!/frozen|asleep/i.test(said), "it froze");
  includes((await visit(nap, "/still")).text, "/still");
  write("up a minute and a quarter later");
}, { timeout: 120_000 });
await step("an app that goes over its memory is started again, and its log says how to give it more", async () => {
  // Asked for more, it takes 16 MB forty times a second until it is stopped.
  await repo("hungry", { "server.js": `const kept = [];
require("node:http").createServer((q, r) => {
  if (q.url === "/more") setInterval(() => kept.push(Buffer.alloc(16 << 20, 1)), 25);
  r.end("fed " + q.url);
}).listen(process.env.PORT);`, "package.json": { name: "hungry", scripts: { start: "node server.js" } } });
  await weft("projects create hungry --repo acme/hungry", { code: 0 });
  await weft("projects update hungry --memory-production 256", { code: 0 });
  await deploy("hungry");
  const hungry = await address("hungry");
  await serves(hungry, "/", (a) => a.status === 200);
  equal((await visit(hungry, "/more")).status, 200, "what the visitor it takes memory for is answered");
  const said = "hungry's web process went over its 256 MB of memory and was stopped. It is started again. To give it more: "
    + "`weft projects update hungry --memory-production <MB>`, or Settings on the dashboard, and then deploy.";
  await until("its log to say so", async () => (await weft("logs hungry --lines 200", { code: 0 })).out.includes(said), { timeout: 60_000, every: 2000 });
  await serves(hungry, "/again", (a) => a.status === 200 && a.text === "fed /again");
  await until("the list of deployments to say so too", async () => {
    const { app } = JSON.parse((await weft("deployments list hungry --json", { code: 0 })).out)[0];
    return app?.over_memory?.limit_mb === 256 && app.over_memory.times === 1;
  }, { timeout: 60_000, every: 2000 });
  const listed = (await weft("deployments list hungry", { code: 0 })).out;
  check(/went over its 256 MB of memory (just now|1 minute ago) and was started again\. To give it more: /.test(listed), "the list says nothing of its memory");
  includes(listed, "`weft projects update hungry --memory-production <MB>`, then `weft deploy hungry`", "what the list says to do");
}, { timeout: 280_000 });
await step("a build that production left in a rollback still starts as many processes as production's may once it is started again", async () => {
  // A preview's app may have 256 processes at once, production's 1024.
  const crowd = (version) => `const boot = Date.now();
require("node:http").createServer((q, r) => {
  if (q.url === "/crash") process.exit(1);
  if (q.url !== "/crowd") return r.end("${version} up since " + boot);
  const started = Array.from({ length: 300 }, () => require("node:child_process").spawn("sleep", ["5"]).on("error", () => {}));
  r.end(started.filter((one) => one.pid).length + " of 300 started");
}).listen(process.env.PORT);`;
  const work = await repo("throng", { "server.js": crowd("v1"), "package.json": { name: "throng", scripts: { start: "node server.js" } } });
  await weft("projects create throng --repo acme/throng", { code: 0 });
  await deploy("throng");
  put(work, { "server.js": crowd("v2") });
  await commit(work, "v2");
  await push(work, "throng");
  const newest = await deploy("throng");
  await heard("throng", { id: newest.id });
  await weft("rollback throng", { code: 0 });
  const production = await address("throng");
  await serves(production, "/", (a) => a.text.startsWith("v1"));
  const token = (await weft("--json bypass create throng", { code: 0 })).json().token;
  const headers = { "x-weft-protection-bypass": token };
  const left = hostOf((await deployments("throng")).find((d) => d.id === newest.id).url);
  check(left !== production, "the build that was left is still at production's address");
  const before = (await serves(left, "/", (a) => a.text.startsWith("v2"), { headers })).text;
  await visit(left, "/crash", { headers });
  await serves(left, "/", (a) => a.text.startsWith("v2") && a.text !== before, { headers, timeout: 90_000 });
  equal((await visit(left, "/crowd", { headers })).text, "300 of 300 started", "the processes it asked for");
}, { timeout: 280_000 });
done();
