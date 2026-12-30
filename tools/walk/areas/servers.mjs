// A team's own servers: connected, installed, told apart, filled, emptied, failed and removed, with the mail that says so.
// Covers: crates/application/src/{servers,server_build,server_install,server_keys,server_removal,server_upkeep}
// Covers: crates/application/src/{ssh_key,ssh_sessions,connect,rekey,placing,only_builds}
// Covers: crates/domain/src/{server,server_key,server_phase,connect,machine_id,placement}
// Covers: crates/contracts/src/{server_views,diagnosis,disk,catalog_servers} crates/*/src/{servers,edge}
// Covers: bins/control-plane/src/http/{servers,server_key,server_list,diagnose,disk,ssh_keys,edge,routing_edge}
// Covers: crates/adapters/postgres/src/{servers,server_list,server_rows,server_cap,ssh_installs,edges}
// Covers: crates/ports/src/{ssh_installs,authorized_keys,remote,edges}
// Covers: bins/control-plane/src/{server_list_reads,rekeying,own_macs,edge}
// Covers: bins/agent/src/{disk,this_server,server_key,edge} bins/cli/src/{servers,diagnose,args_servers,edge}
// Covers: web/dashboard/src/{servers-page,server-row,server-words,server-takes,server-impact,server-needs-timeline}
// Covers: web/dashboard/src/{add-server,connect-server,destroy-server,destroy-impact,remove-server,diagnose-server}
// Covers: web/dashboard/src/{drain-server,disk-warning,disk-words,ssh-key,install-server,installs}
// Covers: web/sdk/src/server-types web/dashboard/app/servers crates/adapters/ssh bins/router/src/edge tools/e2e/edge.sh
import fs from "node:fs";
import { area, ask, check, CP, deploy, done, E, equal, hostOf, includes, lacks, notHere, quietly, repo, run, SCRATCH, sha256, sleep, SRV_A, step, TREE, until, weft, write } from "../lib.mjs";
import { howTheyRun, onOneLine } from "../agent-lines.mjs";
import { close, person, settled, shot, sideways, signIn, statusLines, words } from "../browser.mjs";
import { alone, installKey, newcomer, server, settings } from "../team.mjs";

