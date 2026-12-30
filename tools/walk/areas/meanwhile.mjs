// What goes on on a server while it builds something that takes minutes, and what its agent waits for no longer than it
// should: a repository that says nothing, a build it lacks, an app that prints, an agent that stops half way.
// Covers: bins/agent/src/{building,build_logs,missing,minutes,last_words,restarts,crons,app_states,lines,sealed,sending,said}
// Covers: bins/agent/src/{gone_builds,builds_here,shipping}
// Covers: crates/domain/src/{log_line,app_states} crates/contracts/src/app_states crates/ports/src/app_states
// Covers: crates/application/src/{rebuilds,builds} bins/control-plane/src/http/app_states
// Covers: crates/adapters/postgres/src/app_states crates/adapters/{git,process}
import fs from "node:fs";
import http from "node:http";
import { address, area, built, check, commit, CP, deploy, deployments, done, equal, git, heard, hostOf, includes, lacks, PATIENCE, push, put, quietly, repo, run, sleep, step, until, write } from "../lib.mjs";
import { GITHUB, newcomer, server } from "../team.mjs";

area("meanwhile", "What goes on while a server builds, and what is not waited for", { told: true });
// Its server clones through here: what one repository is asked for is never answered.
const [CLONES, QUIET, MUTE] = [4788, 4796, "mw-mute"];
const between = http.createServer((q, r) => {
  if (q.url.includes(MUTE)) return;
  q.pipe(http.request(`${GITHUB}${q.url}`, { method: q.method, headers: q.headers }, (back) => back.pipe(r.writeHead(back.statusCode, back.headers))).on("error", () => r.destroy()));
});
await new Promise((yes) => between.listen(CLONES, "127.0.0.1", yes));

let [bea, box] = [];
const mine = () => ({ token: bea.token, as: "mw-bea" });
const app = (version) => `const secret = (process.env.KEY || "").split("\\n");
require("http").createServer((q, r) => {
  if (q.url === "/crash") { r.end("going\\n"); return setTimeout(() => { console.log("last words of ${version}"); process.exit(3); }, 50); }
  if (q.url === "/api/tick") { console.log("cron ticked"); return r.end("ok"); }
  if (q.url === "/secret") { console.log(secret.join("\\n")); return r.end("said\\n"); }
  if (q.url === "/much") { const line = "x".repeat(999) + "\\n"; for (let i = 0; i < 60; i++) process.stdout.write(line.repeat(1000)); return r.end("said\\n"); }
  r.end("${version}\\n");
}).listen(process.env.PORT);
`;
const files = (version, build = "true", more = {}) => ({ "package.json": { name: "mw", private: true, scripts: { start: "node server.js", build } }, "server.js": app(version), ...more });
/** A project of these files, live in production: its working folder, its address, and its deployment. */
const live = async (name, given, more = "") => {
  const work = await repo(name, given);
  await bea.weft(`projects create ${name} --repo acme/${name} ${more}`.trim(), { code: 0 });
  const one = await deploy(name, [], mine());
  const host = await address(name, mine());
  await until(`${name} to answer`, async () => (await at(host)).status === 200, { timeout: 60_000 });
  return { name, work, host, one };
};
const next = async (project, given) => { put(project.work, given); await commit(project.work, "next"); await push(project.work, project.name); return deploy(project.name, [], mine()); };
const at = (host, path = "/", options = {}) => quietly(() => box.visit(host, path, { timeout: 20_000, ...options }));
const answers = (project, wanted, options = {}) => until(`${project.name} to answer ${wanted}`, async () => (await at(project.host)).text === `${wanted}\n`, { timeout: 60_000, ...options });
const logs = async (name, lines = 400) => (await quietly(() => bea.weft(["logs", name, "--lines", String(lines)], { code: 0, max: 1e8 }))).out;
/** Asks `project`'s production again and again while `fn` runs: every answer that was not a 200. */
async function visited(project, fn) {
  let [stop, missed] = [false, []];
  const visitor = (async () => { while (!stop) { const a = await at(project.host).catch((e) => ({ status: String(e.message) })); if (a.status !== 200) missed.push(`${a.status} ${String(a.text ?? "").slice(0, 80).trim()}`); await sleep(50); } })();
  try { await fn(); } finally { stop = true; await visitor; }
  if (missed.length > 0) console.log(`[meanwhile] ${missed.length} visitors were not answered: ${[...new Set(missed)].join(" | ")}`);
  equal([...new Set(missed)], [], "what visitors were answered beside the app's own");
}
let two, falls, gate, gone, ticks, preview, link, long;
await step("a team with a server that runs six apps, and a preview opened by a link", async () => {
  bea = await newcomer("mw-bea");
  box = await server(bea, { name: "busy", address: "127.0.0.39", env: { WEFT_GIT_BASE: `http://127.0.0.1:${CLONES}` } });
  two = await live("mw-two", files("two v1"));
  two.first = two.one;
  two.one = await next(two, files("two v2"));
  falls = await live("mw-falls", files("falls"));
  gate = await live("mw-gate", files("gate"));
  gone = await live("mw-gone", files("gone"));
  ticks = await live("mw-ticks", files("ticks", "true", { "vercel.json": { crons: [{ path: "/api/tick", schedule: "* * * * *" }] } }));
  await git(two.work, "checkout", "-q", "-b", "idea");
  await push(two.work, two.name, "idea");
  preview = hostOf((await deploy(two.name, ["--branch", "idea"], mine())).url);
  await git(two.work, "checkout", "-q", "main");
  await bea.weft("access allow mw-two share-links", { code: 0 });
  link = (await bea.weft("--json share mw-two --branch idea --days 2", { code: 0 })).json();
  link.jar = await until("the link to let its visitor in", async () => {
    const opened = await at(preview, new URL(link.url).pathname + new URL(link.url).search);
    const jar = [opened.headers["set-cookie"]].flat().filter(Boolean).map((c) => c.split(";")[0]).join("; ");
    return jar && (await at(preview, "/", { headers: { cookie: jar } })).status === 200 && jar;
  });
  await answers(two, "two v2");
}, { timeout: 400_000 });

