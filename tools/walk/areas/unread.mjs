// What a later release wrote that this one cannot read: each such word is put into the stack's own database, as after
// going back a release, and costs the one project that has it. And how much of a thing one project may hold.
// Covers: crates/adapters/postgres/src/{rows,trouble,projects,projects_fields,room} bins/control-plane/src/left_behind
// Covers: crates/application/src/{builds_figures,builds_unbuilt,live_apps,unrouted_moves} crates/adapters/postgres/src/figures
// Covers: crates/application/src/{names,names_held,names_recorded}
// Covers: crates/adapters/postgres/src/delivery_look bins/control-plane/src/{delivery_reads,http/deliveries,http/app_key}
// Covers: crates/domain/src/{stored_text,access,firewall} crates/contracts/src/bounded crates/ports/src/bounded
import { TREE, address, api, area, built, check, deploy, done, equal, includes, lacks, quietly, repo, run, step, until, visit, weft, write } from "../lib.mjs";

area("unread", "What this release cannot read, and how much a project may hold");
const sql = (words) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", words], { code: 0 })).then((ran) => ran.out.trim());
const [ONE, WELL, NEW, IDLE] = ["unone", "unwell", "unnew", "unidle"];
const hosts = {};
const answers = (name, status) => until(`${name} to be answered ${status}`, async () => (await visit(hosts[name], "/")).status === status, { timeout: 30_000 });
const listed = async () => (await weft("projects list", { code: 0, short: (text) => text.split("\n").filter((l) => /^un/.test(l)).join("\n") })).out;

