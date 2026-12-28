// Production and the preview it was promoted from, built again as production's: two apps, each moved off a server by
// itself, in either order, with visitors of production coming all the while and its process killed in the middle.
// Covers: crates/application/src/{moving,moves_led,autoscale_moves,autoscale_spreads,autoscale_evens,autoscale_stays}
// Covers: crates/application/src/{lingering,unrouted_moves,spreads_served}
// Covers: bins/control-plane/src/http/{drain,routing_moves,routing_calls,routing_spreads}
// Covers: crates/domain/src/{moves,moves_led,spreads,autoscale_spread,autoscale_stays} crates/ports/src/{moves,spreads}
// Covers: crates/adapters/postgres/src/{moves,spreads} bins/agent/src/{moved,moves,moving,spreads}
// Covers: bins/router/src/{moving,handover,hop,hopped,spread_on,crossing} bins/control-plane/src/moving
// Covers: crates/contracts/src/{agent_moves,agent_spreads,moves} tools/e2e/spread.sh web/dashboard/src/drain-server
import fs from "node:fs";
import { address, area, built, check, commit, CP, deploy, done, equal, git, heard, includes, lacks, push, put, quietly, repo, run, SCRATCH, sleep, step, TREE, until, write } from "../lib.mjs";
import { installKey, newcomer, server } from "../team.mjs";

area("drains", "A server drained, with production on a promoted preview", { told: true });
const app = (version) => `require("http").createServer((q, r) => r.end("${version}\\n")).listen(process.env.PORT);\n`;
const pkg = { name: "dr", private: true, scripts: { start: "node server.js" } };
/** A build longer than the ten seconds a killed process has to be back in (`moves`): until it ends, only that process answers. */
const slow = { "package.json": { ...pkg, scripts: { ...pkg.scripts, build: "sleep 15" } } };
const psql = (sql) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", sql], { code: 0 })).then((ran) => ran.out.trim());

/** A team with one server whose `project` runs, as production, what was its preview (`more` its files); and a second server, empty. */
async function promoted(login, project, [here, there], more = {}) {
  const who = await newcomer(login);
  const mine = { token: who.token, as: login };
  const from = await server(who, { ...here, cgroups: true });
  const work = await repo(project, { "package.json": pkg, "server.js": app("one") });
  await git(work, "checkout", "-q", "-b", "idea");
  put(work, { "server.js": app("two"), ...more });
  await commit(work, "idea");
  await push(work, project, "idea");
  await who.weft(`projects create ${project} --repo acme/${project}`, { code: 0 });
  await deploy(project, [], mine);
  const preview = await deploy(project, ["--branch", "idea"], mine);
  await heard(project, { id: preview.id, ...mine });
  await who.weft(["promote", project, preview.id], { code: 0 });
  // Production's own build of it, under production's variables: the newest deployment, and another revision.
  const own = await built(project, mine);
  check(own.id !== preview.id, "production runs the preview's own build");
  // Asked at the server its name led to at first: once it has moved, it is sent on from there.
  const host = await address(project, mine);
  const ask = async (wait = 20_000) => quietly(async () => from.visit(host, "/", { timeout: wait }).catch((e) => ({ status: String(e.message) })));
  await until("production to answer two", async () => (await ask()).text === "two\n", { timeout: 90_000 });
  return { who, project, from, ask, preview: preview.id, revision: own.id, to: await server(who, { ...there, cgroups: true }) };
}
/** Moves off `from` until `moved` of its apps are the other's, as `begin` starts it: every visitor of production's is
 * answered, and its process, killed as the other server makes the first app ready, is started again: it is the one that answers until then. */
