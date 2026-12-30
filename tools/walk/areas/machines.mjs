// A server Weft made in a cloud account, removed at every moment of its life: whatever happens, the provider holds no
// machine that Weft has forgotten, and Weft lists none that the provider has not. At each provider's stand-in.
// Covers: crates/*/src/{cloud,clouds,cloud_errors,compute}
// Covers: crates/application/src/{removing_made,server_removal,autoscaling} crates/adapters/cloud
// Covers: bins/control-plane/src/autoscaler crates/adapters/postgres/src/clouds tools/e2e/cloud.mjs
import { api, area, ask, check, deploy, done, equal, includes, quietly, run, sleep, step, together, until, write } from "../lib.mjs";
import { newcomer, Server } from "../team.mjs";

area("machines", "Servers in a cloud account, removed at every moment of their lives", { told: true });
const AT = "http://127.0.0.1:4702";
const CLOUDS = [
  { kind: "hetzner", region: "fsn1", env: "HCLOUD_TOKEN", list: "/v1/servers", held: "servers" },
  { kind: "digitalocean", region: "nyc1", env: "DIGITALOCEAN_TOKEN", list: "/v2/droplets", held: "droplets" },
  { kind: "vultr", region: "ewr", env: "VULTR_API_KEY", list: "/v2/instances", held: "instances" },
];
const token = (cloud) => `walk-${cloud.kind}-machines`;
const asked = (cloud, at, options = {}) => quietly(() => ask(`${AT}${at}`, { headers: { authorization: `Bearer ${token(cloud)}`, "content-type": "application/json" }, ...options }));
/** What the provider holds in the account, and the servers Weft lists there. */
const machines = async (cloud) => (await asked(cloud, `${cloud.list}?per_page=10`)).json()[cloud.held];
const next = (cloud, what) => asked(cloud, "/stand-in/next", { method: "POST", body: JSON.stringify(what) });
let eli;
const listed = async (cloud) => {
  const said = (await quietly(() => eli.weft("--json clouds list", { code: 0 }))).json();
  return (said.clouds ?? said).find((c) => c.provider === cloud.kind)?.servers ?? [];
};
const none = async (cloud) => {
  equal((await machines(cloud)).length, 0, `machines left at ${cloud.kind}`);
  equal((await listed(cloud)).length, 0, `servers Weft lists in ${cloud.kind}`);
  write(`${cloud.kind} holds no machine, and Weft lists none there`);
};
const make = async (cloud) => {
  const made = (await eli.weft(["--json", "servers", "create", cloud.kind], { code: 0 })).json();
  return made.id ?? made.server?.id ?? JSON.stringify(made).match(/srv_\w+/)[0];
};
/** The agent's key in what a machine's first boot is handed, as only this stand-in tells: never written down. */
const handed = async (cloud, machine) => {
  const boot = (await asked(cloud, `/stand-in/servers/${machine.id}/user-data`)).text;
  const key = /WEFT_AGENT_TOKEN=['"]?([^\s'"$\\]{20,})/.exec(boot)?.[1];
  check(key, "no agent's key in what its first boot is given");
  return key;
};
const online = async (id) => (await quietly(() => eli.weft("servers list"))).out.split("\n").some((line) => line.includes(id) && /online/.test(line));
/** Turns the clock for a server that is being made: its reservation was `minutes` ago. */
const earlier = (id, minutes) =>
  quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", `UPDATE cloud_servers SET created_at = created_at - ${minutes * 60_000} WHERE id = '${id}'`])).then((ran) => equal(ran.code, 0, `psql: ${ran.all.slice(0, 200)}`));

const psql = (sql) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", sql], { code: 0 })).then((ran) => ran.out.trim());
/** Does `meanwhile` while the activity log takes no entry that `says` what, from the first it refused on. */
const untold = async (says, begin, meanwhile) => {
  // The refusal is counted by a sequence, which a transaction that is undone leaves as it is.
  await psql(`CREATE SEQUENCE walk_machines_untold; CREATE FUNCTION walk_machines_untold() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('walk_machines_untold'); RAISE 'the walk refuses it'; END $$; CREATE TRIGGER walk_machines_untold BEFORE INSERT ON activity FOR EACH ROW WHEN (NEW.${says}) EXECUTE FUNCTION walk_machines_untold()`);
  try {
    await begin();
    await until("the log to refuse the entry", async () => (await psql("SELECT is_called FROM walk_machines_untold")) === "t", { timeout: 75_000, every: 1000 });
    await meanwhile();
  } finally {
    await psql("DROP TRIGGER walk_machines_untold ON activity; DROP FUNCTION walk_machines_untold(); DROP SEQUENCE walk_machines_untold");
  }
};

await step("an account of each provider's is connected, with nothing made by itself", async () => {
  eli = await newcomer("mc-eli");
  for (const cloud of CLOUDS) {
    await eli.weft(["clouds", "connect", cloud.kind, "--region", cloud.region, "--max-servers", "3"], { env: { [cloud.env]: token(cloud) }, code: 0 });
    await eli.weft(["clouds", "scaling", cloud.kind, "off"], { code: 0 });
  }
  // One may have been added between the two, at the autoscaler's look.
  await sleep(1000);
  await until("each account to be empty", async () => {
    for (const cloud of CLOUDS) for (const s of (await listed(cloud))) await eli.weft(["servers", "destroy", s]);
    for (const cloud of CLOUDS) if ((await machines(cloud)).length + (await listed(cloud)).length > 0) return false;
    return true;
  }, { timeout: 20_000, every: 1000 });
  for (const cloud of CLOUDS) await none(cloud);
});
for (const cloud of CLOUDS) {
  await step(`${cloud.kind}: a server still booting is removed once, whoever asks and however often, and its machine goes with it`, async () => {
    const [one, two] = [await make(cloud), await make(cloud)];
    equal((await machines(cloud)).length, 2, "machines made");
    await eli.weft(["servers", "destroy", one], { code: 0 });
    await eli.weft(["servers", "destroy", one], { code: 5 });
    equal((await machines(cloud)).length, 1, "machines left");
    // Three at once: one of them removes it, and none says it could not for a reason of Weft's own.
    const at = await together([1, 2, 3].map(() => () => quietly(() => eli.weft(["servers", "destroy", two]))));
    const codes = at.map((a) => a.code).sort();
    check(codes.includes(0) && codes.every((c) => [0, 5, 6].includes(c)), `three at once ended ${codes}: ${at.map((a) => a.all).join(" | ").slice(0, 400)}`);
    write("three who remove the other at once: it is gone, and nobody is told otherwise");
    await none(cloud);
  });
  await step(`${cloud.kind}: a provider that refuses to remove one is heard, the server stays listed, and goes when asked again`, async () => {
    const id = await make(cloud);
    await next(cloud, { destroy: "refused" });
    const refused = await eli.weft(["servers", "destroy", id]);
    check(refused.code !== 0, "it said the server was destroyed");
    equal([(await machines(cloud)).length, (await listed(cloud)).length], [1, 1], "the machine, and the server Weft lists");
    await eli.weft(["servers", "destroy", id], { code: 0 });
    await none(cloud);
  });
  await step(`${cloud.kind}: one whose making was never answered is not forgotten: its removal waits until the provider has been asked`, async () => {
    await next(cloud, { create: "lost" });
    const lost = await eli.weft(["servers", "create", cloud.kind]);
    check(lost.code !== 0, "it said the server was made");
    equal((await machines(cloud)).length, 1, "machines at the provider");
    const id = /srv_\w+/.exec(lost.all)?.[0] ?? (await listed(cloud))[0];
    check(id, "no server named to remove");
    const wait = await eli.weft(["servers", "destroy", id]);
    check(wait.code !== 0, "it said the server was destroyed, with its machine still at the provider");
    includes(wait.all, `${cloud.kind} has not said yet whether it made ${id}: try again in 10 min`);
    equal((await machines(cloud)).length, 1, "machines at the provider");
    await earlier(id, 11);
    await until("Weft to ask the provider what it holds", async () => (await quietly(() => eli.weft("activity"))).all.includes(id) && (await quietly(() => eli.weft(["servers", "destroy", id]))).code === 0, { timeout: 75_000, every: 3000 });
    write("(ten minutes later, by the reservation's own time) Weft finds it at the provider at its next look, and it is removed");
    await none(cloud);
  }, { timeout: 200_000 });
}
await step("one that a person removes at the provider's own is gone from Weft too, when asked", async () => {
  const [cloud] = CLOUDS;
  const id = await make(cloud);
  const [machine] = await machines(cloud);
  equal((await asked(cloud, `${cloud.list}/${machine.id}`, { method: "DELETE" })).status, 200, "removed at the provider");
  await eli.weft(["servers", "destroy", id], { code: 0 });
  await none(cloud);
});
let up;
await step("a server that has called in and runs an app is not removed; once it runs none it is, machine and key with it", async () => {
  const [cloud] = CLOUDS;
  const id = await make(cloud);
  const [machine] = await machines(cloud);
  up = await new Server({ id, key: await handed(cloud, machine), name: "r", address: "127.0.0.18" }).router().starts();
  await until("it to call in", async () => online(id), { timeout: 30_000 });
  // It has no SSH connection, and whoever asks for one is not sent to connect it a second time.
  for (const over of ["install", "rotate-key"]) includes((await eli.weft(["servers", over, id], { code: 5 })).all, "is not to be connected", over);
  await eli.weft("projects create mc-app --repo acme/shop", { code: 0 });
  await deploy("mc-app", [], { token: eli.token, as: "mc-eli" });
  const refused = await eli.weft(["servers", "destroy", id]);
  check(refused.code !== 0, "it was destroyed with an app on it");
  equal((await machines(cloud)).length, 1, "machines");
  await eli.weft("projects delete mc-app --yes").then(async (ran) => ran.code === 0 || (await eli.weft("projects delete mc-app", { code: 0 })));
  await until("it to be removed", async () => (await eli.weft(["servers", "destroy", id])).code === 0, { timeout: 30_000, every: 2000 });
  await none(cloud);
  await until("its agent's calls to be refused", async () => /was removed from its team/.test(up.said().split("\n").slice(-6).join("\n")), { timeout: 30_000 });
  await up.stop();
}, { timeout: 200_000, guarded: true });
await step("one that calls in while the provider lists no such server is not forgotten: it says which, and what to do", async () => {
  const [cloud] = CLOUDS;
  await next(cloud, { create: "lost" });
  check((await eli.weft(["servers", "create", cloud.kind])).code !== 0, "it said the server was made");
  const [[machine], [id]] = [await machines(cloud), await listed(cloud)];
  check(machine && id, "no machine at the provider, or none that Weft lists");
  const quiet = await new Server({ id, key: await handed(cloud, machine), name: "lost", address: "127.0.0.35" }).starts();
  equal((await asked(cloud, `${cloud.list}/${machine.id}`, { method: "DELETE" })).status, 200, "gone from the provider's list");
  try {
    await until("it to call in", async () => online(id), { timeout: 30_000 });
    await earlier(id, 11);
    const refused = await eli.weft(["servers", "destroy", id]);
    check(refused.code !== 0, "it said a server that still calls in was destroyed");
    includes(refused.all, `${id} still calls in, and ${cloud.kind} shows no such server in this account, so Weft cannot remove it: delete it in ${cloud.kind}'s console`);
    await sleep(35_000);
    equal([await listed(cloud), await online(id)], [[id], true], "the servers Weft lists there after its next look, and whether it is online");
  } finally {
    await quiet.stop();
  }
  await until("it to be removed, once quiet for a minute", async () => (await quietly(() => eli.weft(["servers", "destroy", id]))).code === 0, { timeout: 120_000, every: 3000 });
  write("(its agent stopped, as it does when it is deleted in the console; a minute later the same command removes it)");
  await none(cloud);
}, { timeout: 240_000 });
await step("another account is not connected while the provider may still make a server it never answered about, and is once it can not", async () => {
  const [cloud] = CLOUDS;
  await next(cloud, { create: "lost" });
  check((await eli.weft(["servers", "create", cloud.kind])).code !== 0, "it said the server was made");
  const [[machine], [id]] = [await machines(cloud), await listed(cloud)];
  check(machine && id, "no machine at the provider, or none that Weft lists");
  // Neither account lists it, as before the provider gets round to making it.
  equal((await asked(cloud, `${cloud.list}/${machine.id}`, { method: "DELETE" })).status, 200, "gone from the provider's list");
  const connect = (name, code) => eli.weft(["clouds", "connect", cloud.kind, "--region", cloud.region, "--max-servers", "3"], { env: { [cloud.env]: name }, code });
  includes((await connect(`${token(cloud)}-other`, 6)).all, `${cloud.kind} has not said yet whether it made ${id}: try again in 10 min`);
  equal(await listed(cloud), [id], "the servers Weft lists there");
  await earlier(id, 11);
  await connect(`${token(cloud)}-other`, 0);
  await connect(token(cloud), 0);
  await until("its place to be free", async () => (await listed(cloud)).length === 0, { timeout: 75_000, every: 3000 });
  await none(cloud);
}, { timeout: 200_000 });
await step("a server found after its provider's answer was lost is Weft's only once the activity log can say so", async () => {
  const [cloud] = CLOUDS;
  await next(cloud, { create: "lost" });
  check((await eli.weft(["servers", "create", cloud.kind])).code !== 0, "it said the server was made");
  const [id] = await listed(cloud);
  check(id, "no server that Weft lists");
  const says = `what = 'found ${id}: ${cloud.kind} made it, though its answer was lost'`;
  const found = () => psql(`SELECT (SELECT count(*) FROM cloud_servers WHERE id = '${id}' AND machine <> ''), (SELECT count(*) FROM activity WHERE ${says})`);
  await untold(says, () => earlier(id, 11), async () => equal(await found(), "0|0", "whether its machine is recorded, and what the log says, while the log refuses"));
  await until("it to be found", async () => (await found()) === "1|1", { timeout: 45_000, every: 1000 });
  includes((await eli.weft("activity", { code: 0 })).out, `found ${id}`, "the activity log");
  await eli.weft(["servers", "destroy", id], { code: 0 });
  await none(cloud);
}, { timeout: 200_000 });
await step("a server the autoscaler added is Weft's only once the activity log can say so, and no second one is made meanwhile", async () => {
  const [cloud] = CLOUDS;
  const team = await psql("SELECT team FROM members WHERE login = 'mc-eli'");
  check(team, "mc-eli is on no team");
  const rows = () => psql(`SELECT id, machine <> '' FROM cloud_servers WHERE team = '${team}'`);
  const told = (what) => psql(`SELECT count(*) FROM activity WHERE team = '${team}' AND what LIKE '${what}'`);
  const before = await told("added %");
  let id;
  // It rests for five minutes after what it last did, and the step before this one ends with that. Then, as the team has
  // no server, its next look adds one.
  await psql(`UPDATE activity SET at = at - 600000 WHERE team = '${team}' AND by_whom = 'autoscaler'`);
  await untold(`team = '${team}' AND NEW.what LIKE 'added %'`, () => eli.weft(["clouds", "scaling", cloud.kind, "on"], { code: 0 }), async () => {
    const row = await rows();
    check(/^srv_\w+\|f$/.test(row), `one place, reserved, while the log refuses: ${row}`);
    [id] = row.split("|");
    equal((await machines(cloud)).length, 1, "machines at the provider");
  });
  await earlier(id, 11);
  await until("it to be found", async () => (await rows()) === `${id}|t`, { timeout: 45_000, every: 1000 });
  equal([await told(`found ${id}: %`), await told("added %"), (await machines(cloud)).length], ["1", before, 1], "times the log says it was found, and that one was added, and the machines");
  await eli.weft(["clouds", "scaling", cloud.kind, "off"], { code: 0 });
  includes((await eli.weft("activity", { code: 0 })).out, `found ${id}`, "the activity log");
  await eli.weft(["servers", "destroy", id], { code: 0 });
  await none(cloud);
}, { timeout: 200_000 });
await step("a dry run gives up on no server: the log says which one it would, once; switched on, it does, and a provider that refuses holds nothing up", async () => {
  const [cloud] = CLOUDS;
  const id = await make(cloud);
  const about = async () => (await quietly(() => eli.weft("activity", { code: 0 }))).out.split("\n").filter((line) => line.includes(id));
  await eli.weft(["clouds", "scaling", cloud.kind, "dry-run"], { code: 0 });
  await earlier(id, 16);
  try {
    await until("the log to say what it would do", async () => (await about()).some((line) => line.includes(`would give up on ${id}`)), { timeout: 45_000, every: 2000 });
    await sleep(35_000);
    equal([(await machines(cloud)).length, await listed(cloud)], [1, [id]], "the machine, and the server Weft lists, after two looks");
    equal((await about()).filter((line) => line.includes("would give up")).length, 1, "times the log says it");
  } finally {
    await next(cloud, { destroy: "refused" });
    await eli.weft(["clouds", "scaling", cloud.kind, "on"], { code: 0 });
  }
  await until("it to be destroyed, though the provider refused at first", async () => !(await listed(cloud)).includes(id), { timeout: 110_000, every: 2000 });
  await eli.weft(["clouds", "scaling", cloud.kind, "off"], { code: 0 });
  await until("the log to say that it gave up on it", async () => (await about()).some((line) => /gave up on/.test(line)), { timeout: 20_000 });
  const lines = await about();
  write(`the log on it: ${lines.length} lines`);
  for (const s of (await listed(cloud))) await quietly(() => eli.weft(["servers", "destroy", s], { code: 0 }));
  await none(cloud);
}, { timeout: 300_000 });
let givenUp;
await step("the autoscaler gives up on a server that never calls in only once the activity log can say why", async () => {
  const [cloud] = CLOUDS;
  const id = await make(cloud);
  const says = `what = 'gave up on ${id}'`;
  const given = () => psql(`SELECT (SELECT count(*) FROM servers WHERE id = '${id}'), (SELECT count(*) FROM activity WHERE ${says})`);
  await earlier(id, 16);
  await untold(
    says,
    () => eli.weft(["clouds", "scaling", cloud.kind, "on"], { code: 0 }),
    async () => equal(await given(), "0|0", "its records, and what the log says of it, while the log refuses"),
  );
  await until("it to be given up on", async () => (await given()) === "1|1", { timeout: 75_000, every: 1000 });
  givenUp = id;
  await eli.weft(["clouds", "scaling", cloud.kind, "off"], { code: 0 });
  includes((await eli.weft("activity", { code: 0 })).out, `gave up on ${id}`, "the activity log");
}, { timeout: 240_000 });
// The one given up on just now, which the next look destroys however the account is scaled.
await step("a server the autoscaler destroyed stays in Weft's list until the activity log can say so", async () => {
  const [cloud] = CLOUDS;
  const id = givenUp;
  check(id, "no server was given up on, in the step before this one");
  const says = `what = 'destroyed ${id} in ${cloud.kind}'`;
  const told = () => psql(`SELECT count(*) FROM activity WHERE ${says}`);
  const held = async () => (await listed(cloud)).includes(id);
  await untold(says, async () => {}, async () => {
    equal([(await machines(cloud)).length, await held(), await told()], [0, true, "0"], "the machines, whether Weft lists it, and what the log says, while the log refuses");
  });
  await until("it to leave Weft's list", async () => !(await held()), { timeout: 45_000, every: 1000 });
  equal(await told(), "1", "times the log says that it was destroyed, once it left");
  includes((await eli.weft("activity", { code: 0 })).out, `destroyed ${id} in ${cloud.kind}`, "the activity log");
  await none(cloud);
}, { timeout: 200_000 });
await step("the autoscaler, switched on while one is removed, ends with as many machines as Weft lists", async () => {
  const [cloud] = CLOUDS;
  const id = await make(cloud);
  await eli.weft(["clouds", "scaling", cloud.kind, "on"]);
  await eli.weft(["servers", "destroy", id], { code: 0 });
  // Its looks come every half minute: three of them, with one removed in between.
  await sleep(35_000);
  const [first] = (await listed(cloud));
  if (first) await quietly(() => eli.weft(["servers", "destroy", first]));
  await sleep(35_000);
  await eli.weft(["clouds", "scaling", cloud.kind, "off"], { code: 0 });
  // One it had begun to make or to remove is finished.
  await until("as many machines at the provider as servers Weft lists", async () => (await machines(cloud)).length === (await listed(cloud)).length, { timeout: 20_000, every: 1000 });
  const [there, here] = [(await machines(cloud)).length, (await listed(cloud)).length];
  equal(there, here, "machines at the provider, and servers Weft lists");
  for (const s of (await listed(cloud))) await quietly(() => eli.weft(["servers", "destroy", s], { code: 0 }));
  await none(cloud);
  for (const one of CLOUDS) await eli.weft(["clouds", "disconnect", one.kind], { code: 0 });
}, { timeout: 180_000 });
done();