await step("two projects, live beside each other", async () => {
  for (const name of [ONE, WELL]) {
    await repo(name, { "web/index.html": `<h1>${name}</h1>\n` });
    await weft(`projects create ${name} --repo acme/${name} --root-directory web`, { code: 0 });
    await deploy(name);
    hosts[name] = await address(name);
    await answers(name, 200);
  }
});
await step("a firewall with a rule nobody can read refuses everyone and shows it, and the other project is served and listed", async () => {
  await weft(`firewall block ${ONE} 198.51.100.7`, { code: 0 });
  await sql(`UPDATE projects SET firewall_rules = firewall_rules || ' challenge=198.51.100.0/24' WHERE name = '${ONE}'`);
  await answers(ONE, 403);
  await answers(WELL, 200);
  for (const name of [ONE, WELL]) includes(await listed(), name, "the list of projects");
  const shown = (await weft(`firewall show ${ONE}`, { code: 0 })).out;
  for (const range of ["0.0.0.0/0", "::/0", "198.51.100.7"]) includes(shown, range, "what its firewall is said to be");
  for (const range of ["0.0.0.0/0", "::/0"]) await weft(`firewall remove ${ONE} ${range}`, { code: 0 });
  await answers(ONE, 200);
});
await step("a name in an access policy that nobody can read lets nobody in, is shown as it is, and is taken off in those words", async () => {
  await weft(`access allow ${ONE} user:un-friend`, { code: 0 });
  await sql(`UPDATE projects SET access_grantees = access_grantees || ' passkey:un-other' WHERE name = '${ONE}'`);
  const shown = (await weft(`access show ${ONE}`, { code: 0 })).out;
  for (const who of ["un-friend", "passkey:un-other"]) includes(shown, who, "who its previews are open to");
  await answers(ONE, 200);
  includes(await listed(), WELL, "the list of projects");
  await weft(`access deny ${ONE} passkey:un-other`, { code: 0 });
  const after = (await weft(`access show ${ONE}`, { code: 0 })).out;
  lacks(after, "passkey:un-other", "once it is taken off, the policy");
  includes(after, "un-friend", "and still");
});
await step("a root directory nobody can read builds nothing until it is set again, and production goes on", async () => {
  await sql(`UPDATE projects SET root_directory = '../elsewhere' WHERE name = '${ONE}'`);
  const one = (await weft(["--json", "deploy", ONE])).out;
  if (one.trim().startsWith("{") && !/"code"/.test(one)) {
    const ended = await built(ONE, { status: "failed" });
    includes(ended.error ?? "", "elsewhere", "why it failed");
  } else includes(one, "elsewhere", "why it is refused");
  await answers(ONE, 200);
  await weft(["projects", "update", ONE, "--root-directory", "web /"], { code: 0 });
  equal((await weft(`--json projects get ${ONE}`, { code: 0 })).json().root_directory, "web", "a root directory with a space and a slash at its end");
  const out = await weft(["projects", "update", ONE, "--root-directory", ".. /"]);
  check(out.code === 3, `a root directory outside the repository ended ${out.code}, not 3`);
  await deploy(ONE);
});
await step("a deploy whose record nobody can read waits while the other project's is built, and is built once it reads", async () => {
  const id = await sql(`SELECT id FROM projects WHERE name = '${ONE}'`);
  // Broken as it is written, before a server can take its build.
  await sql(`CREATE FUNCTION un_later() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN NEW.promoted_from := 'bad id'; RETURN NEW; END $$; CREATE TRIGGER un_later BEFORE INSERT ON revisions FOR EACH ROW WHEN (NEW.project = '${id}') EXECUTE FUNCTION un_later()`);
  let waits;
  try {
    waits = (await weft(["--json", "deploy", ONE], { code: 0 })).json();
  } finally {
    await sql("DROP TRIGGER un_later ON revisions; DROP FUNCTION un_later()");
  }
  waits = (waits.deployment ?? waits).id;
  await deploy(WELL);
  equal(await sql(`SELECT state, attempts FROM jobs WHERE revision = '${waits}'`), "queued|0", "the job of the one nobody can read");
  await sql(`UPDATE revisions SET promoted_from = NULL WHERE id = '${waits}'`);
  await built(ONE, { id: waits });
});
await step("a deploy of an app on the move whose production nobody can read waits while the other project's is built, and is built once it reads", async () => {
  const id = await sql(`SELECT id FROM projects WHERE name = '${ONE}'`);
  const was = await sql(`SELECT current FROM aliases WHERE project = '${id}'`);
  // Both as its job is queued, before a server can take it. The move is to a server that never was: nothing of it is made.
  await sql(`CREATE FUNCTION un_moves() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE aliases SET current = 'no id' WHERE project = NEW.project; INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at) SELECT 'mov_un', p.team, p.id, 'production', l.server, 'srv_unmade', l.memory_mb, 'booked', 'drain', NEW.created_at, NEW.created_at FROM projects p JOIN placements l ON l.project = p.id AND l.environment = 'production' WHERE p.id = NEW.project; RETURN NEW; END $$; CREATE TRIGGER un_moves BEFORE INSERT ON jobs FOR EACH ROW WHEN (NEW.project = '${id}') EXECUTE FUNCTION un_moves()`);
  let waits;
  try {
    waits = (await weft(["--json", "deploy", ONE], { code: 0 })).json();
    waits = (waits.deployment ?? waits).id;
    await sql("DROP TRIGGER un_moves ON jobs; DROP FUNCTION un_moves()");
    await deploy(WELL);
    equal(await sql(`SELECT state, attempts FROM jobs WHERE revision = '${waits}'`), "queued|0", "the job of the app whose production nobody can read");
    equal(await sql("SELECT phase FROM moves WHERE id = 'mov_un'"), "booked", "its move");
  } finally {
    await sql(`DROP TRIGGER IF EXISTS un_moves ON jobs; DROP FUNCTION IF EXISTS un_moves(); UPDATE aliases SET current = '${was}' WHERE project = '${id}'; DELETE FROM moves WHERE id = 'mov_un'`);
  }
  await built(ONE, { id: waits });
});
await step("an app nothing was deployed of ends its move while one taken down whose production nobody can read keeps its own", async () => {
  await weft(`projects create ${IDLE} --repo acme/${WELL}`, { code: 0 });
  const [one, idle] = [await sql(`SELECT id FROM projects WHERE name = '${ONE}'`), await sql(`SELECT id FROM projects WHERE name = '${IDLE}'`)];
  const was = await sql(`SELECT current FROM aliases WHERE project = '${one}'`);
  const phase = (id) => sql(`SELECT phase FROM moves WHERE id = '${id}'`);
  // Taken down, it is routed nowhere, so no server says its move is over. Both are between servers that never were: nothing
  // of either is made. The one nobody can read is first in the team's turn.
  await weft(`abuse takedown ${ONE} --reason unread`, { code: 0 });
  const books = (id, project, at) => `INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, changed_at) SELECT '${id}', team, id, 'production', '${id}_from', '${id}_to', 512, 'booked', 'drain', t, t FROM projects, (SELECT (extract(epoch FROM now()) * 1000)::bigint + ${at} AS t) now WHERE id = '${project}'`;
  await sql(`BEGIN; UPDATE aliases SET current = 'no id' WHERE project = '${one}'; INSERT INTO placements (project, environment, server, memory_mb, placed_at) VALUES ('${idle}', 'production', 'mov_un_idle_from', 512, 0); ${books("mov_un_one", one, 0)}; ${books("mov_un_idle", idle, 1)}; COMMIT`);
  try {
    // A team's turn comes every half minute.
    await until("the move of the app nothing was deployed of to end", async () => (await phase("mov_un_idle")) === "done", { timeout: 75_000 });
    equal(await phase("mov_un_one"), "booked", "the move of the one nobody can read");
  } finally {
    await sql(`UPDATE aliases SET current = '${was}' WHERE project = '${one}'; DELETE FROM moves WHERE id IN ('mov_un_one', 'mov_un_idle')`);
    await weft(`abuse restore ${ONE}`, { code: 0 });
  }
  await weft(`projects delete ${IDLE}`, { code: 0 });
  await answers(ONE, 200);
}, { timeout: 120_000 });
await step("a background job of an app whose production nobody can read waits while the other project's is delivered, and is delivered once it reads", async () => {
  const id = await sql(`SELECT id FROM projects WHERE name = '${ONE}'`);
  const was = await sql(`SELECT current FROM aliases WHERE project = '${id}'`);
  const job = async (name) => (await quietly(() => weft(["--json", "jobs", "list", name], { code: 0 }))).json().jobs[0];
  // Each has one attempt, and a page takes no POST, so the one that is delivered is over: what its app answered is kept.
  const delivered = (name) => until(`the job of ${name} to be delivered`, async () => (await job(name)).last?.status, { timeout: 30_000 });
  await sql(`UPDATE aliases SET current = 'no id' WHERE project = '${id}'`);
  try {
    for (const name of [ONE, WELL]) await weft(["jobs", "enqueue", name, "--path", "/un", "--attempts", "1"], { code: 0 });
    await delivered(WELL);
    const waits = await job(ONE);
    equal([waits.state, waits.attempts], ["waiting", 0], "the job of the one nobody can read, and its attempts");
  } finally {
    await sql(`UPDATE aliases SET current = '${was}' WHERE project = '${id}'`);
  }
  await delivered(ONE);
  equal((await job(ONE)).attempts, 1, "its attempts once it reads");
});
await step("nine background jobs of a project whose only deploy failed wait with their attempts, and hold up no other project's", async () => {
  const name = "un-failed";
  await repo(name, { "index.html": `<h1>${name}</h1>\n` });
  await weft(`projects create ${name} --repo acme/${name}`, { code: 0 });
  await weft(["projects", "update", name, "--build-command", "exit 1"], { code: 0 });
  await weft(`deploy ${name}`, { code: 0 });
  await built(name, { status: "failed" });
  const jobs = async (of) => (await quietly(() => weft(["--json", "jobs", "list", of], { code: 0 }))).json().jobs;
  // One more than a server delivers at once.
  for (let n = 0; n < 9; n += 1) await quietly(() => weft(["jobs", "enqueue", name, "--path", "/un-failed", "--attempts", "1"], { code: 0 }));
  await weft(["jobs", "enqueue", WELL, "--path", "/un-well", "--attempts", "1"], { code: 0 });
  await until(`the job of ${WELL} to be delivered`, async () => (await jobs(WELL)).find((job) => job.path === "/un-well").last?.status, { timeout: 10_000 });
  equal((await jobs(name)).map((job) => `${job.state} ${job.attempts}`), Array(9).fill("waiting 0"), "the jobs of the one with nothing live");
  await weft(`projects delete ${name}`, { code: 0 });
});
await step("a background job of an app whose key nobody can read is not delivered while the other project's is", async () => {
  const id = await sql(`SELECT id FROM projects WHERE name = '${ONE}'`);
  const job = async (name) => (await quietly(() => weft(["--json", "jobs", "list", name], { code: 0 }))).json().jobs[0];
  const turned = () => sql(`UPDATE app_key_given SET generation = -1 - generation WHERE project = '${id}'`);
  await turned();
  try {
    // Due at one moment, so that one claim takes both: alone, the one nobody can read costs nobody anything.
    for (const name of [ONE, WELL]) await weft(["jobs", "enqueue", name, "--path", "/un-key", "--attempts", "1", "--delay", "4"], { code: 0 });
    await sql("UPDATE background_jobs SET due = (SELECT max(due) FROM background_jobs WHERE path = '/un-key') WHERE path = '/un-key'");
    await until(`the job of ${WELL} to be delivered`, async () => { const its = await job(WELL); return its.path === "/un-key" && its.last?.status; }, { timeout: 30_000 });
    // Claimed, as its key is read after that, and never handed out: no answer of its app is kept.
    await until(`the job of ${ONE} to be claimed`, async () => (await job(ONE)).attempts === 1, { timeout: 30_000 });
    equal((await job(ONE)).last ?? null, null, "what the app nobody can read the key of answered");
  } finally {
    await turned();
  }
});
await step("a production nobody can read keeps its name in DNS, and a new project gets one", async () => {
  const resolve = (name) => run("node", [`${TREE}/tools/e2e/resolve.mjs`, hosts[name]]);
  const id = await sql(`SELECT id FROM projects WHERE name = '${ONE}'`);
  const was = await sql(`SELECT current FROM aliases WHERE project = '${id}'`);
  await until("its name to be in DNS", async () => (await resolve(ONE)).code === 0);
  await sql(`UPDATE aliases SET current = 'no id' WHERE project = '${id}'`);
  try {
    await repo(NEW, { "index.html": `<h1>${NEW}</h1>\n` });
    await weft(`projects create ${NEW} --repo acme/${NEW}`, { code: 0 });
    await deploy(NEW);
    hosts[NEW] = await address(NEW);
    await until("the new project's name to be in DNS", async () => (await resolve(NEW)).code === 0);
    equal((await resolve(ONE)).code, 0, "looking up the name of the one nobody can read");
  } finally {
    await sql(`UPDATE aliases SET current = '${was}' WHERE project = '${id}'`);
  }
  await answers(ONE, 200);
  await weft(`projects delete ${NEW}`, { code: 0 });
  await until("the deleted project's name to leave DNS", async () => (await resolve(NEW)).code !== 0, { timeout: 40_000 });
});
await step("a project whose record says nothing of where its code is, is left out of the list and named to the operator", async () => {
  const was = await sql(`SELECT repo FROM projects WHERE name = '${ONE}'`);
  await sql(`UPDATE projects SET repo = 'gitlab:group/sub/thing' WHERE name = '${ONE}'`);
  try {
    const list = await listed();
    includes(list, WELL, "the list of projects");
    lacks(list, ONE, "the list of projects");
    await answers(WELL, 200);
  } finally {
    await sql(`UPDATE projects SET repo = '${was}' WHERE name = '${ONE}'`);
  }
  includes(await listed(), ONE, "and once it can be read again, the list");
});

