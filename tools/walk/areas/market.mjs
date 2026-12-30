// The marketplace (decision 0214) while everything in it is on its way: the same catalog from the CLI, the API, an agent
// and the dashboard, and that nothing is started, linked, backed up or restored by any of them before it is there.
// Covers: crates/*/src/marketplace crates/contracts/src/{catalog_marketplace,site_marketplace_catalog,secret_key}
// Covers: bins/control-plane/src/marketplace_reads
// Covers: bins/control-plane/src/http/{marketplace,secret_key,drain} crates/adapters/postgres/src/marketplace
// Covers: bins/cli/src/{marketplace,args_marketplace,secret_key}
// Covers: web/dashboard/src/{marketplace-catalog,marketplace-delete,marketplace-install,marketplace-page,marketplace-service-card,marketplace-words,use-change}
// Covers: web/sdk/src/{marketplace-operations,marketplace-types} web/dashboard/app/marketplace
// Covers: bins/control-plane/src/secret_keys crates/application/src/server_removal
import { api, area, ask, check, done, equal, includes, lacks, quietly, repo, step, TREE, until, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { agentWith } from "../over-mcp.mjs";
import { database, ownControl } from "../own-control.mjs";
import { newcomer } from "../team.mjs";

area("market", "The marketplace: what there is, and that nothing on its way can be started", { told: true });
const mia = await newcomer("mk-mia");
let templates = [];
const SECRET = "walk-backup-word";
/** Each app's facts, whatever order an answer gives them in. */
const facts = (list) => list.map((one) => Object.entries(one).sort(([a], [b]) => (a < b ? -1 : 1)));

await step("the catalog is the same from the CLI, the API and an agent, each app with its standing", async () => {
  await mia.weft("marketplace catalog", { code: 0 });
  const short = (out) => { const said = JSON.parse(out); return `${(said.templates ?? said).length} templates, the first ${JSON.stringify((said.templates ?? said)[0])}`; };
  const said = (await mia.weft("--json marketplace catalog", { code: 0, short })).json();
  templates = said.templates ?? said;
  check(templates.length > 15, `${templates.length} templates`);
  equal([...new Set(templates.map((t) => t.status ?? t.availability))], ["coming_soon"], "their standings");
  const over = (await api("GET", "/v1/marketplace/catalog", { token: mia.token, who: "mk-mia", short })).json();
  equal(over, said, "the API's catalog");
  const agent = await agentWith(mia.token);
  equal(facts((await agent.call("list_marketplace_catalog")).json()), facts(templates), "the agent's catalog");
  agent.stop();
  equal((await api("GET", "/v1/marketplace/catalog", { token: "" })).status, 401, "the catalog, to nobody");
}, { guarded: true });
await step("nothing on its way is started, by its name or by one there is not, and nothing is left behind", async () => {
  const answers = [];
  for (const { id } of templates) answers.push(await api("POST", "/v1/marketplace/services", { token: mia.token, who: "mk-mia", body: { template: id, name: `mk-${id}`.slice(0, 30) } }));
  equal([...new Set(answers.map((a) => a.status))], [400], "answers to starting each");
  for (const a of answers) includes(a.text, /coming soon|not available/i);
  const ran = await mia.weft(["marketplace", "provision", templates[0].id, "mk-db"]);
  check(ran.code === 3, `it ended ${ran.code}`);
  check((await mia.weft(["marketplace", "provision", "nothing-like-it", "mk-none"])).code !== 0, "a template there is not was started");
  check((await mia.weft(["marketplace", "provision", templates[0].id, "Not A Name"])).code !== 0, "a name that is none was taken");
  await mia.weft("marketplace list", { code: 0 });
  equal((await mia.weft("--json marketplace list", { code: 0 })).json(), [], "services");
  lacks((await mia.weft("activity", { code: 0 })).out, "marketplace", "the activity log");
});
await step("of a service there is not, every command says so and changes nothing", async () => {
  await repo("market", { "index.html": "<h1>market</h1>\n" });
  await mia.weft("projects create market --repo acme/market", { code: 0 });
  for (const words of [["show", "mk-db"], ["link", "mk-db", "market"], ["unlink", "mk-db", "market"], ["backup", "mk-db"], ["backups", "mk-db"], ["restore", "mk-db", "bak_none"]]) await mia.weft(["marketplace", ...words], { code: 5 });
  // Taking away what is not there has nothing to do, and says so.
  includes((await mia.weft(["marketplace", "delete", "mk-db"], { code: 0 })).out, "no marketplace service named mk-db");
  const ran = await mia.weft(["marketplace", "backup-config", "mk-db", "https://s3.walk.example", "eu-central-1", "walk", "AKIAWALK", "--secret-stdin"], { code: 5, input: `${SECRET}\n`, env: { WEFT_BACKUP_SECRET: SECRET } });
  lacks(ran.all, SECRET, "what it said");
  equal((await mia.weft("--json env list market", { code: 0 })).json().length ?? 0, 0, "variables of the project");
}, { guarded: true });
await step("the activity log says of a service deleted that was not there that nothing was done", async () => {
  const lines = async () => (await quietly(() => mia.weft("activity", { code: 0, max: 1e6 }))).out.split("\n").filter((l) => /marketplace.*mk-db/.test(l)).map((l) => l.trim());
  const [line] = (await until("the log to name mk-db", async () => { const had = await lines(); return had.length > 0 && had; }).catch(() => [])) || [];
  write(`the activity log: ${line ?? "nothing of mk-db"}`);
  check(!line || line.includes("(nothing there, not done)"), "it reads as if a service had been deleted");
  check(line, "it says nothing of what was asked");
});
await step("a server a service is on is not removed, and Weft names the service and says how to take its data elsewhere", async () => {
  const { url, psql, gone } = await database("weft_walk_market_server");
  const { start, op } = ownControl(4799);
  const stop = await start("market-server", { WEFT_DATABASE_URL: url });
  try {
    // None can be made yet, so these are rows as a server that called in and its service would leave them.
    await psql(`INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ('srv_walk', 'team_default', '0.0.0', 1, ${Date.now()})`);
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, server, port, sealed_password, created_at) VALUES ('mks_on', 'team_default', 'shop-db', 'neon', 'running', 'srv_walk', 5432, '\\x00', 1)");
    includes((await op("servers remove srv_walk", { code: 6 })).all, "srv_walk runs shop-db, and a service does not move to another server: back it up (`weft marketplace backup shop-db`)", "the refusal");
    await psql("UPDATE servers SET last_seen = 1");
    includes((await op("servers remove srv_walk", { code: 6 })).all, "srv_walk is offline and runs shop-db: if it will not come back, delete shop-db (`weft marketplace delete shop-db --without-backup`)", "the refusal once it is offline");
    lacks((await op("servers list", { code: 0 })).out, "removed", "the server, after both");
    await op("marketplace delete shop-db --without-backup", { code: 0 });
    includes((await op("servers remove srv_walk", { code: 0 })).out, "Removed srv_walk", "what the removal says then");
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("a drain says that the services on the server stay there, and what to do to have one elsewhere, and leaves them as they were", async () => {
  const { url, psql, gone } = await database("weft_walk_market_drain");
  const { start, op } = ownControl(4799);
  const stop = await start("market-drain", { WEFT_DATABASE_URL: url });
  try {
    // Rows, as in the step before: a server that called in, and its services.
    await psql(`INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ('srv_walk', 'team_default', '0.0.0', 1, ${Date.now()})`);
    for (const name of ["shop-db", "cache"]) await psql(`INSERT INTO marketplace_services (id, team, name, template, status, server, port, sealed_password, created_at) VALUES ('mks_${name}', 'team_default', '${name}', 'neon', 'running', 'srv_walk', 5432, '\\x00', 1)`);
    const rows = () => psql("SELECT s::text FROM marketplace_services s ORDER BY name");
    const before = await rows();
    equal((await op("servers drain srv_walk", { code: 0 })).out.trim(), "srv_walk is draining, and runs no apps.\ncache and shop-db stay on srv_walk and go on running: a service does not move. To have one on another server, back it up, delete it once its backup is complete, then provision it there, restore the backup and link it to its apps again.", "what the drain says");
    equal(await rows(), before, "the services, while the server drains");
    includes((await op("servers undrain srv_walk", { code: 0 })).out, "srv_walk takes apps again", "what stopping it says");
    equal(await rows(), before, "the services, once it is stopped");
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("weft secret-key status counts a service's password and its backups' key, sealed under a key that is gone", async () => {
  const { url, psql, gone } = await database("weft_walk_market");
  const { start, op } = ownControl(4799);
  const env = { WEFT_DATABASE_URL: url, WEFT_SECRET_KEY_LOST: "1" };
  await (await start("market", env))();
  // None can be made yet, so these are rows as one would leave them, their secrets sealed by nobody here.
  await psql("INSERT INTO marketplace_services (id, team, name, template, status, sealed_password, created_at) VALUES ('mks_walk', 'team_default', 'db', 'neon', 'running', '\\x00', 1)");
  await psql("INSERT INTO marketplace_backup_config (service, team, endpoint, region, bucket, access_key, sealed_secret, connected_at) VALUES ('mks_walk', 'team_default', 'https://s3.walk.example', 'eu-central-1', 'walk', 'AKIAWALK', '\\x00', 1)");
  const stop = await start("market", env);
  try {
    includes((await op("secret-key status", { code: 0 })).out, "1 service password and 1 backup secret", "what it says is sealed under no key it holds");
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("a service that cannot be backed up is deleted only with --without-backup, and what is lost is said", async () => {
  const { url, psql, gone } = await database("weft_walk_market_gone");
  const { start, op } = ownControl(4799);
  const stop = await start("market-gone", { WEFT_DATABASE_URL: url });
  try {
    // None can be made yet, so these are rows as a server would leave them: one that runs without a bucket for its backups,
    // and one that never ran.
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, port, sealed_password, created_at) VALUES ('mks_ran', 'team_default', 'ran', 'neon', 'running', 5432, '\\x00', 1), ('mks_never', 'team_default', 'never', 'neon', 'failed', NULL, '\\x00', 1)");
    const lost = "It has no complete backup, so all it holds is lost.";
    for (const dry of ["", " --dry-run"]) {
      const refused = await op(`marketplace delete ran${dry}`, { code: 6 });
      for (const said of ["it has no bucket for its backups", "`weft marketplace delete ran --without-backup`", lost]) includes(refused.all, said, "the refusal");
    }
    includes((await op("marketplace delete ran --without-backup --dry-run", { code: 0 })).out, lost, "what the dry run says");
    const shown = (await op("marketplace show ran", { code: 0 })).out;
    includes(shown, "ran (neon) is running", "the service, after all that");
    includes(shown, "Nothing of it is backed up until `weft marketplace backup-config ran` names a bucket", "what it says of a service with no bucket");
    includes((await op("marketplace provision --help", { code: 0 })).out.replace(/\s+/g, " "), "Its data is on one server alone: if that server is lost, only its backups remain", "what is said before one is made");
    includes((await op("marketplace delete ran --without-backup", { code: 0 })).out, lost, "what the delete says");
    lacks((await op("marketplace delete never", { code: 0 })).out, "lost", "what is said of one that never ran");
    equal((await op("--json marketplace list", { code: 0 })).json(), [], "services left");
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("a service is backed up one last time before it is deleted, stays if that fails, and goes once it is complete", async () => {
  const S3 = "http://127.0.0.1:5056";
  const { url, psql, gone } = await database("weft_walk_market_last");
  const { at, start, op } = ownControl(4799);
  const agent = "walk-agent".repeat(4);
  // The password of the row below is sealed under no key, which would keep it from starting again.
  const env = { WEFT_DATABASE_URL: url, WEFT_STORAGE_PRIVATE_ENDPOINTS: "1", WEFT_AGENT_TOKEN: agent, WEFT_SECRET_KEY_LOST: "1" };
  let stop = await start("market-last", env);
  // What its server, which is none here, is told and says.
  const told = async () => (await ask(`${at}/v1/agent/services?server=srv_last`, { headers: { authorization: `Bearer ${agent}` } })).json();
  const says = async (end) => {
    const [{ id, work }] = (await told()).services;
    const word = { server: "srv_last", services: [{ id, state: { is: "running", port: 20001 }, ended: { id: work.id, end } }] };
    const headers = { authorization: `Bearer ${agent}`, "content-type": "application/json" };
    equal((await ask(`${at}/v1/agent/services`, { method: "POST", headers, body: JSON.stringify(word) })).status, 200, "the answer to its server's word");
  };
  try {
    // None can be made yet, so these are rows as a server that runs one would leave them.
    await psql(`INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ('srv_last', 'team_default', '0.0.0', 1, ${Date.now()})`);
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, server, port, sealed_password, created_at) VALUES ('mks_last', 'team_default', 'last', 'neon', 'running', 'srv_last', 20001, '\\x00', 1)");
    await ask(`${S3}/walk-last`, { method: "PUT" });
    await op(["storage", "connect", "--endpoint", S3, "--region", "us-east-1", "--bucket", "walk-last", "--access-key-id", "walk-key"], { stdin: "walk-secret\n", code: 0 });
    await op("marketplace backup-config last --own-bucket", { code: 0 });
    includes((await op("marketplace delete last --dry-run", { code: 0 })).out, "Would back up last to walk-last first.", "what the dry run says");
    const first = (await op("marketplace delete last", { code: 0 })).out;
    check(/^Backing up last to walk-last first \(bak_\w+\)\. It is deleted once that is complete, and stays if it fails\.$/.test(first.trim()), first);
    equal((await op("marketplace delete last", { code: 0 })).out, first, "what asking again says");
    includes((await op("marketplace show last", { code: 0 })).out, "deleted once this last backup is complete", "the service, while it waits");
    await says({ how: "failed", why: "the bucket is full" });
    includes((await op("marketplace show last", { code: 0 })).out, "not deleted, as its last backup failed: the bucket is full", "the service, once that failed");
    await op("marketplace delete last", { code: 0 });
    await stop();
    stop = await start("market-last", env);
    equal((await told()).deleted ?? [], [], "what its server is to remove before the backup is complete");
    await says({ how: "backed_up", bytes: 42, sha256: "a".repeat(64) });
    equal((await op("--json marketplace list", { code: 0 })).json(), [], "services left");
    equal((await told()).deleted, ["mks_last"], "what its server is to remove");
    const log = (await op("activity", { code: 0 })).out;
    for (const said of ["began its last backup, not deleted yet", "did not delete the marketplace service last", "deleted the marketplace service last"]) includes(log, said, "the activity log");
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("a service says which server it runs on, and since when nothing is known of it while that server is offline, and why it is stopped", async () => {
  const { url, psql, gone } = await database("weft_walk_market_silent");
  const { start, op } = ownControl(4799);
  const stop = await start("market-silent", { WEFT_DATABASE_URL: url });
  try {
    // None can be made yet, so these are rows as a server that ran one would leave them, and called last in 2020.
    await psql("INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ('srv_silent', 'team_default', '0.1.0', 1, 1577836800000)");
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, server, port, sealed_password, created_at) VALUES ('mks_silent', 'team_default', 'silent', 'neon', 'running', 'srv_silent', 5432, '\\x00', 1)");
    const said = "running on srv_silent (offline: nothing is known of it since 2020-01-01 00:00 UTC)";
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, server, port, detail, sealed_password, created_at) VALUES ('mks_full', 'team_default', 'full', 'neon', 'stopped', 'srv_silent', 5433, 'it was filling its disk. Its data is kept.', '\\x00', 1)");
    includes((await op("marketplace show full", { code: 0 })).out, "it was filling its disk. Its data is kept.", "why it is stopped");
    for (const words of ["list", "show silent"]) includes((await op(`marketplace ${words}`, { code: 0 })).out, said, `marketplace ${words}`);
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("a service is backed up to the bucket its team has connected with no key given again, and not once the team has another", async () => {
  const S3 = "http://127.0.0.1:5056";
  const { url, psql, gone } = await database("weft_walk_market_own");
  const { start, op } = ownControl(4799);
  const stop = await start("market-own", { WEFT_DATABASE_URL: url, WEFT_STORAGE_PRIVATE_ENDPOINTS: "1" });
  const connect = async (bucket) => {
    await ask(`${S3}/${bucket}`, { method: "PUT" });
    await op(["storage", "connect", "--endpoint", S3, "--region", "us-east-1", "--bucket", bucket, "--access-key-id", "walk-key"], { stdin: "walk-secret\n", code: 0 });
  };
  try {
    // None can be made yet, so this is a row as a server that runs one would leave it.
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, port, sealed_password, created_at) VALUES ('mks_own', 'team_default', 'own-db', 'neon', 'running', 5432, '\\x00', 1)");
    includes((await op("marketplace backup-config own-db --own-bucket", { code: 6 })).all, "connect one with `weft storage connect`", "the refusal without a bucket");
    await connect("walk-own");
    const set = await op("marketplace backup-config own-db --own-bucket", { code: 0 });
    includes(set.out, "to the team's own bucket, walk-own", "what it says");
    lacks(set.all, "walk-key", "what it says");
    equal(await psql("SELECT own_bucket, access_key = '', length(sealed_secret) > 0 FROM marketplace_backup_config"), "t|t|t", "what is kept of the key: none, and a sealed empty text the release before can open");
    lacks((await op("marketplace show own-db", { code: 0 })).out, "bucket changed", "what the service says before");
    await connect("walk-another");
    includes((await op("marketplace show own-db", { code: 0 })).out, "The team's bucket changed, so nothing is backed up", "what the service says once the team has another");
    includes((await op("marketplace backup own-db", { code: 6 })).all, "the team's bucket changed: the service's backups go to walk-own/weft", "the refusal once the team has another");
    await op("marketplace backup-config own-db --own-bucket", { code: 0 });
    includes((await op("marketplace backup own-db", { code: 0 })).out, "Started backup", "a backup once it is pointed there");
  } finally {
    await stop();
    await gone();
  }
}, { guarded: true });
await step("an agent asks for each of them over MCP and is told the same, and one held to a project may not ask", async () => {
  const agent = await agentWith(mia.token);
  equal((await agent.call("list_marketplace_services")).json(), [], "services");
  const asked = [
    ["provision_marketplace_service", { template: templates[0].id, name: "mk-db" }],
    ["get_marketplace_service", { service: "mk-db" }],
    ["link_marketplace_service", { service: "mk-db", project: "market" }],
    ["unlink_marketplace_service", { service: "mk-db", project: "market" }],
    ["configure_marketplace_backup", { service: "mk-db", endpoint: "https://s3.walk.example", region: "eu-central-1", bucket: "walk", access_key: "AKIAWALK", secret: SECRET }],
    ["backup_marketplace_service", { service: "mk-db" }],
    ["list_marketplace_backups", { service: "mk-db" }],
    ["restore_marketplace_service", { service: "mk-db", backup: "bak_none" }],
  ];
  for (const [tool, args] of asked) {
    const said = await agent.call(tool, args);
    check(said.error, `${tool} was done`);
    includes(said.text, tool.startsWith("provision") ? "(invalid_input)" : "(not_found)", tool);
    lacks(said.text, SECRET, tool);
  }
  equal((await agent.call("delete_marketplace_service", { service: "mk-db" })).json().deleted, false, "whether anything was deleted");
  agent.stop();
  const made = (await mia.weft(["--json", "tokens", "create", "--name", "held", "--project", "market"], { code: 0 })).json();
  const held = made.token ?? made.secret;
  check(held, `no token in ${Object.keys(made)}`);
  for (const [method, at] of [["GET", "/v1/marketplace/services"], ["DELETE", "/v1/marketplace/services/mk-db"]]) equal((await api(method, at, { token: held, who: "an agent held to market" })).status, 403, `${method} ${at}`);
}, { guarded: true });
await step("from Projects a person reaches the marketplace, sees what is on its way and is offered nothing to press, at 1280 and at 375", async () => {
  const page = await person();
  await signIn(page, "mk-mia");
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Marketplace", exact: true }).click();
  await page.getByRole("heading", { name: "Marketplace", level: 1 }).waitFor();
  await settled(page);
  const said = await words(page);
  for (const { name } of templates) includes(said, name, "the page");
  const main = page.locator("main");
  write(`its buttons and links: ${JSON.stringify(await main.locator("button, a").allInnerTexts())}`);
  equal(await main.getByRole("button", { name: /provision|start|install/i }).count(), 0, "buttons that would start one");
  await shot(page, "market-1280");
  await page.setViewportSize({ width: 375, height: 812 });
  await settled(page);
  equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
  await shot(page, "market-375");
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
});
await step("the dashboard deletes a service that cannot be backed up only once a box is ticked, and says what is lost, at 1280 and at 375", async () => {
  const { url, psql, gone } = await database("weft_walk_market_screen");
  const own = ownControl(4799);
  const stop = await own.start("market-screen", { WEFT_DATABASE_URL: url, WEFT_OPEN_SIGN_UP: "1", WEFT_DASHBOARD_DIR: `${TREE}/web/dashboard/out` });
  const page = await person();
  try {
    await signIn(page, "mk-screen", { at: `${own.at}/` });
    // None can be made yet, so this is a row as a server that runs one without a bucket for its backups would leave it.
    await psql("INSERT INTO marketplace_services (id, team, name, template, status, port, sealed_password, created_at) SELECT 'mks_screen', team, 'ran', 'neon', 'running', 5432, '\\x00', 1 FROM teams_founded");
    await page.goto(`${own.at}/marketplace/`);
    await page.getByRole("button", { name: "Delete ran" }).click();
    const dialog = page.getByRole("alertdialog");
    const box = dialog.getByRole("checkbox", { name: "Delete it without a last backup" });
    const remove = dialog.getByRole("button", { name: "Delete ran" });
    includes(await dialog.innerText(), "If the backup fails, nothing is deleted.", "the dialog as it opens");
    equal(await box.isChecked(), false, "whether the box is ticked as it opens");
    await dialog.getByLabel("Type ran to confirm").fill("ran");
    await remove.click();
    await dialog.getByRole("alert").filter({ hasText: "it has no bucket for its backups" }).waitFor();
    await box.click();
    // The whole text: the refusal ends with the same sentence.
    await dialog.getByText("It has no complete backup, so all it holds is lost.", { exact: true }).waitFor();
    equal(await dialog.getByRole("alert").count(), 0, "refusals on screen once the box is ticked");
    for (const width of [1280, 375]) {
      await page.setViewportSize({ width, height: 812 });
      equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
      await shot(page, `market-delete-${width}`);
    }
    equal(await psql("SELECT count(*) FROM marketplace_services"), "1", "services, until it is said a second time");
    await remove.click();
    await page.getByText("None yet.").waitFor();
    equal(await psql("SELECT count(*) FROM marketplace_services"), "0", "services left");
    // The refusal is the one thing that may go wrong in it.
    equal(page.met.filter((met) => !/\b409\b/.test(met)), [], "what else went wrong in the browser");
  } finally {
    await page.context().close();
    await stop();
    await gone();
  }
}, { guarded: true, timeout: 60_000 });
await close();
done();