// All of it is asked for at once, as soon as the build is under way, and each step then says what came of its part.
const soon = 20_000 / PATIENCE + 10_000; // what a wait is given, whatever the machine's patience: seconds, not the build's minutes
const came = {};
const begin = () => {
  const from = (visitor) => at(gate.host, "/", { from: "127.0.0.9", headers: { "x-forwarded-for": visitor, "x-forwarded-proto": "http" } });
  const parts = {
    link: async () => {
      await bea.weft(["share-links", "revoke", "mw-two", link.id ?? link.link?.id], { code: 0 });
      await until("the link to let nobody in", async () => (await at(preview, "/", { headers: { cookie: link.jar } })).status !== 200, { timeout: soon });
    },
    gate: async () => {
      await bea.weft("firewall block mw-gate 198.51.100.66", { code: 0 });
      await until("the address to be refused", async () => (await from("198.51.100.66")).status === 403, { timeout: soon });
      equal((await from("198.51.100.4")).status, 200, "another address");
    },
    back: async () => {
      await bea.weft("rollback mw-two", { code: 0 });
      await answers(two, "two v1", { timeout: soon });
    },
    falls: async () => {
      await at(falls.host, "/crash");
      await until("it to have gone", async () => (await at(falls.host)).status !== 200, { timeout: 5_000, every: 20 }).catch(() => {});
      await answers(falls, "falls", { timeout: soon });
      await until("its last words", async () => (await logs("mw-falls")).includes("last words of falls"), { timeout: soon });
    },
    gone: async () => {
      await bea.weft("projects delete mw-gone", { code: 0 });
      await until("it to answer nobody", async () => (await at(gone.host)).status !== 200, { timeout: soon });
    },
    ticks: async () => {
      const count = async () => (await logs("mw-ticks", 1000)).split("cron ticked").length - 1;
      const before = await count();
      await until("its cron to run twice more", async () => (await count()) >= before + 2, { timeout: 150_000 / PATIENCE, every: 1000 });
    },
    unread: async () => {
      const kept = `${box.data}/crons.json`;
      const calls = async (minute) => (await quietly(() => bea.weft("--json logs mw-ticks --lines 1000", { code: 0, max: 1e8 }))).json().lines.filter((l) => /^GET \/api\/tick answered/.test(l.text) && Math.floor(l.at / 60_000) === minute).length;
      const minute = await until("its cron to be called this minute", async () => { const now = Math.floor(Date.now() / 60_000); return Date.now() % 60_000 < 45_000 && (await calls(now)) === 1 && now; }, { timeout: 90_000 / PATIENCE, every: 500 });
      // A link that points to itself: there, and no read of it works. Put there in one step, as the agent looks each second.
      fs.symlinkSync(kept, `${kept}.walk`);
      fs.renameSync(`${kept}.walk`, kept);
      await until("the server to write it anew", () => fs.lstatSync(kept).isFile(), { timeout: soon, every: 200 });
      await until("the next minute's call", async () => (await calls(minute + 1)) === 1, { timeout: 90_000 / PATIENCE, every: 1000 });
      equal(await calls(minute), 1, "how often the cron was called in the minute its server could not read of");
    },
  };
  for (const [name, fn] of Object.entries(parts)) came[name] = fn().then(() => undefined, (error) => error);
};
const what = async (name, said) => { const error = await came[name]; if (error) throw error; write(said); };
await step("a build that takes minutes is taken by that server", async () => {
  await repo("mw-long", files("long", "for i in $(seq 170); do echo working on $i; sleep 1; done"));
  await bea.weft("projects create mw-long --repo acme/mw-long", { code: 0 });
  long = (await bea.weft("--json deploy mw-long", { code: 0 })).json();
  long = long.deployment ?? long;
  await until("the server to build it", async () => /working on 3$/m.test((await quietly(() => bea.weft(["deployments", "logs", "mw-long", long.id], { max: 1e7 }))).out), { timeout: 60_000 });
  await quietly(async () => begin());
}, { timeout: 100_000 });
await step("meanwhile a share link revoked lets nobody in", () => what("link", "within seconds"), { guarded: true });
await step("meanwhile an address the firewall now blocks is refused", () => what("gate", "within seconds, and another is let in"), { guarded: true });
await step("meanwhile a rollback is what production serves", () => what("back", "within seconds"));
await step("meanwhile an app that crashes is started again, and its last words are in its log", () => what("falls", "within seconds"));
await step("meanwhile a project deleted answers nobody", () => what("gone", "within seconds"), { guarded: true });
await step("meanwhile a cron runs each minute", () => what("ticks", "twice in the build's time"));
await step("meanwhile a server that cannot read which minute its crons ran in last calls none of them twice", () => what("unread", "once in that minute, and once in the next"));
await step("and the build goes on through all of it, to its end", async () => {
  const list = (await quietly(() => bea.weft("--json deployments list mw-long", { code: 0 }))).json();
  equal((list.deployments ?? list)[0].status, "building", "the build, once the last of that was seen");
  await built("mw-long", { id: long.id, ...mine(), timeout: 250_000 });
  await until("mw-long to answer", async () => (await at(await address("mw-long", mine()))).text === "long\n", { timeout: 60_000 });
}, { timeout: 300_000 });