async function moves({ who, from, to, ask, revision }, moved, begin) {
  let [stop, sent, killed, longest] = [false, 0, false, 0];
  const missed = [];
  const visitors = (async () => { while (!stop) { sent += 1; const [at, a] = [Date.now(), await ask(40_000)]; longest = Math.max(longest, Date.now() - at); if (a.status !== 200) missed.push([Date.now(), `${a.status} ${String(a.text ?? "").slice(0, 80).trim()}`]); await sleep(100); } })();
  // Killed between two visitors' answers it would cut one off, as any crash does: what counts here is what follows.
  const crash = (async () => {
    while (!stop && !killed) {
      const table = fs.existsSync(`${to.data}/routes.json`) ? fs.readFileSync(`${to.data}/routes.json`, "utf8") : "";
      if (/"part": ?"arriving"/.test(table)) {
        const state = `${from.data}/containers/state`;
        const [web] = (await quietly(() => run("runc", ["--root", state, "list", "-q"]))).out.split("\n").filter((id) => id.includes(revision));
        // From before the kill is asked for: a visitor may be cut off by it before `runc kill` has ended.
        const at = Date.now();
        if (web) { await quietly(() => run("runc", ["--root", state, "kill", web, "KILL"])); killed = at; }
      }
      await sleep(20);
    }
  })();
  await begin();
  let left = [];
  const under = async () => (await quietly(() => who.weft("servers list", { code: 0 }))).out.split("\n").filter((l) => l.includes("moving ")).map((l) => l.trim());
  // Its names are looked up for ten minutes more; what counts is that the server that takes each has it.
  const handed = await quietly(() => until("the apps to be handed over", async () => { left = [...new Set(await under())]; return left.length === moved && left.every((l) => l.includes("forwards its requests")); }, { timeout: 90_000, every: 1000 }).catch(() => false));
  stop = true;
  await Promise.all([visitors, crash]);
  console.log(`[drains] ${sent} visitors, one after another: the longest wait for an answer was ${(longest / 1000).toFixed(1)} s`);
  const late = missed.filter(([at]) => !killed || at < killed || at > killed + 10_000);
  if (missed.length > 0) console.log(`[drains] ${missed.length} of ${sent} visitors were not answered, over ${((missed.at(-1)[0] - missed[0][0]) / 1000).toFixed(0)} s: ${[...new Set(missed.map((m) => m[1]))].join(" | ")}`);
  check(handed, `after a minute and a half: ${left.join(" | ") || "nothing moves"}; ${missed.length > 0 ? "visitors of production's are not answered" : "production answers"}`);
  equal(late.length, 0, "visitors of production's not answered, but for one its process was killed under");
  check(killed, "production's process was never killed: no app was seen on its way");
  return to;
}
let [gus, hal] = [];

await step("production runs what a preview was, both on a team's one server, and another server joins", async () => {
  gus = await promoted("dr-gus", "dr-app", [{ name: "w", address: "127.0.0.23" }, { name: "x", address: "127.0.0.24" }]);
});
await step("the first is drained, its previews first: each app is handed over, and every visitor of production's is answered", async () => {
  await moves(gus, 2, () => gus.who.weft(["servers", "drain", gus.from.id], { code: 0 }));
  equal((await gus.ask()).text, "two\n", "production, from its new server");
  write("production and previews are handed over; both of its servers answer");
}, { timeout: 400_000 });
await gus?.from.stop();
await gus?.to.stop();

await step("production leaves by itself, as the autoscaler moves an app off a busy server, and its previews stay", async () => {
  hal = await promoted("dr-hal", "dr-bap", [{ name: "y", address: "127.0.0.25" }, { name: "z", address: "127.0.0.26" }], slow);
  const [team, project, memory] = (await psql("SELECT p.team, p.id, l.memory_mb FROM projects p JOIN placements l ON l.project = p.id WHERE p.name = 'dr-bap' AND l.environment = 'production'")).split("|");
  // Booked as it books one: no server here is busy enough for it to.
  await moves(hal, 1, () => psql(`INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at) SELECT 'mov_walkdr' || floor(random() * 1e6)::int, '${team}', '${project}', 'production', '${hal.from.id}', '${hal.to.id}', ${memory}, 'booked', 'autoscaler', now, now FROM (SELECT (extract(epoch FROM now()) * 1000)::bigint AS now) t`));
  equal((await hal.ask()).text, "two\n", "production, from its new server");
  const runs = async (at, revision) => (await quietly(() => run("runc", ["--root", `${at.data}/containers/state`, "list", "-q"]))).out.split("\n").filter((id) => id.includes(revision)).length;
  equal([await runs(hal.from, hal.preview), await runs(hal.to, hal.preview)], [1, 0], "the processes of its preview, on the first server and on the second");
  equal([await runs(hal.from, hal.revision), await runs(hal.to, hal.revision)], [0, 1], "the processes of production's build, on the first server and on the second");
  write("production is handed over, and its previews run on where they were");
}, { timeout: 400_000 });