await step("two people change who may open a project at the same moment, and both changes hold: nobody taken off is back in", async () => {
  const change = (what, who) => quietly(() => api("POST", `/v1/projects/${WELL}/access/${what}`, { body: { who } }));
  const names = async () => JSON.stringify((await quietly(() => api("GET", `/v1/projects/${WELL}/access`))).json());
  const lost = { off: 0, on: 0 };
  for (let n = 0; n < 40; n += 1) {
    equal((await change("allow", `user:un-off-${n}`)).status, 200, "letting somebody in");
    const both = await Promise.all([change("deny", `user:un-off-${n}`), change("allow", `user:un-on-${n}`)]);
    equal(both.map((a) => a.status), [200, 200], "one taken off as another is let in");
    const now = await names();
    if (now.includes(`un-off-${n}"`)) lost.off += 1;
    if (!now.includes(`un-on-${n}"`)) lost.on += 1;
    for (const who of [`user:un-off-${n}`, `user:un-on-${n}`]) await change("deny", who);
  }
  equal(lost, { off: 0, on: 0 }, "of forty taken off, those still let in; of forty let in, those who are not");
});

/** Asks for `count` of something, `at` a time: how many of each answer. */
const many = async (count, ask, at = 8) => {
  const said = {};
  let next = 0;
  await quietly(() => Promise.all(Array.from({ length: at }, async () => { while (next < count) { const { status } = await ask(next++); said[status] = (said[status] ?? 0) + 1; } })));
  return said;
};
await step("a project holds a hundred bypass tokens; one more is refused, saying what to do, and one taken away makes room", async () => {
  const make = () => api("POST", `/v1/projects/${WELL}/bypass-tokens`, { body: { scope: "previews" } });
  const said = await many(110, make);
  write(`of 110 asked for: ${JSON.stringify(said)}`);
  const list = (await quietly(() => weft(`--json bypass list ${WELL}`, { code: 0, max: 1e6 }))).json();
  const tokens = list.tokens ?? list;
  equal(tokens.length, 100, "tokens it has");
  const more = await weft(`bypass create ${WELL}`);
  check(more.code !== 0, "a hundred and first was made");
  // A script held to the project's previews clears up what it made.
  const ci = (await weft(`--json tokens create --name un-ci --project ${WELL}`, { code: 0 })).json().token;
  await weft(["bypass", "revoke", WELL, tokens[0].id], { code: 0, token: ci, as: "an agent's token for its previews" });
  await weft(`bypass create ${WELL}`, { code: 0, short: () => "a token, shown once" });
}, { timeout: 120_000 });
await step("its access policy holds two hundred names, and its share links seven hundred and fifty", async () => {
  await weft(`access allow ${WELL} share-links`, { code: 0 });
  const names = await many(210, (n) => api("POST", `/v1/projects/${WELL}/access/allow`, { body: { who: `user:un-name-${n}` } }), 1);
  write(`of 210 names: ${JSON.stringify(names)}`);
  check((names[200] ?? 0) <= 200, `${names[200]} names were let into one policy`);
  const links = await many(760, () => api("POST", `/v1/projects/${WELL}/share`, { body: { branch: "main", days: "1" } }));
  write(`of 760 links: ${JSON.stringify(links)}`);
  const made = Object.entries(links).filter(([status]) => status.startsWith("2")).reduce((sum, [, count]) => sum + count, 0);
  equal(made, 750, "links that opened something at one time");
  equal(Object.keys(links).filter((status) => Number(status) >= 500).length, 0, "answers that are the control plane's own failure");
  await answers(WELL, 200);
}, { timeout: 200_000 });
// What nobody could read is put right, so that a release that cannot take it lists its projects again.
await sql(`UPDATE projects SET firewall_rules = '', access_grantees = NULL, root_directory = 'web' WHERE name = '${ONE}'`);
for (const name of [ONE, WELL]) await weft(`projects delete ${name}`, { code: 0 });
done();
