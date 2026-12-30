// Servers Weft makes in a cloud account, through the stand-in for the providers' APIs; and edge mode, as far as here.
// Covers: crates/*/src/{clouds,cloud,cloud_sizes,cloud_tokens,cloud_errors,compute,edge}
// Covers: crates/application/src/{autoscaling,autoscale_spreads} crates/domain/src/autoscale
// Covers: crates/ports/src/tells_of_spreads crates/adapters/postgres/src/spreads_told
// Covers: crates/contracts/src/{catalog_clouds,catalog_edge} bins/control-plane/src/http/{clouds,cloud_sizes}
// Covers: bins/control-plane/src/{cloud,autoscaler} bins/cli/src/clouds
// Covers: web/dashboard/src/{clouds,cloud-words,providers,connect-cloud,size-picker,size-words} web/sdk/src/clouds.ts
// Covers: crates/domain/src/{memory_moves,memory_move_words} crates/application/src/{memory_answers,moving_for_memory}
// Covers: crates/adapters/cloud crates/adapters/postgres/src/clouds tools/e2e/cloud.mjs
import fs from "node:fs";
import { area, ask, check, CP, done, E, equal, includes, lacks, notHere, quietly, run, SCRATCH, sleep, step, TREE, until, weft, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { reveal } from "../forms.mjs";
import { behindItsOwnCertificate, handsOnTo } from "../own-certificate.mjs";
import { ownControl } from "../own-control.mjs";
import { installKey, newcomer } from "../team.mjs";

area("clouds", "Servers made in the team's own cloud account", { told: true });
const TOKEN = { HCLOUD_TOKEN: "walk-hetzner-token" };
let uma;
await step("a cloud account is connected only with a token the provider takes, in a region it has", async () => {
  uma = await newcomer("cl-uma");
  await uma.weft("clouds list", { code: 0 });
  includes((await uma.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: { HCLOUD_TOKEN: "bad-token" }, code: 3 })).all, "unable to authenticate");
  includes((await uma.weft("clouds connect hetzner --region fra1 --max-servers 2", { env: TOKEN, code: 3 })).all, "fsn1");
  await uma.weft("clouds connect nowhere --region fsn1 --max-servers 2", { env: TOKEN });
  await uma.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: TOKEN, code: 0 });
  lacks((await uma.weft("--json clouds list", { code: 0 })).out, "walk-hetzner-token");
}, { guarded: true });
await step("a team with no server gets its first from the autoscaler, at its next look, and the log says why", async () => {
  const got = await until("the autoscaler to add one", async () => { const list = (await uma.weft("--json servers list", { code: 0 })).json(); return (list.servers ?? list).length === 1; }, { timeout: 60_000 });
  equal(got, true, "one server");
  await uma.weft("servers list", { code: 0 });
  includes((await uma.weft("activity", { code: 0 })).out, /autoscaler: added srv_\w+ in hetzner/);
});
await step("its scaling, limit and size are set within what the provider offers", async () => {
  await uma.weft("clouds scaling hetzner dry-run", { code: 0 });
  await uma.weft("clouds scaling hetzner sometimes", { code: 3 });
  await uma.weft("clouds sizes hetzner", { code: 0 });
  await uma.weft("clouds size hetzner cx32", { code: 0 });
  await uma.weft("clouds size hetzner enormous", { code: 3 });
  await uma.weft("clouds limit hetzner 3", { code: 0 });
  await uma.weft("clouds limit hetzner 2", { code: 0 });
  await uma.weft("clouds scaling hetzner off", { code: 0 });
  await uma.weft("clouds list", { code: 0 });
});
await step("servers are made up to the limit and no further, and what each is shows while it starts", async () => {
  await uma.weft("servers create hetzner", { code: 0 });
  await uma.weft("servers create hetzner", { code: 6 });
  await uma.weft("servers list", { code: 0 });
  await uma.weft("clouds disconnect hetzner", { code: 6 });
  await uma.weft("clouds limit hetzner 1");
});
await step("another team sees none of it", async () => {
  lacks((await weft("clouds list", { code: 0 })).out, "hetzner fsn1");
}, { guarded: true });
await step("edge mode asks for a server that could hold the address, and says so when there is none", async () => {
  await uma.weft("edge", { code: 0 });
  const refused = await uma.weft("edge enable hetzner");
  check(refused.code !== 0, "edge mode went on with servers that never started");
  await uma.weft("edge disable");
});
await step("edge mode on, its address held and handed over", async () => notHere("holding an address takes `ip route` changes on this machine, and the stand-in's servers never boot"));
await step("destroyed servers go, once, and the account can then be disconnected", async () => {
  const list = (await uma.weft("--json servers list", { code: 0 })).json();
  const made = (list.servers ?? list).filter((s) => s.id !== "srv_a");
  equal(made.length, 2, "servers made");
  for (const s of made) await uma.weft(["servers", "destroy", s.id], { code: 0 });
  await uma.weft(["servers", "destroy", made[0].id], { code: 5 });
  await uma.weft("clouds disconnect hetzner", { code: 0 });
  await uma.weft("clouds disconnect hetzner", { code: 5 });
  await uma.weft("activity", { code: 0 });
});
const onServers = async (login) => {
  const page = await person();
  await signIn(page, login);
  await page.goto(`${CP}/servers/`);
  await settled(page);
  return page;
};
/** Connects Hetzner in fsn1 with `token` in the form, which it answers. */
const connects = async (page, token) => {
  await reveal(page, "Add a server");
  await page.getByText("Servers Weft makes in your cloud", { exact: true }).click();
  const form = page.getByRole("form", { name: "Connect a cloud account" });
  await form.getByRole("textbox", { name: "Region" }).fill("fsn1");
  await form.getByLabel("API token").first().fill(token);
  await form.getByRole("button", { name: "Connect the account" }).click();
  return form;
};
await step("while a server's machine may still be made, another account's token waits, in the CLI and in the form, and nobody is offered to leave it", async () => {
  const wes = await newcomer("cl-wes");
  await wes.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: { HCLOUD_TOKEN: "walk-hetzner-lost" }, code: 0 });
  await wes.weft("clouds scaling hetzner off", { code: 0 });
  const asked = (at, options = {}) => quietly(() => ask(`http://127.0.0.1:4702${at}`, { headers: { authorization: "Bearer walk-hetzner-lost", "content-type": "application/json" }, ...options }));
  await asked("/stand-in/next", { method: "POST", body: JSON.stringify({ create: "lost" }) });
  check((await wes.weft("servers create hetzner")).code !== 0, "a create whose answer was lost went well");
  // Removed there, so that no token's list has it.
  for (const s of (await asked("/v1/servers")).json().servers) await asked(`/v1/servers/${s.id}`, { method: "DELETE" });
  const other = { HCLOUD_TOKEN: "walk-hetzner-other" };
  const said = (await wes.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: other, code: 6 })).all;
  includes(said, /has not said yet whether it made srv_\w+: try again in \d+ min/);
  lacks(said, "--leave-servers", "the refusal");
  const page = await onServers("cl-wes");
  const form = await connects(page, other.HCLOUD_TOKEN);
  await form.getByRole("alert").first().waitFor();
  await settled(page);
  includes((await form.getByRole("alert").first().innerText()), "try again in");
  equal(await page.getByRole("button", { name: /^Connect all the same/ }).count(), 0, "buttons that offer to leave it");
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await settled(page);
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `clouds-waits-${width}`);
  }
  await page.context().close();
}, { guarded: true });
await step("connected again with a token that sees none of the servers Weft made, an account is refused, in the CLI and in the form, until a person says to leave them", async () => {
  const vic = await newcomer("cl-vic");
  await vic.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: { HCLOUD_TOKEN: "walk-hetzner-first" }, code: 0 });
  await vic.weft("clouds scaling hetzner off", { code: 0 });
  // One may have been added between the two, at the autoscaler's look.
  if ((await vic.weft("servers create hetzner")).code !== 0) includes((await vic.weft("servers list", { code: 0 })).out, "srv_");
  const other = { HCLOUD_TOKEN: "walk-hetzner-second" };
  includes((await vic.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: other, code: 6 })).all, "--leave-servers");
  const page = await onServers("cl-vic");
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await shot(page, `clouds-servers-${width}`);
  }
  await page.setViewportSize({ width: 1280, height: 900 });
  const form = await connects(page, other.HCLOUD_TOKEN);
  await page.getByRole("button", { name: /^Connect all the same/ }).waitFor();
  write(`the form says: ${(await form.getByRole("alert").first().innerText()).trim()}`);
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 900 });
    await settled(page);
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `clouds-refused-${width}`);
  }
  await page.getByRole("button", { name: /^Connect all the same/ }).click();
  const dialog = page.getByRole("alertdialog");
  await dialog.waitFor();
  write(`it asks once more: ${(await dialog.innerText()).trim().replace(/\s+/g, " ")}`);
  await shot(page, "clouds-leaving-375", { fullPage: false });
  await dialog.getByLabel("Type hetzner to confirm").fill("hetzner");
  await dialog.getByRole("button", { name: "Connect and leave them" }).click();
  await dialog.waitFor({ state: "hidden" });
  await settled(page);
  lacks(await words(page), "walk-hetzner-second", "the page");
  await page.context().close();
  await vic.weft("servers list", { code: 0 });
  await vic.weft("clouds list", { code: 0 });
}, { guarded: true });
// Servers that a script speaks for: what is tried is where the autoscaler has an app go, and none of them has to run it.
const as = (id) => `${SCRATCH}/as-${id}`;
const says = async (id, at, body) => {
  fs.writeFileSync(`${as(id)}/body`, JSON.stringify({ server: id, ...body }));
  const { out, all } = await quietly(() => run("node", [`${TREE}/tools/e2e/as-server.mjs`, as(id), "POST", `/v1/agent/${at}`, `${as(id)}/body`], { env: { WEFT_API_URL: CP } }));
  check(out.startsWith("200\n"), `${at}, as ${id}: ${all}`);
  return JSON.parse(out.slice(4) || "null");
};
const claims = (id, more = {}) => says(id, "claim", { version: "0.1.0", memory_mb: 1024, cpus: 2, takes_memory: true, ...more });
const joins = async (who, address, more) => {
  const said = (await who.weft(["--json", "servers", "connect", address, "--user", "deploy", "--port", "2222", "--keep-key"], { code: 0 })).json();
  const id = said.id ?? said.server.id;
  const { key } = await installKey(who, id);
  fs.mkdirSync(as(id), { recursive: true, mode: 0o700 });
  fs.writeFileSync(`${as(id)}/key`, key, { mode: 0o600 });
  await claims(id, more);
  return id;
};
// The server Weft made for `who` in its account of `token`, beside the ones in `own`, with the key its first boot is given.
const boots = async (who, token, own) => {
  const at = (path) => quietly(() => ask(`http://127.0.0.1:4702${path}`, { headers: { authorization: `Bearer ${token}` } }));
  const machine = await until("its machine at the provider", async () => (await at("/v1/servers")).json().servers[0], { timeout: 15_000 });
  const made = (await who.weft("servers list", { code: 0 })).out.match(/srv_\w+/g).find((id) => !own.includes(id));
  const key = /WEFT_AGENT_TOKEN=['"]?([^\s'"$\\]{20,})/.exec((await at(`/stand-in/servers/${machine.id}/user-data`)).text)?.[1];
  check(key, "no agent's key in what its first boot is given");
  fs.mkdirSync(as(made), { recursive: true, mode: 0o700 });
  fs.writeFileSync(`${as(made)}/key`, key, { mode: 0o600 });
  return made;
};
const psql = (sql) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", sql], { code: 0 })).then((ran) => ran.out.trim());
await step("a hold at the limit names the account's own limit, and no other, also with a server connected by hand beside it", async () => {
  const xia = await newcomer("cl-xia");
  // No room for one more production on either, so the autoscaler would add a server.
  const small = { memory_mb: 256 };
  const own = await joins(xia, "127.0.0.52", small);
  await xia.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: { HCLOUD_TOKEN: "walk-hetzner-xia" }, code: 0 });
  // The autoscaler may have made it already, at a look in between.
  await xia.weft("servers create hetzner");
  const made = await boots(xia, "walk-hetzner-xia", [own]);
  const log = async () => (await quietly(() => xia.weft("activity", { code: 0 }))).out;
  await until("the autoscaler to hold", async () => { for (const id of [own, made]) await claims(id, small); return (await log()).includes("autoscaler: held at the limit"); }, { timeout: 75_000, every: 1000 });
  const said = (await xia.weft("activity", { code: 0 })).out;
  includes(said, "held at the limit of 1 server in hetzner: raise it with `weft clouds limit hetzner 3`", "the activity log");
  includes(said, /; at the limit of 1 server(?!s)/, "the reason under it");
  lacks(said, "limit of 2 server", "the activity log");
}, { timeout: 120_000 });
await step("a server Weft made that a service is on stays while nothing else needs it, and is drained once the service is deleted", async () => {
  const tia = await newcomer("cl-tia");
  const own = await joins(tia, "127.0.0.55", { memory_mb: 4096 });
  await tia.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: { HCLOUD_TOKEN: "walk-hetzner-tia" }, code: 0 });
  await tia.weft("servers create hetzner", { code: 0 });
  const made = await boots(tia, "walk-hetzner-tia", [own]);
  // None can be made yet, so this is a row as a service would leave it, there before the server calls in.
  await psql(`INSERT INTO marketplace_services (id, team, name, template, status, server, memory_mb, port, sealed_password, created_at) SELECT 'mks_${made}', team, 'tia-db', 'neon', 'running', '${made}', 256, 5432, '\\x00', 1 FROM servers WHERE id = '${own}'`);
  const both = async () => { for (const id of [own, made]) await claims(id, { memory_mb: 4096 }); };
  const log = async () => (await quietly(() => tia.weft("activity", { code: 0 }))).out;
  // The autoscaler looks every half minute.
  for (const ends = Date.now() + 35_000; Date.now() < ends; await sleep(5_000)) await both();
  lacks(await log(), "autoscaler: draining", "the activity log, while the service is there");
  await psql(`DELETE FROM marketplace_services WHERE id = 'mks_${made}'`);
  await until("the autoscaler to drain it", async () => { await both(); return (await log()).includes(`autoscaler: draining ${made}, which runs no apps, to remove it`); }, { timeout: 50_000, every: 1000 });
}, { timeout: 150_000 });
await step("an app whose deploy waits for more memory than its server has is not moved to even two servers out, and is once the deploy fits", async () => {
  const zoe = await newcomer("cl-zoe");
  // No command sets an app's memory yet (#380).
  const set = (name, mb) => psql(`UPDATE projects SET memory_production_mb = ${mb} WHERE name = '${name}'`);
  const full = await joins(zoe, "127.0.0.48");
  for (const name of ["zo-one", "zo-two"]) {
    await zoe.weft(["projects", "create", name, "--repo", "acme/shop"], { code: 0 });
    await zoe.weft(["deploy", name], { code: 0 });
    const { job } = await claims(full);
    check(job, `${full} is given no build of ${name}`);
    await says(full, `jobs/${job.id}/report`, { succeeded: true, commit: "c0ffee".padEnd(40, "0") });
    // More than any server has, one that Weft would make too.
    await set(name, 20_000);
    await zoe.weft(["deploy", name], { code: 0 });
  }
  const empty = await joins(zoe, "127.0.0.49");
  await zoe.weft("clouds connect hetzner --region fsn1 --max-servers 1", { env: { HCLOUD_TOKEN: "walk-hetzner-zoe" }, code: 0 });
  const both = async () => { for (const id of [full, empty]) equal((await claims(id)).job?.id ?? null, null, `what ${id} is given to build`); };
  const log = async () => (await quietly(() => zoe.weft("activity", { code: 0 }))).out;
  // The autoscaler looks every half minute.
  for (const ends = Date.now() + 35_000; Date.now() < ends; await sleep(5_000)) await quietly(both);
  lacks(await log(), "autoscaler: moving", "the activity log, while both deploys wait");
  includes((await zoe.weft(["deployments", "list", "zo-one"], { code: 0 })).out, "zo-one needs 20000 MB", "what its deploy waits for");
  await set("zo-one", 512);
  // Its own server would be given the deploy, so only the empty one calls in: the other did a moment ago.
  await until("the autoscaler to move it", async () => { await claims(empty); return (await log()).includes(`autoscaler: moving zo-one's production from ${full} to ${empty}`); }, { timeout: 50_000, every: 1000 });
}, { timeout: 240_000 });
await step("a deploy that waits for more memory than any server has says so also while its app is on its way and while the server it left forwards", async () => {
  const wes = await newcomer("cl-wes");
  const left = await joins(wes, "127.0.0.53");
  const deploy = (name) => wes.weft(["deploy", name], { code: 0 });
  const runs = async (name, on, more) => {
    await wes.weft(["projects", "create", name, "--repo", "acme/shop"], { code: 0 });
    await deploy(name);
    const { job } = await claims(on, more);
    check(job, `${on} is given no build of ${name}`);
    await says(on, `jobs/${job.id}/report`, { succeeded: true, commit: "c0ffee".padEnd(40, "0") });
  };
  const set = (mb) => wes.weft(["projects", "update", "we-shop", "--memory-production", String(mb)], { code: 0 });
  await runs("we-shop", left);
  const larger = { memory_mb: 4096 };
  const now = await joins(wes, "127.0.0.54", larger);
  // It takes 512 MB of the larger server, which so has room for less than it has.
  await runs("we-beside", now, larger);
  await set(2048);
  await deploy("we-shop");
  const phase = () => psql(`SELECT m.phase FROM moves m JOIN projects p ON p.id = m.project WHERE p.name = 'we-shop'`);
  const comes = (to) => until(`the move to be ${to}`, async () => { await claims(left); await claims(now, larger); return (await phase()) === to; }, { timeout: 60_000, every: 1000 });
  const waits = async (need, most, on, when) => {
    const words = `we-shop needs ${need} MB, and no server has that much free (the most is ${most} MB on ${on}): lower its memory, or connect a server`;
    includes((await wes.weft(["deployments", "list", "we-shop"], { code: 0 })).out, words, `what its deploy says ${when}`);
    includes((await wes.weft(["deploy", "we-shop", "--dry-run"], { code: 0 })).out, words, `what a dry run says ${when}`);
  };
  await comes("booked");
  includes((await wes.weft(["deployments", "list", "we-shop"], { code: 0 })).out, `we-shop is moving to ${now}, which has room for its 2048 MB`, "what its deploy says on its way");
  await set(4000);
  await waits(4000, 3584, now, "on its way");
  const id = await psql(`SELECT m.id FROM moves m JOIN projects p ON p.id = m.project WHERE p.name = 'we-shop'`);
  for (const [at, reached, more] of [[now, "staged", larger], [left, "stopped", {}], [now, "running", larger]]) await claims(at, { ...more, moves: [{ id, reached }] });
  equal(await phase(), "started", "how far the move is");
  await waits(4000, 1024, left, `while ${left} forwards`);
}, { timeout: 180_000 });
await step("a busy production is spread to a second server only once the activity log can say so, and taken back once both are quiet", async () => {
  // A team with no cloud account: its autoscaler spreads across the servers it has, and does nothing else.
  const yan = await newcomer("cl-yan");
  const calls = (id) => claims(id, { spreads: true });
  const home = await joins(yan, "127.0.0.50", { spreads: true });
  await yan.weft(["projects", "create", "ya-shop", "--repo", "acme/shop"], { code: 0 });
  await yan.weft(["deploy", "ya-shop"], { code: 0 });
  const { job } = await calls(home);
  check(job, `${home} is given no build`);
  await says(home, `jobs/${job.id}/report`, { succeeded: true, commit: "c0ffee".padEnd(40, "0") });
  const second = await joins(yan, "127.0.0.51", { spreads: true });
  // What the servers' agents would say of the app by the minute, a few of them ahead: the looks go by those that are over.
  const uses = (ms) => psql(`INSERT INTO metric_minutes (project, revision, server, minute, requests, ok, redirects, client_errors, server_errors, p50_us, p95_us, bytes_out, cpu_ms) SELECT p.id, d.id, s.id, m * 60 * 1000, 60, 60, 0, 0, 0, 1000, 1000, 1, ${ms} FROM projects p JOIN revisions d ON d.project = p.id, servers s, generate_series(floor(extract(epoch FROM now()) / 60)::bigint - 30, floor(extract(epoch FROM now()) / 60)::bigint + 9) m WHERE p.name = 'ya-shop' AND s.id IN ('${home}', '${second}') AND (s.id = '${home}' OR EXISTS (SELECT 1 FROM spreads WHERE server = s.id)) ON CONFLICT (project, minute, revision, server) DO UPDATE SET cpu_ms = EXCLUDED.cpu_ms`);
  const spreads = () => psql(`SELECT count(*) FROM spreads WHERE server = '${second}'`);
  const log = async () => (await quietly(() => yan.weft("activity", { code: 0 }))).out;
  const both = () => Promise.all([home, second].map(calls));
  // The log takes no such entry, and counts how often it was asked to: a sequence keeps its count when the rest is undone.
  await psql(`CREATE SEQUENCE walk_unspread; CREATE FUNCTION walk_unspread() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_unspread'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_unspread BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.what LIKE 'spreading ya-shop%') EXECUTE FUNCTION walk_unspread()`);
  try {
    await uses(108_000);
    await until("the log to refuse the entry", async () => { await both(); return (await psql("SELECT is_called FROM walk_unspread")) === "t"; }, { timeout: 90_000, every: 1000 });
    equal(await spreads(), "0", "the spreads begun with nothing said of them");
  } finally {
    await psql("DROP TRIGGER walk_unspread ON activity; DROP FUNCTION walk_unspread(); DROP SEQUENCE walk_unspread");
  }
  await until("the spread to begin", async () => { await both(); return (await spreads()) === "1"; }, { timeout: 90_000, every: 1000 });
  includes(await log(), `autoscaler: spreading ya-shop's production from ${home} to ${second}`, "the activity log");
  // Both quiet, and the five minutes over that it rests after an action.
  await uses(600);
  await psql("UPDATE activity SET at = at - 600000 WHERE what LIKE 'spreading ya-shop%'");
  await until("the spread to end", async () => { await both(); return (await spreads()) === "0"; }, { timeout: 90_000, every: 1000 });
  includes(await log(), `autoscaler: stopped spreading ya-shop's production to ${second}`, "the activity log");
}, { timeout: 300_000 });
await step("a control plane whose clouds and DNS provider are behind a certificate that only its SSL_CERT_FILE knows connects an account and asks for its zones, and without that line neither hears from it", async () => {
  const heard = [];
  const hand = handsOnTo(4702, () => {}, "127.0.0.1");
  const proxy = await behindItsOwnCertificate(4804, (asked, answer) => {
    heard.push(`${asked.method} ${asked.url.split("?")[0]}`);
    // Cloudflare has no stand-in: an account without a zone is enough to see that it was asked.
    if (asked.url.startsWith("/zones")) answer.writeHead(200, { "content-type": "application/json" }).end('{"success":true,"errors":[],"result":[],"result_info":{"total_pages":1}}');
    else hand(asked, answer);
  }, "127.0.0.1");
  const own = ownControl(4803);
  const env = { WEFT_HETZNER_API_URL: proxy, WEFT_CLOUDFLARE_API_URL: proxy, WEFT_CLOUDFLARE_TOKEN: "walk-cloudflare-token" };
  const connect = "clouds connect hetzner --region fsn1 --max-servers 1";
  const token = { HCLOUD_TOKEN: "walk-hetzner-proxied" };
  const log = (name) => fs.readFileSync(`${E}/walk/cp-${name}.log`, "utf8");
  let stop = await own.start("clouds-proxied", { ...env, SSL_CERT_FILE: `${E}/ca/ca.pem` });
  await own.op(connect, { env: token, code: 0 });
  await until("the zones to be asked for", async () => heard.includes("GET /zones"), { timeout: 20_000, every: 100 });
  check(heard.some((call) => call.startsWith("GET /v1/")), "Hetzner was not asked through the proxy");
  equal(log("clouds-proxied").match(/calls to vendors go by the authority/g)?.length, 1, "warnings that calls go by it");
  await stop();
  heard.length = 0;
  stop = await own.start("clouds-unproxied", { ...env, SSL_CERT_FILE: undefined });
  includes((await own.op(connect, { env: token, code: 7 })).all, "UnknownIssuer", "what the refusal says");
  await until("the refused zones to be logged", async () => /Cloudflare.*UnknownIssuer/.test(log("clouds-unproxied")), { timeout: 20_000, every: 100 });
  equal(heard, [], "what either was asked");
  await stop();
}, { timeout: 60_000 });
await close();
done();