await step("a minute of who came to an app that its server cannot read at first is in the app's log once it can be", async () => {
  const project = (await quietly(() => bea.weft("--json projects get mw-gate", { code: 0 }))).json().id;
  const at = Math.floor(Date.now() / 60_000) * 60_000 - 120_000;
  const minute = `${box.data}/access/${at}.json`;
  const text = "refused mw-walker (GitHub) from 198.51.100.7 at mw-gate: 1 request";
  fs.mkdirSync(`${box.data}/access`, { recursive: true });
  // As the server's router leaves one, but for what it holds: a link that points to itself, which no read of it gets past.
  fs.rmSync(minute, { force: true });
  fs.symlinkSync(minute, minute);
  await until("the server to say that it cannot read it", () => box.said().split("\n").some((l) => l.includes(minute) && l.includes("cannot read a minute of the access log")), { timeout: 60_000 });
  lacks(await logs("mw-gate"), "mw-walker", "the app's log meanwhile");
  check(fs.lstatSync(minute).isSymbolicLink(), "the minute was removed unsent");
  const whole = `${box.data}/access/.${at}.walk`;
  fs.writeFileSync(whole, JSON.stringify([{ project, revision: gate.one.id, process: "access", at, text }]));
  fs.renameSync(whole, minute);
  await until("the app's log to have it", async () => (await logs("mw-gate")).includes(text), { timeout: 60_000 });
  await until("the server to let go of it", () => !fs.existsSync(minute), { timeout: 60_000 });
}, { guarded: true });

