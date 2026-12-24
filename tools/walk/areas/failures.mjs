// A server that fails: its apps start on the team's other server, the team is mailed, and once it is back mailed too;
// and a server taken out of the team. On a team of its own, beside every other area, since the mails take minutes.
// Covers: crates/*/src/{alerts,failover,offline} crates/application/src/connection_alerts
// Covers: crates/domain/src/{alert_confirmations,alert_fatigue,alert_settings} crates/contracts/src/catalog_alerts
// Covers: crates/ports/src/mailer bins/control-plane/src/http/{alerts,failure,failure_servers}
// Covers: bins/control-plane/src/{alerts,failover,offline,mail_settings}
// Covers: crates/adapters/postgres/src/{alerts,alert_confirmations} bins/cli/src/alerts
// Covers: web/dashboard/src/{alerts,alert-settings} web/sdk/src/alert-types crates/adapters/smtp tools/e2e/smtp.mjs
import { address as addressOf, area, ask, check, CP, deploy, done, equal, quietly, repo, step, until, write } from "../lib.mjs";
import { confirm, mail } from "../mail.mjs";
import { newcomer, server } from "../team.mjs";

area("failures", "A server that fails, and one that is removed", { told: true });
let [rut, h, i, host] = [];
const one = async (id) => {
  const got = (await quietly(() => rut.weft("--json servers list", { code: 0 }))).json();
  return (got.servers ?? got).find((s) => s.id === id);
};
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
  // Its agent, its router and its apps go at once, as when the machine does.
  await h.die();
  await until("hold to run on the other server", async () => (await i.visit(host)).status === 200, { timeout: 170_000, every: 1000 });
  write("hold answers on the team's other server");
  const log = await until("the activity log to say so", async () => { const { out } = await rut.weft("activity", { code: 0 }); return /went offline/.test(out) && /started hold's production again/.test(out) && out; }, { timeout: 60_000 });
  write(log.split("\n").filter((l) => /went offline|again on/.test(l)).join("\n"));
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