await step("a person drains a server the autoscaler drains: the drain is theirs, and moves production that a domain keeps from the autoscaler", async () => {
  await hal.who.weft(["domains", "add", "dr-bap", "dr-bap.example"], { code: 0 });
  // As the autoscaler begins to empty it: no server here is idle enough for it to. Its app's last move still forwards, so
  // the moves' turns leave the drain alone until the person has it: they would give it up at the first, for the domain.
  equal(await psql(`UPDATE servers SET standing = 'draining', drained_by = 'autoscaler' WHERE id = '${hal.to.id}' AND EXISTS (SELECT 1 FROM moves WHERE to_server = '${hal.to.id}' AND phase = 'started') RETURNING drained_by`), "autoscaler", "whose drain it is at first");
  includes((await hal.who.weft(["servers", "drain", hal.to.id], { code: 0 })).out, `${hal.to.id} is draining`, "what the person is told");
  equal(await psql(`SELECT standing, drained_by FROM servers WHERE id = '${hal.to.id}'`), "draining|drain", "whose drain it is once the person asked");
  // That move is over, as after ten minutes: an app is in one move at a time.
  await psql(`UPDATE moves SET phase = 'done' WHERE from_server = '${hal.from.id}'`);
  const home = () => psql("SELECT l.server FROM placements l JOIN projects p ON p.id = l.project WHERE p.name = 'dr-bap' AND l.environment = 'production'");
  // The next turn, within half a minute, books it.
  await quietly(() => until("production to leave the server", async () => (await home()) === hal.from.id, { timeout: 120_000, every: 1000 }));
  equal((await hal.ask()).text, "two\n", "production, from its new server");
  equal(await psql(`SELECT standing, drained_by FROM servers WHERE id = '${hal.to.id}'`), "draining|drain", "the server it left, and whose drain it is");
  equal(await psql(`SELECT count(*) FROM activity WHERE what LIKE 'stopped draining ${hal.to.id}%'`), "0", "how often its drain was given up");
  write("production is handed over, and the server stays drained");
}, { timeout: 240_000 });
await hal?.from.stop();
await hal?.to.stop();
await step("a day after a move began, its visitors go to a server without a certificate only once the activity log can say so", async () => {
  // Their agents are stopped, and spoken for here: no server here has a certificate for a name nobody owns. A server's key
  // is taken only on a call signed with its agent's key pair (decision 0181), so each is installed anew, with a pair of its own.
  const as = (at) => `${SCRATCH}/as-${at.name}`;
  for (const at of [hal.to, hal.from]) {
    const { key } = await installKey(hal.who, at.id);
    fs.mkdirSync(as(at), { recursive: true, mode: 0o700 });
    fs.writeFileSync(`${as(at)}/key`, key, { mode: 0o600 });
  }
  const says = async (at, path, body) => {
    fs.writeFileSync(`${as(at)}/body`, JSON.stringify({ server: at.id, ...body }));
    const { out, all } = await quietly(() => run("node", [`${TREE}/tools/e2e/as-server.mjs`, as(at), "POST", `/v1/agent/${path}`, `${as(at)}/body`], { env: { WEFT_API_URL: CP } }));
    check(out.startsWith("200\n"), `${path}, as ${at.id}: ${all}`);
  };
  const host = "dr-bap.example";
  const speak = () => Promise.all([[hal.to, { state: "active", not_after: Date.now() + 9e9 }], [hal.from, { state: "refused", failures: 3, detail: "too many orders" }]].map(async ([at, tls]) => {
    await says(at, "apps", { apps: [], tls: [{ host, ...tls }] });
    await says(at, "claim", { version: "0.1.0" });
  }));
  const led = () => psql(`SELECT led_at IS NOT NULL FROM moves WHERE from_server = '${hal.to.id}'`);
  const told = () => psql(`SELECT count(*) FROM activity WHERE what LIKE '%no certificate for ${host} a day after%'`);
  // The log takes no such entry, and counts how often it was asked to: a sequence keeps its count when the rest is undone.
  await psql(`CREATE SEQUENCE walk_untold; CREATE FUNCTION walk_untold() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_untold'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_untold BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.what LIKE '%no certificate for ${host}%') EXECUTE FUNCTION walk_untold()`);
  try {
    await speak();
    equal(await psql(`WITH led AS (UPDATE moves SET booked_at = booked_at - 86400000, led_at = NULL WHERE from_server = '${hal.to.id}' AND phase IN ('switched', 'started') RETURNING 1) SELECT count(*) FROM led`), "1", "the moves booked a day ago");
    await until("the log to refuse the entry", async () => { await speak(); return (await psql("SELECT is_called FROM walk_untold")) === "t"; }, { timeout: 90_000, every: 1000 });
    equal([await led(), await told()], ["f", "0"], "whether its visitors were led with nothing said of it, and how often it was said");
  } finally {
    await psql("DROP TRIGGER walk_untold ON activity; DROP FUNCTION walk_untold(); DROP SEQUENCE walk_untold");
  }
  await until("its visitors to be led", async () => { await speak(); return (await led()) === "t"; }, { timeout: 90_000, every: 1000 });
  equal(await told(), "1", "how often the log says it");
  const { out } = await hal.who.weft("activity", { code: 0 });
  includes(out, `dr-bap's visitors go to ${hal.from.id}, which has no certificate for ${host} a day after its move began`, "the activity log");
  includes(out, "too many orders", "why");
}, { timeout: 240_000 });
let ivy;
await step("a server whose previews no other takes is not drained in part: it says why, and production answers all along", async () => {
  ivy = await promoted("dr-ivy", "dr-cap", [{ name: "drp", address: "127.0.0.44" }, { name: "drq", address: "127.0.0.45" }]);
  await ivy.who.weft(["servers", "label", ivy.to.id, "prod"], { code: 0 });
  const refused = await ivy.who.weft(["servers", "drain", ivy.from.id], { code: 6 });
  includes(refused.all, "no server has the label `preview`", "why it is not drained");
  // Two of the moves' looks, half a minute apart.
  const [ends, answers] = [Date.now() + 65_000, {}];
  while (Date.now() < ends) { const { status } = await ivy.ask(); answers[status] = (answers[status] ?? 0) + 1; await sleep(100); }
  equal(Object.keys(answers), ["200"], "what visitors of production's were answered");
  lacks((await ivy.who.weft("servers list", { code: 0 })).out, "moving ", "the servers");
});
await step("a move that never got its app across is called off only once the activity log can say so, and only then does its server take apps again", async () => {
  await ivy.who.weft(["servers", "label", ivy.to.id, "prod,preview"], { code: 0 });
  await ivy.to.stop();
  // It goes on calling in, as far as the control plane can tell, and never builds what is to move onto it.
  const calls = () => psql(`UPDATE servers SET last_seen = (extract(epoch FROM now()) * 1000)::bigint WHERE id = '${ivy.to.id}'`);
  const stands = () => psql(`SELECT s.standing, m.phase FROM servers s JOIN moves m ON m.from_server = s.id WHERE s.id = '${ivy.from.id}'`);
  const told = () => psql("SELECT count(*) FROM activity WHERE what LIKE 'stopped moving dr-cap%'");
  await psql(`CREATE SEQUENCE walk_unended; CREATE FUNCTION walk_unended() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_unended'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_unended BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.what LIKE 'stopped moving dr-cap%') EXECUTE FUNCTION walk_unended()`);
  try {
    await calls();
    await ivy.who.weft(["servers", "drain", ivy.from.id], { code: 0 });
    equal(await stands(), "draining|booked", "the server, and the move off it");
    await psql(`UPDATE moves SET booked_at = booked_at - 2760000 WHERE from_server = '${ivy.from.id}'`);
    await until("the log to refuse the entry", async () => { await calls(); return (await psql("SELECT is_called FROM walk_unended")) === "t"; }, { timeout: 90_000, every: 1000 });
    equal([await stands(), await told()], ["draining|booked", "0"], "the server and the move with nothing said of them, and how often it was said");
  } finally {
    await psql("DROP TRIGGER walk_unended ON activity; DROP FUNCTION walk_unended(); DROP SEQUENCE walk_unended");
  }
  await until("the move to be called off", async () => { await calls(); return (await stands()) !== "draining|booked"; }, { timeout: 90_000, every: 1000 });
  equal([await stands(), await told()], ["active|cancelled", "1"], "the server and the move once it was said, and how often the log says it");
  const { out } = await ivy.who.weft("activity", { code: 0 });
  includes(out, `it did not switch within 45 minutes of its booking; ${ivy.from.id} takes apps again`, "why, in the activity log");
  equal((await ivy.ask()).text, "two\n", "production, from the server it stayed on");
}, { timeout: 240_000 });
await step("an app leaves a drained server only once the activity log can say so", async () => {
  // As in the step before: it calls in, and never builds what is to move onto it.
  const drains = async (code) => {
    await psql(`UPDATE servers SET last_seen = (extract(epoch FROM now()) * 1000)::bigint WHERE id = '${ivy.to.id}'`);
    return ivy.who.weft(["servers", "drain", ivy.from.id], { code });
  };
  const booked = () => psql(`SELECT count(*) FROM moves WHERE from_server = '${ivy.from.id}' AND phase = 'booked'`);
  const told = async () => Number(await psql("SELECT count(*) FROM activity WHERE what LIKE 'moving dr-cap%'"));
  const before = await told();
  await psql(`CREATE FUNCTION walk_unbooked() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_unbooked BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.what LIKE 'moving dr-cap%') EXECUTE FUNCTION walk_unbooked()`);
  try {
    await drains(7);
    equal([await booked(), await told()], ["0", before], "the moves booked with nothing said of them, and how often one was said");
  } finally {
    await psql("DROP TRIGGER walk_unbooked ON activity; DROP FUNCTION walk_unbooked()");
  }
  await drains(0);
  equal([await booked(), await told()], ["1", before + 1], "the moves booked once it can be said, and how often one was said");
  includes((await ivy.who.weft("activity", { code: 0 })).out, `from ${ivy.from.id} to ${ivy.to.id}`, "the activity log");
});
await ivy?.from.stop();
await ivy?.to.stop();
done();