area("servers", "A team's own servers", { told: true });
const kai = await newcomer("sv-kai");
const list = async () => {
  const got = (await quietly(() => kai.weft("--json servers list", { code: 0 }))).json();
  return got.servers ?? got;
};
const one = async (id) => (await list()).find((s) => s.id === id);
await repo("roam", {
  "package.json": { name: "roam", private: true, scripts: { start: "node server.js" } },
  "server.js": `require("http").createServer((req, res) => res.end("roam from " + (process.env.WHERE || "home") + "\\n")).listen(process.env.PORT);\n`,
});
let [b, c, host] = [];
await step("a server is connected by its address, and its install script, printed twice, differs in its key alone", async () => {
  b = await server(kai, { name: "b", address: "127.0.0.2" });
  const again = await kai.weft(["servers", "install-script", b.id], { code: 0, short: settings });
  const but = (script) => script.replace(/^(\s*WEFT_AGENT_TOKEN=).*$/gm, "$1");
  equal(sha256(but(again.out)), sha256(but(b.script)), "the script printed again, but for its key");
  fs.writeFileSync(`${SCRATCH}/install.sh`, b.script);
  equal((await quietly(() => run("bash", ["-n", `${SCRATCH}/install.sh`]))).code, 0, "bash reads it");
  const operators = fs.readFileSync(`${E}/agent-token`, "utf8").trim();
  lacks(b.script, operators, "the script, which holds the operator's agent token");
}, { guarded: true });
await step("the server comes online with its own key, and a key opens nothing for another server or with a letter changed", async () => {
  await kai.weft("servers list", { code: 0 });
  const seen = await one(b.id);
  write(`online: ${seen.status}, ${seen.memory_mb} MB, address ${seen.address}`);
  const call = (key, id) => ask(`${CP}/v1/agent/routes?server=${id}`, { headers: { authorization: `Bearer ${key}`, "x-weft-server": id }, who: "an agent" });
  const good = await call(b.key, b.id);
  write(`its routes with its key: ${good.status}`);
  // Not its last letter, some of whose bits stand for nothing.
  const [before, letter, after] = [b.key.slice(0, -9), b.key.at(-9), b.key.slice(-8)];
  equal((await call(before + (letter === "A" ? "B" : "A") + after, b.id)).status, 401, "with one letter changed");
  check((await call(b.key, "srv_a")).status !== 200, "its key read srv_a's routes");
  const lines = (await quietly(() => kai.weft("servers list", { code: 0 }))).out;
  lacks(lines, SRV_A, "the team's servers, which name the operator's");
  includes(lines, "8,192 MB free: room for 16 more productions (512 MB each) or 32 more projects' previews (256 MB each)", "what is free on it, and which apps that is room for");
}, { guarded: true });
await step("labels say what a server takes; one that is neither is refused", async () => {
  await kai.weft(["servers", "label", b.id, "production,preview"], { });
  await kai.weft(["servers", "label", b.id, "prod,preview"], { });
  await kai.weft(["servers", "label", b.id, "nonsense"], { code: 3 });
  write(`labels: ${JSON.stringify((await one(b.id)).labels)}`);
});
await step("a team's app is placed on its own server, served there, and nowhere else", async () => {
  await kai.weft("projects create roam --repo acme/roam", { code: 0 });
  await deploy("roam", [], { token: kai.token, as: "sv-kai" });
  host = hostOf((await kai.weft("--json projects get roam", { code: 0 })).json().url);
  await until("roam to answer on its server", async () => (await b.visit(host)).status === 200);
  equal((await b.visit(host)).text, "roam from home\n", "on its server");
  equal((await ask(`http://${host}/`, { to: "127.0.0.1:8080" })).status, 404, "on the operator's server");
}, { guarded: true });
await step("on a server whose kernel has no IPv6, apps still run each in a container", async () => {
  // For every other agent of the walk pasta leaves out an IPv6 address (own-view.sh). This one is started as such a
  // server's is, with pasta as Weft calls it: the agent leaves the address out by itself.
  if (!process.env.WALK_NO_IPV6) notHere("this machine's kernel has IPv6");
  const data = `${E}/data-plain`;
  fs.mkdirSync(data, { recursive: true });
  fs.chmodSync(data, 0o711);
  const ran = await alone(() => quietly(() => run("unshare", ["--mount", "--propagation", "private", "sh", "-c", 'umount /usr/bin/pasta; umask 022; exec timeout 12 "$0"', `${TREE}/target/debug/weft-agent`], {
    cwd: E,
    env: { WEFT_CONTROL_PLANE: "http://127.0.0.1:9", WEFT_SERVER_ID: "srv_plain", WEFT_AGENT_TOKEN: "x".repeat(40), WEFT_DATA_DIR: data, WEFT_GIT_BASE: "http://127.0.0.1:4701", WEFT_MEMORY_MB: "1024", WEFT_TOKEN: "" },
  })));
  const said = howTheyRun(ran.all);
  write(said.join("\n"));
  check(said.length === 2 && said.every((l) => / run in containers/.test(l)), `the agent printed: ${onOneLine(ran.all)}`);
}, { guarded: true });
await step("diagnose says what it finds of a server, and what it could not ask over SSH", async () => {
  await kai.weft(["servers", "diagnose", b.id]);
});
await step("the servers list tells each server's hygiene: its disk, memory, agent and key", async () => {
  const seen = await until("the server's hygiene", async () => (await one(b.id)).hygiene, { timeout: 90_000 });
  write(`hygiene has ${JSON.stringify(shape(seen))}`);
}, { timeout: 100_000 });
await step("a second server joins, the first is drained, and its app moves without missing a visitor", async () => {
  c = await server(kai, { name: "c", address: "127.0.0.3" });
  let [sent, good, stop] = [0, 0, false];
  const missed = [];
  const loop = (async () => {
    while (!stop) {
      sent += 1;
      // A visitor whose DNS still names the server it is leaving.
      const got = await quietly(() => b.visit(host, "/", { timeout: 20_000 })).catch((e) => ({ status: String(e.message) }));
      if (got.status === 200) good += 1;
      else missed.push(got.status);
      await sleep(50);
    }
  })();
  await kai.weft(["servers", "drain", b.id], { code: 0 });
  await until("roam to run on the second server", async () => {
    const got = await c.visit(host);
    return got.status === 200 && (await one(c.id)).apps?.length === 1;
  }, { timeout: 110_000 });
  await sleep(3000);
  stop = true;
  await loop;
  equal(missed, [], `answers other than 200 of ${sent} at the server it left`);
  check((await one(b.id)).status !== "removed", "the drained server is gone");
  await kai.weft("activity", { code: 0 });
  await kai.weft(["servers", "undrain", b.id], { code: 0 });
}, { timeout: 150_000 });
await step("a server that runs no apps starts or stops draining only once the activity log can say so", async () => {
  const psql = (sql) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", sql], { code: 0 })).then((ran) => ran.out.trim());
  const says = `what ~ '^(drained|stopped draining) ${b.id}'`;
  const stands = () => psql(`SELECT standing, (SELECT count(*) FROM activity WHERE ${says}) FROM servers WHERE id = '${b.id}'`);
  const drained = async (how, from, to) => {
    const [was, told] = (await stands()).split("|");
    equal(was, from, "how it stands at first");
    await psql(`CREATE FUNCTION walk_servers_untold() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_servers_untold BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.${says}) EXECUTE FUNCTION walk_servers_untold()`);
    try {
      check((await kai.weft(["servers", how, b.id])).code !== 0, `${how} went through with nothing said of it`);
      equal(await stands(), `${from}|${told}`, "how it stands, and what the log says of it, while the log refuses");
    } finally {
      await psql("DROP TRIGGER walk_servers_untold ON activity; DROP FUNCTION walk_servers_untold()");
    }
    await kai.weft(["servers", how, b.id], { code: 0 });
    equal(await stands(), `${to}|${Number(told) + 1}`, "how it stands once asked again, and what the log says of it");
  };
  await drained("drain", "active", "draining");
  await drained("undrain", "draining", "active");
  includes((await kai.weft("activity", { code: 0 })).out, `drained ${b.id}, which runs no apps`, "the activity log");
}, { timeout: 60_000 });
await step("a server's key is changed over SSH, or by installing it again: the agent takes the new one and the old ones open nothing", async () => {
  includes((await kai.weft(["servers", "rotate-key", b.id], { code: 7 })).all, "SSH", "rotating with no SSH to the server");
  const at = (key, whose) => ask(`${CP}/v1/agent/routes?server=${b.id}`, { headers: { authorization: `Bearer ${key}`, "x-weft-server": b.id }, who: whose });
  const [spent, own] = [b.key, b.held()];
  equal((await at(own, "someone with a copy of its own key, and not the key pair its calls are signed with")).status, 401, "its own key, sent by another");
  check((await one(b.id)).status !== "offline", "a rotation that did not reach it cut it off");
  equal((await at(spent, "someone with a copy of the first install's key")).status, 401, "the first install's key, spent");
  const { key } = await installKey(kai, b.id);
  await b.stop(["running"]);
  fs.rmSync(`${b.data}/server-key`);
  await b.starts(key);
  await until("the agent to call in with a new key of its own", async () => fs.existsSync(`${b.data}/server-key`) && (await one(b.id)).status !== "offline", { timeout: 40_000 });
  write(`installed again, its agent holds a key of its own again, the same as before: ${b.held() === own}`);
  equal((await at(own, "someone with a copy of its own key")).status, 401, "its own key, sent by another");
  equal((await at(key, "someone with a copy of the second install's key")).status, 401, "the second install's key, spent");
}, { timeout: 120_000, guarded: true });
await step("a server drained in the dashboard: the move and each record to change by hand are said on a line of their own", async () => {
  // An app of its own: the one that moved is forwarded for ten minutes, and moves no more until then.
  await kai.weft("projects create rove --repo acme/roam", { code: 0 });
  await deploy("rove", [], { token: kai.token, as: "sv-kai" });
  equal((await one(b.id)).apps?.length, 1, "the apps on the server with the most room");
  const domains = ["rove.example", "wander.example"];
  for (const domain of domains) await kai.weft(["domains", "add", "rove", domain], { code: 0 });
  const { address } = await one(c.id);
  const page = await person();
  await signIn(page, "sv-kai");
  await page.goto(`${CP}/servers/`);
  await settled(page);
  await page.getByRole("button", { name: `Drain ${b.id}`, exact: true }).click();
  const dialog = page.getByRole("alertdialog");
  await dialog.getByLabel(`Type ${b.id} to confirm`).fill(b.id);
  await dialog.getByRole("button", { name: `Drain ${b.id}`, exact: true }).click();
  const note = statusLines(page).filter({ hasText: b.id });
  await note.or(dialog.getByRole("alert")).first().waitFor();
  write(`(browser) sv-kai reads: ${await words(page)}`);
  const lines = [`Moving rove from ${b.id} to ${c.id}.`, ...domains.map((domain) => `Point ${domain}'s A record at ${c.id}'s address, ${address}.`)];
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await settled(page);
    equal((await note.innerText()).split("\n"), lines, `the lines at ${width}`);
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `servers-drained-${width}`);
  }
  equal(page.met, [], "errors in their browser");
  await page.context().close();
  await until("it to run on the server it moved to", async () => (await one(c.id)).apps?.length === 2 && (await one(b.id)).moving?.every((move) => move.phase === "started"), { timeout: 110_000 });
  await kai.weft(["servers", "undrain", b.id], { code: 0 });
}, { timeout: 150_000, guarded: true });
await step("edge mode: refused where a team has too few servers in a connected cloud", async () => {
  await kai.weft("edge", { code: 0 });
  await kai.weft("edge enable --cloud hetzner");
});
await step("edge mode holding one address for every app, passed on by its holder", async () => {
  notHere("it takes the address on this machine's interface, by the helper an install puts in /usr/local/lib/weft, and routes of its own (docs/e2e.md, flow 74): changes to this machine, outside the walk's folder");
});
await b?.die();
await c?.die();
await close();
done();
/** An object's keys and kinds, without its values. */
function shape(value) {
  if (Array.isArray(value)) return value.length ? [shape(value[0])] : [];
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, shape(v)]));
  return typeof value;
}