await step("what its server cannot do for as long as it is wrong is in the server's own log once, not at every look, and is still tried at each", async () => {
  const project = (await quietly(() => bea.weft("--json projects get mw-gate", { code: 0 }))).json().id;
  const [kept, message] = [`${box.data}/logs/${project}`, "a project's whole log on this server lacks lines"];
  const times = () => box.said().split("\n").filter((l) => l.includes(message)).length;
  const before = times();
  // A file where the folder of the project's whole log was: no line can be kept there.
  fs.renameSync(kept, `${box.data}/whole.walk`);
  fs.writeFileSync(kept, "no folder");
  try {
    // As the server's router leaves them: each is sent in a turn of its own, which cannot keep it.
    for (let n = 1; n <= 5; n += 1) {
      const at = Math.floor(Date.now() / 60_000) * 60_000 - (n + 2) * 60_000;
      const minute = `${box.data}/access/${at}.json`;
      fs.writeFileSync(`${box.data}/access/.${at}.walk`, JSON.stringify([{ project, revision: gate.one.id, process: "access", at, text: `mw-lasting ${n}` }]));
      fs.renameSync(`${box.data}/access/.${at}.walk`, minute);
      await until("the server to have sent it", () => !fs.existsSync(minute), { timeout: 60_000 });
    }
  } finally {
    fs.rmSync(kept);
    fs.renameSync(`${box.data}/whole.walk`, kept);
  }
  equal(times() - before, 1, "times the server said that it cannot keep them");
  await until("the app's log to have all five", async () => { const all = await logs("mw-gate"); return [1, 2, 3, 4, 5].every((n) => all.includes(`mw-lasting ${n}`)); }, { timeout: 60_000 });
}, { guarded: true });

await step("weft run on an app whose settings its server cannot read runs nothing and says which file, and runs once it can be read", async () => {
  const project = (await quietly(() => bea.weft("--json projects get mw-gate", { code: 0 }))).json().id;
  const kept = `${box.data}/builds/${project}/${gate.one.id}.deploy.json`;
  // There, and no read of it works. Each is put there in one step, as the agent looks all the time.
  fs.linkSync(kept, `${box.data}/settings.walk`);
  fs.symlinkSync("/proc/self/mem", `${kept}.walk`);
  fs.renameSync(`${kept}.walk`, kept);
  try {
    const refused = await bea.weft(["run", "mw-gate", "echo it ran"], { timeout: 60_000 });
    check(refused.code !== 0, "a command ran on a build whose settings cannot be read");
    includes(refused.all, `${gate.one.id}.deploy.json`, "why it did not run");
    lacks(refused.all, "it ran\n", "what it printed");
  } finally { fs.renameSync(`${box.data}/settings.walk`, kept); }
  includes((await bea.weft(["run", "mw-gate", "echo it ran"], { code: 0, timeout: 60_000 })).all, "it ran", "what it printed once they can be read");
  await answers(gate, "gate");
}, { guarded: true });

/** Takes a deployment's build off the server's disk, as when it was removed to make room. */
const remove = (one) => {
  const folder = fs.readdirSync(`${box.data}/builds`).map((p) => `${box.data}/builds/${p}`).find((p) => fs.readdirSync(p).some((f) => f.startsWith(one.id)));
  check(folder, `no build of ${one.id} on the server`);
  for (const name of fs.readdirSync(folder).filter((f) => f.startsWith(one.id))) fs.rmSync(`${folder}/${name}`, { recursive: true, force: true });
};
await step("a rollback to a deployment whose build the server no longer has costs no visitor an answer, and takes effect once it is built again", async () => {
  const three = await next(two, files("two v3", "sleep 8"));
  // Rolled back, production waits for a promote before what is deployed next goes live by itself again.
  await heard("mw-two", { id: three.id, ...mine() });
  await bea.weft(["promote", "mw-two", three.id]);
  const four = await next(two, files("two v4"));
  await answers(two, "two v4");
  await heard("mw-two", mine());
  remove(three);
  await visited(two, async () => {
    await bea.weft("rollback mw-two", { code: 0 });
    await until("its server to say that it has no build of it", async () => (await logs("mw-two")).includes(`this server has no build of ${three.id}`), { timeout: 60_000 });
    equal((await at(two.host)).text, "two v4\n", "what is served while it is built again");
    await answers(two, "two v3", { timeout: 90_000 });
  });
  includes(await logs("mw-two"), new RegExp(`this server has no build of ${three.id}: it serves ${four.id}`), "the project's log");
  write("the log says what was served meanwhile");
}, { timeout: 250_000 });
await step("and while it cannot be built again, visitors go on getting the deployment rolled back from", async () => {
  const five = await next(two, files("two v5"));
  await heard("mw-two", { id: five.id, ...mine() });
  await bea.weft(["promote", "mw-two", five.id]);
  const six = await next(two, files("two v6"));
  await answers(two, "two v6");
  await heard("mw-two", mine());
  remove(five);
  const bare = `${two.work}/../../git/acme/mw-two.git`;
  fs.renameSync(bare, `${bare}.away`);
  try {
    await visited(two, async () => {
      await bea.weft("rollback mw-two", { code: 0 });
      await sleep(20_000);
      equal((await at(two.host)).text, "two v6\n", "what is served while it cannot be built");
    });
  } finally {
    fs.renameSync(`${bare}.away`, bare);
    await bea.weft(["promote", "mw-two", six.id], { code: 0 });
  }
  await answers(two, "two v6");
}, { timeout: 200_000 });

