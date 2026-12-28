// A server that fails: its apps start on the team's other server, the team is mailed, and once it is back mailed too;
// and a server taken out of the team. On a team of its own, beside every other area, since the mails take minutes.
// Covers: crates/*/src/{alerts,failover,offline} crates/application/src/connection_alerts
// Covers: crates/domain/src/{alert_confirmations,alert_fatigue,alert_settings} crates/contracts/src/catalog_alerts
// Covers: crates/ports/src/mailer bins/control-plane/src/http/{alerts,failure,failure_servers}
// Covers: bins/control-plane/src/{alerts,failover,offline,mail_settings}
// Covers: crates/adapters/postgres/src/{alerts,alert_confirmations} bins/cli/src/alerts
// Covers: web/dashboard/src/{alerts,alert-settings} web/sdk/src/alert-types crates/adapters/smtp tools/e2e/smtp.mjs
import { address as addressOf, area, ask, check, CP, deploy, done, equal, quietly, repo, run, step, until, write } from "../lib.mjs";
import { confirm, mail } from "../mail.mjs";
import { newcomer, server } from "../team.mjs";

area("failures", "A server that fails, and one that is removed", { told: true });
let [rut, h, i, host] = [];
const one = async (id) => {
  const got = (await quietly(() => rut.weft("--json servers list", { code: 0 }))).json();
  return (got.servers ?? got).find((s) => s.id === id);
};
const psql = (sql) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", sql], { code: 0 })).then((ran) => ran.out.trim());
const address = "ops@walk.example";
await step("alerts go to an address once it confirms, from the link mailed to it, and settings say when", async () => {
  rut = await newcomer("fa-rut");
  await rut.weft(["alerts", "add", address], { code: 0 });
  await rut.weft("alerts", { code: 0 });
  await confirm(address);
  await rut.weft("alerts", { code: 0 });
  const made = await ask(`${CP}/alerts/confirm`, { method: "POST", body: "token=made-up", headers: { "content-type": "application/x-www-form-urlencoded" } });
  check(made.status >= 400, "a made-up token confirmed something");
  await rut.weft("alerts settings", { code: 0 });
  await rut.weft(["alerts", "add", "not an address"], { code: 3 });
}, { guarded: true });
await step("a server that fails is mailed about, its app starts on the team's other server, and its return is mailed too", async () => {
  await repo("hold", {
    "package.json": { name: "hold", private: true, scripts: { start: "node server.js" } },
    "server.js": `require("http").createServer((req, res) => res.end("hold v1\\n")).listen(process.env.PORT);\n`,
  });
  h = await server(rut, { name: "h", address: "127.0.0.7" });
  await rut.weft("projects create hold --repo acme/hold", { code: 0 });
  await deploy("hold", [], { token: rut.token, as: "fa-rut" });
  host = await addressOf("hold", { token: rut.token });
  await until("hold to answer on its server", async () => (await h.visit(host)).status === 200);
  i = await server(rut, { name: "i", address: "127.0.0.8" });
  // A move of the app that only a later release can read, as going back a release leaves behind: it holds the app on no
  // dead server, and all the room it holds is the app's again (`end_unread`).
  await psql(`INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at) SELECT 'mov_later', p.team, p.id, l.environment, l.server, '${i.id}', l.memory_mb, 'booked', 'tidying', 1, 1 FROM placements l JOIN projects p ON p.id = l.project WHERE p.name = 'hold' AND l.environment = 'production'`);
  // Beside it a spread of the app on the server it is to start on, and a move onto the one that fails, of an app that is
  // elsewhere: the first held the app where it was, and the second would keep the failed server from being removed below.
  await psql(`INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) SELECT team, id, '${i.id}', 1, 'warming', 1 FROM projects WHERE name = 'hold'`);
  await psql(`INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at) SELECT 'mov_onto', team, 'prj_elsewhere', 'production', '${i.id}', '${h.id}', 1, 'booked', 'tidying', 1, 1 FROM projects WHERE name = 'hold'`);
  // And one that had started its app off the server that fails, onto the other: it would keep the failed one too.
  await psql(`INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at) SELECT 'mov_off', team, 'prj_moved', 'production', '${h.id}', '${i.id}', 1, 'started', 'tidying', 1, 1 FROM projects WHERE name = 'hold'`);
  // At first the log takes no entry of the app's new start, and counts how often it was asked to: a sequence keeps its
  // count when the rest is undone. Until it can be told, the app is not started elsewhere.
  await psql(`CREATE SEQUENCE walk_unsaid; CREATE FUNCTION walk_unsaid() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_unsaid'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_unsaid BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.what LIKE 'started hold%s production again on %') EXECUTE FUNCTION walk_unsaid()`);
  try {
    // Its agent, its router and its apps go at once, as when the machine does.
    await h.die();
    await until("the log to refuse the entry", async () => (await psql("SELECT is_called FROM walk_unsaid")) === "t", { timeout: 90_000, every: 1000 });
    equal(await psql("SELECT l.server FROM placements l JOIN projects p ON p.id = l.project WHERE p.name = 'hold' AND l.environment = 'production'"), h.id, "where hold is while nobody can be told that it moved");
  } finally {
    await psql("DROP TRIGGER walk_unsaid ON activity; DROP FUNCTION walk_unsaid(); DROP SEQUENCE walk_unsaid");
  }
  await until("hold to run on the other server", async () => (await i.visit(host)).status === 200, { timeout: 170_000, every: 1000 });
  write("hold answers on the team's other server");
  equal(await psql("SELECT phase FROM moves WHERE id = 'mov_later'"), "cancelled", "the move nobody could read");
  equal(await psql("SELECT phase FROM moves WHERE id = 'mov_onto'"), "cancelled", "the move onto the failed server nobody could read");
  equal(await psql("SELECT phase FROM moves WHERE id = 'mov_off'"), "cancelled", "the move that had left the failed server nobody could read");
  equal(await psql("SELECT count(*) FROM spreads WHERE phase = 'warming'"), "0", "the spreads nobody could read");
  const log = await until("the activity log to say so", async () => { const { out } = await rut.weft("activity", { code: 0 }); return /went offline/.test(out) && /started hold's production again/.test(out) && out; }, { timeout: 60_000 });
  write(log.split("\n").filter((l) => /went offline|again on/.test(l)).join("\n"));
  equal(log.match(/started hold's production again/g).length, 1, "how often the log says it");
  // Mailed once it has been quiet four minutes (decision 0196), so that an upgrade or a blip mails nobody.
  await mail(address, (m) => m.subject.includes("offline"), { timeout: 300_000 });
  await h.router().starts();
  await mail(address, (m) => /back online/.test(m.subject), { timeout: 100_000 });
}, { timeout: 480_000 });
await step("a server that runs apps is not removed; one that runs none is, and its key opens nothing then", async () => {
  await rut.weft(["servers", "remove", i.id], { code: 6 });
  await until("nothing to run on the server that failed", async () => !(await one(h.id)).apps?.length, { timeout: 60_000 });
  await h.die();
  await rut.weft(["servers", "remove", h.id], { code: 0 });
  const after = await ask(`${CP}/v1/agent/routes?server=${h.id}`, { headers: { authorization: `Bearer ${h.held()}`, "x-weft-server": h.id }, who: "the removed server's agent" });
  equal(after.status, 403, "its key");
  await rut.weft(["servers", "install-script", h.id], { code: 5 });
}, { timeout: 100_000, guarded: true });
await i?.die();
done();