await step("every line of a secret is taken out of what a build and an app print", async () => {
  const key = ["-----BEGIN WALK KEY-----", "bGluZSBvbmUgb2YgYSBrZXk", "bGluZSB0d28gb2YgYSBrZXk", "-----END WALK KEY-----"];
  await quietly(() => bea.weft(["env", "set", "mw-falls", "KEY", key.join("\n")], { code: 0 }));
  const one = await next(falls, files("falls v2", "node -e 'console.log(process.env.KEY)'"));
  await answers(falls, "falls v2");
  await at(falls.host, "/secret");
  await at(falls.host, "/crash");
  const said = await until("what the app printed", async () => { const all = await logs("mw-falls"); return all.includes("last words of falls v2") && all; }, { timeout: 60_000 });
  const making = (await quietly(() => bea.weft(["deployments", "logs", "mw-falls", one.id, "--lines", "1000"], { code: 0, max: 1e7 }))).out;
  // A key's first and last line say what it is, not what is in it: they are left to be read.
  for (const line of key.slice(1, 3)) { lacks(making, line, "the build's log"); lacks(said, line, "the app's log"); }
}, { timeout: 200_000, guarded: true });
await step("what an app prints is let go of once it is sent, and all of it once the app is stopped", async () => {
  const kept = () => fs.readdirSync(`${box.data}/containers`).filter((f) => f.endsWith(".log")).map((f) => ({ f, on: fs.statSync(`${box.data}/containers/${f}`).blocks * 512 }));
  await at(gate.host, "/much", { timeout: 90_000 });
  const project = (await quietly(() => bea.weft("--json projects get mw-gate", { code: 0 }))).json().id;
  await until("it to be let go of", async () => kept().filter((one) => one.f.startsWith(project)).reduce((sum, one) => sum + one.on, 0) < 5e6, { timeout: 60_000, every: 1000 });
  await bea.weft("projects delete mw-gate", { code: 0 });
  await until("the rest to go with the app", async () => kept().every((one) => !one.f.startsWith(project)), { timeout: 30_000 });
  write("sixty megabytes printed, less than five on the disk soon after, and nothing once the project is deleted");
}, { timeout: 250_000 });

for (const [signal, words] of [["SIGTERM", "asked to stop"], ["SIGKILL", "stopped at once"]]) {
  await step(`an agent ${words} in the middle of a build and started again ends it, and no visitor of the server's is refused`, async () => {
    const version = `two ${signal}`;
    put(two.work, files(version, "sleep 12"));
    await commit(two.work, version);
    await push(two.work, "mw-two");
    await visited(two, async () => {
      const one = (await bea.weft("--json deploy mw-two", { code: 0 })).json();
      const id = (one.deployment ?? one).id;
      await until("the server to take it", async () => box.said().includes(`${id}}: taken`), { timeout: 60_000 });
      await sleep(3_000);
      await box.stop(["running"], signal);
      await box.starts();
      await built("mw-two", { id, ...mine(), timeout: 120_000 });
      await answers(two, version);
    });
  }, { timeout: 250_000 });
}
await step("a removed preview's build leaves the server once its agent asks, while production answers and keeps its own", async () => {
  const builds = () => fs.readdirSync(`${box.data}/builds`).flatMap((p) => fs.readdirSync(`${box.data}/builds/${p}`));
  const has = (id) => builds().some((f) => f.startsWith(id));
  const production = (await deployments("mw-two", mine())).find((d) => d.production)?.id;
  await git(two.work, "checkout", "-q", "-b", "leaves");
  await push(two.work, two.name, "leaves");
  const one = await deploy(two.name, ["--branch", "leaves"], mine());
  await git(two.work, "checkout", "-q", "main");
  check(has(one.id), "the preview's build was never on the server");
  await bea.weft("previews remove mw-two leaves", { code: 0 });
  await until("its address to answer nobody", async () => (await at(hostOf(one.url))).status === 404, { timeout: 60_000 });
  // Its process ends a little after its address, and keeps the build until then.
  const runs = async () => (await quietly(() => run("runc", ["--root", `${box.data}/containers/state`, "list", "-q"]))).out;
  await until("its process to end", async () => { const now = await runs(); return now.includes(production) && !now.includes(one.id); }, { timeout: 90_000 });
  // Its agent asks every ten minutes, and as it starts.
  await visited(two, async () => {
    await box.stop(["running"]);
    await box.starts();
    await until("its build to leave", async () => !has(one.id), { timeout: 60_000 });
  });
  check(has(production), "production's own build left with it");
}, { timeout: 250_000 });
await step("the build log of a preview removed before it was built says that nothing was built, and why", async () => {
  await git(two.work, "checkout", "-q", "-b", "unbuilt");
  await push(two.work, two.name, "unbuilt");
  await git(two.work, "checkout", "-q", "main");
  // Its server's agent is stopped, so the build waits until the preview is gone.
  await box.stop(["running"]);
  const made = (await bea.weft("--json deploy mw-two --branch unbuilt", { code: 0 })).json();
  const id = (made.deployment ?? made).id;
  await bea.weft("previews remove mw-two unbuilt", { code: 0 });
  await box.starts();
  await built("mw-two", { id, status: "skipped", ...mine() });
  const log = (await bea.weft(["deployments", "logs", "mw-two", id], { code: 0 })).out;
  equal(log.trimEnd().replace(/^[\d:]+ +/, ""), "Nothing was built: its preview was removed before it was built", "its build log");
}, { timeout: 200_000 });
await step("a repository that answers nothing fails its deploy in a few minutes, saying so, and the deploy after it goes ahead", async () => {
  await repo(MUTE, files("mute"));
  await bea.weft(`projects create ${MUTE} --repo acme/${MUTE}`, { code: 0 });
  const mute = (await bea.weft(`--json deploy ${MUTE}`, { code: 0 })).json();
  await until("the server to ask for it", async () => box.said().includes(`${(mute.deployment ?? mute).id}}: taken`), { timeout: 60_000 });
  put(two.work, files("two at last"));
  await commit(two.work, "at last");
  await push(two.work, "mw-two");
  await bea.weft("deploy mw-two", { code: 0 });
  const one = await built(MUTE, { id: (mute.deployment ?? mute).id, status: "failed", ...mine(), timeout: 200_000 });
  write(`why it failed: ${one.error}`);
  await answers(two, "two at last", { timeout: 90_000 });
}, { timeout: 350_000 });
await step("a deploy right after another is served while nothing the server says of its apps is answered", async () => {
  let kept = 0;
  const quiet = http.createServer((q, r) => {
    if (/^\/v1\/agent\/(metrics|disk|apps)$/.test(q.url)) return void kept++;
    q.pipe(http.request(`${CP}${q.url}`, { method: q.method, headers: q.headers }, (back) => back.pipe(r.writeHead(back.statusCode, back.headers))).on("error", () => r.destroy()));
  });
  await new Promise((yes) => quiet.listen(QUIET, "127.0.0.1", yes));
  await box.stop(["running"]);
  box.env = { ...box.env, WEFT_CONTROL_PLANE: `http://127.0.0.1:${QUIET}` };
  await box.starts();
  try {
    // Each call is given up on after fifty seconds: a server that waited for one would not be there for the second deploy.
    for (const version of ["two in a row", "two right after"]) {
      await next(two, files(version));
      await answers(two, version, { timeout: 40_000 });
    }
    check(kept > 0, "it said nothing of its apps");
  } finally {
    quiet.close();
    quiet.closeAllConnections();
  }
}, { timeout: 200_000 });
await box?.stop();
between.close();
between.closeAllConnections();
done();
