// A project's variables: set, listed, pulled, copied, imported from Vercel, mailed encrypted, and on a developer's
// machine with `weft link` and `weft dev`; and how the CLI answers a mistake.
// Covers: crates/*/src/{env,import} crates/contracts/src/catalog_env
// Covers: crates/application/src/{env_edit,env_vars,import_plan,build_env}
// Covers: bins/control-plane/src/http/{env,env_export,import} bins/control-plane/src/importer
// Covers: crates/adapters/postgres/src/env crates/domain/src/{dotenv,vercel_env} bins/agent/src/{env_files,vercel_vars}
// Covers: bins/cli/src/{dev,dev_command,link,import_words,deploy_words,output_env,args_project}
// Covers: web/dashboard/src/{variables,variable-row,variable-words,set-variable,copy-variables,export-variables}
// Covers: web/dashboard/src/import-vercel web/sdk/src/env-types crates/adapters/vercel tools/e2e/vercel.mjs
import fs from "node:fs";
import { spawn } from "node:child_process";
import { area, ask, api, built, check, CP, deploy, deployFolder, deployments, done, equal, git, hostOf, includes, lacks, operator, quietly, repo, run, SCRATCH, serves, step, until, visit, W, weft, write, E } from "../lib.mjs";
import { confirm, mail, mails } from "../mail.mjs";

area("env", "A project's variables");
const server = `
const http = require("http");
const shown = ["GREETING", "BUILD_ONLY", "FROM_FILE", "PLAIN", "MULTI", "VERCEL_ENV", "VERCEL_GIT_COMMIT_REF", "VERCEL_PROJECT_PRODUCTION_URL"];
http.createServer((req, res) => res.end(JSON.stringify(Object.fromEntries(shown.map((k) => [k, process.env[k] ?? null])), null, 1) + "\\n")).listen(process.env.PORT);
`;
const files = {
  "package.json": { name: "vars", private: true, scripts: { start: "node server.js", dev: "node server.js", build: "node -e \"require('fs').writeFileSync('built.json', JSON.stringify({ B: process.env.BUILD_ONLY, F: process.env.FROM_FILE, CI: process.env.CI }))\" && cat built.json" } },
  "server.js": server,
  "vercel.json": { env: { FROM_FILE: "run", GREETING: "from the file" }, build: { env: { BUILD_ONLY: "build" } } },
};
await repo("vars", files);
const P = "vars";
let host;
const values = async (environment) => (await weft(["--json", "env", "pull", P, "--environment", environment], { code: 0 })).json().values;

await step("variables are set for production, previews or both, from the command line or its input, and listed without their values", async () => {
  await weft("projects create vars --repo acme/vars", { code: 0 });
  await weft("env list vars", { code: 0 });
  await weft(["env", "set", P, "PLAIN", "in production", "--environment", "production"], { code: 0 });
  await weft(["env", "set", P, "PLAIN", "in previews", "--environment", "preview"], { code: 0 });
  await weft(["env", "set", P, "MULTI"], { code: 0, stdin: "line one\nline two with $HOME and \"quotes\"" });
  await weft(["env", "set", P, "SECRET", "sk-do-not-show"], { code: 0 });
  const list = await weft("env list vars", { code: 0 });
  lacks(list.out, /sk-do-not-show|in production|line one/, "the list");
  await weft(["env", "set", P, "1BAD", "x"], { code: 3 });
  await weft(["env", "set", P, "OK_NAME", "x", "--environment", "staging"], { code: 3 });
});
await step("the running app gets them, with vercel.json's own beneath, and the build gets the build's", async () => {
  await deploy(P);
  host = hostOf((await weft("--json projects get vars", { code: 0 })).json().url ?? `http://${host}`);
  const seen = (await serves(host, "/", (a) => a.status === 200)).json();
  equal([seen.PLAIN, seen.GREETING, seen.FROM_FILE, seen.BUILD_ONLY], ["in production", "from the file", "run", null], "what the app sees");
  equal(seen.MULTI, 'line one\nline two with $HOME and "quotes"', "a value of two lines");
  const one = await built(P);
  const log = await weft(["deployments", "logs", P, one.id], { code: 0, max: 1e6 });
  includes(log.out, '"B":"build"', "the build's output");
  lacks(log.out, '"F":"run"', "the build's output");
});
await step("changing a variable says what it would deploy again, then does, and the app has the new value", async () => {
  const before = (await deployments(P)).length;
  await weft(["env", "set", P, "GREETING", "hello", "--dry-run"], { code: 0 });
  equal((await deployments(P)).length, before, "deployments after a dry run");
  await weft(["env", "set", P, "GREETING", "hello"], { code: 0 });
  await serves(host, "/", (a) => a.json().GREETING === "hello", { timeout: 90_000 });
  equal((await deployments(P)).length, before + 1, "deployments after the change");
  await weft(["env", "set", P, "GREETING", "later", "--no-redeploy"], { code: 0 });
  equal((await deployments(P)).length, before + 1, "deployments after a change with --no-redeploy");
  equal((await visit(host, "/")).json().GREETING, "hello", "what runs keeps its value");
});
await step("env pull writes a .env a shell reads back to the same values", async () => {
  const pulled = await weft(["env", "pull", P, "--environment", "production"], { code: 0 });
  const folder = `${SCRATCH}/env-pull`;
  fs.mkdirSync(folder, { recursive: true });
  fs.writeFileSync(`${folder}/.env`, pulled.out);
  const read = await quietly(() => run("bash", ["-c", 'set -a; . ./.env; printf "%s|%s" "$PLAIN" "$SECRET"'], { cwd: folder }));
  equal(read.out, "in production|sk-do-not-show", "what a shell reads");
  includes((await weft(["env", "pull", P, "--environment", "preview"], { code: 0 })).out, "in previews");
});
await step("a variable is removed, and removing it again changes nothing", async () => {
  await weft(["env", "unset", P, "PLAIN", "--dry-run"], { code: 0 });
  check("PLAIN" in (await values("production")), "a dry run removed it");
  await weft(["env", "unset", P, "PLAIN", "--no-redeploy"], { code: 0 });
  check(!("PLAIN" in (await values("production"))), "it is still there");
  await weft(["env", "unset", P, "PLAIN", "--no-redeploy"]);
});
await step("copy-from copies another project's variables, keeping what is there unless told to overwrite", async () => {
  await weft("projects create vars2 --repo acme/vars", { code: 0 });
  await weft(["env", "set", "vars2", "GREETING", "its own"], { code: 0 });
  await weft("env copy-from vars2 --from vars --environment production --dry-run", { code: 0 });
  await weft("env copy-from vars2 --from vars --environment production --keys GREETING,SECRET", { code: 0 });
  const got = (await weft("--json env pull vars2 --environment production", { code: 0 })).json().values;
  equal([got.GREETING, got.SECRET], ["its own", "sk-do-not-show"], "after a copy");
  await weft("env copy-from vars2 --from vars --environment production --overwrite", { code: 0 });
  equal((await weft("--json env pull vars2 --environment production", { code: 0 })).json().values.GREETING, "later", "after a copy with --overwrite");
  await weft("env copy-from vars2 --from nowhere --environment production", { code: 5 });
});
await step("env export mails the file encrypted and says the key once: the two together, and neither alone, give the values", async () => {
  const address = "env@walk.example";
  const early = await weft("env export vars --environment production");
  write(`before an address is confirmed: exit ${early.code}`);
  await weft(["alerts", "add", address], { code: 0 });
  await confirm(address);
  const soon = await weft("env export vars --environment production", { code: 3 });
  includes(soon.all, "confirmed at least 12 hours ago", "why an address confirmed just now is mailed no export");
  // As one confirmed the day before.
  await quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", `UPDATE alert_addresses SET confirmed_at = confirmed_at - 86400000 WHERE address = '${address}'`], { code: 0 }));
  write("a day later:");
  const exported = (await weft("--json env export vars --environment production", { code: 0 })).json();
  equal(Object.keys(exported).sort(), ["decrypt_command", "filename", "key", "sent_to_masked_email", "variable_count"], "what it answers");
  const sent = await mail(address, (m) => /encrypted env/i.test(m.subject));
  lacks(sent.text, exported.key, "the mail");
  lacks(sent.text, "sk-do-not-show", "the mail");
  const block = /-----BEGIN WEFT ENV ENC-----\s+([\s\S]+?)\s+-----END/.exec(sent.text)[1];
  const folder = `${SCRATCH}/env-export`;
  fs.mkdirSync(folder, { recursive: true });
  fs.writeFileSync(`${folder}/${exported.filename}`, Buffer.from(block, "base64"));
  const opened = await quietly(() => run("bash", ["-c", exported.decrypt_command], { cwd: folder }));
  equal(opened.code, 0, `the command it gives (${opened.err.slice(0, 200)})`);
  const text = opened.out + fs.readdirSync(folder).filter((n) => n !== exported.filename).map((n) => fs.readFileSync(`${folder}/${n}`, "utf8")).join("");
  includes(text, "SECRET=sk-do-not-show", "what it opens to");
  write("the mail and the key together open to the variables");
});
await step("a Vercel project moves in with its repository, variables, domain and build settings, and is served", async () => {
  await weft("import vercel storefront", { code: 4, env: { VERCEL_TOKEN: "bad-token" } });
  await weft("import vercel nothing-here", { code: 5, env: { VERCEL_TOKEN: "good-token" } });
  await weft("import vercel loose", { code: 3, env: { VERCEL_TOKEN: "good-token" } });
  const ran = await weft("import vercel storefront", { code: 0, env: { VERCEL_TOKEN: "good-token" } });
  includes(ran.out, "API_SECRET", "what it could not carry over");
  await weft("env list storefront", { code: 0 });
  await deploy("storefront");
  const at = hostOf((await weft("--json projects get storefront", { code: 0 })).json().url);
  includes((await serves(at, "/cart", (a) => a.status === 200)).text, "greeting=from-vercel");
  includes((await serves("www.storefront.example", "/cart", (a) => a.status === 200)).text, "greeting=from-vercel");
  await weft("import vercel storefront", { code: 0, env: { VERCEL_TOKEN: "good-token" } });
}, { timeout: 180_000 });
await step("what is said to deploy a folder's production again names the folder, and following it keeps the app", async () => {
  const folder = `${E}/work/storefront-folder`;
  fs.rmSync(folder, { recursive: true, force: true });
  await git(E, "clone", "-q", `${E}/git/acme/shop.git`, folder);
  fs.writeFileSync(`${folder}/server.js`, fs.readFileSync(`${folder}/server.js`, "utf8").replaceAll('"v1"', '"from my laptop"'));
  await deployFolder("storefront", folder);
  const again = "`weft deploy storefront --folder <folder>`";
  const imported = await weft("import vercel storefront", { code: 0, env: { VERCEL_TOKEN: "good-token" } });
  includes(imported.out, `Deploy again, so production has the variables imported: ${again}`);
  const rotated = await weft("app-key rotate storefront", { code: 0 });
  includes(rotated.out, `Until production is deployed again (${again}), its app's key is refused.`);
  await deployFolder("storefront", folder);
  await serves("www.storefront.example", "/cart", (a) => a.text.includes("from my laptop"));
  includes((await weft("app-key show storefront", { code: 0 })).out, "holds the key now in use");
}, { timeout: 180_000 });
await step("weft link finds the project from a checkout's remote, and commands there need no name", async () => {
  const folder = `${E}/work/vars-checkout`;
  fs.rmSync(folder, { recursive: true, force: true });
  await git(E, "clone", "-q", `${E}/git/acme/vars.git`, folder);
  await git(folder, "remote", "set-url", "origin", "git@github.com:acme/vars.git");
  const linked = await weft("link vars", { code: 0, cwd: folder });
  includes(linked.out, "vars");
  await weft("env list", { code: 0, cwd: folder });
  await weft("deploy --dry-run", { code: 0, cwd: folder });
});
await step("weft dev runs the app on this machine with its preview variables, at its preview's name", async () => {
  const folder = `${E}/work/vars-checkout`;
  const child = spawn(W, ["dev"], { cwd: folder, env: { ...process.env, PWD: folder, WEFT_API_URL: CP, WEFT_TOKEN: operator(), WEFT_CONFIG_DIR: `${SCRATCH}/no-config` }, detached: true });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  child.stderr.on("data", (d) => (out += d));
  try {
    const said = await until("weft dev to say where", async () => /http:\/\/\S+localhost\S*/.exec(out)?.[0].replace(/[,:.]$/, ""), { timeout: 20_000 });
    const at = new URL(said);
    const answer = await until("the app to answer", async () => {
      const got = await ask(`http://127.0.0.1:${at.port || 80}/`, { host: at.host });
      return got.status === 200 && got;
    }, { timeout: 20_000 });
    write(`weft dev: ${out.split("\n").find((l) => l.includes("runs at"))?.replace(/localhost:\d+/, "localhost:<port>")}\nit answers ${answer.text}`);
    equal(answer.json().GREETING, "later", "its variable");
  } finally {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {}
  }
});
await step("the CLI says what is wrong with a mistake, with an exit code a script can branch on", async () => {
  await weft("frobnicate", { code: 2 });
  await weft("projects get nowhere", { code: 5 });
  await weft("projects create vars --repo acme/vars", { code: 6 });
  await weft(["projects", "create", "Bad Name!", "--repo", "acme/vars"], { code: 3 });
  await weft("projects create other --repo not-a-repo", { code: 3 });
  await weft("projects list", { code: 4, token: "not-a-token" });
  await weft("projects list", { code: 7, api: "http://127.0.0.1:9" });
  const json = await weft("--json projects get nowhere", { code: 5 });
  check(JSON.parse(json.out), "errors as JSON");
});
await step("a project deleted from the CLI stops being served, and its name is free again", async () => {
  await weft("projects create vars3 --repo acme/vars", { code: 0 });
  await deploy("vars3");
  const at = hostOf((await weft("--json projects get vars3", { code: 0 })).json().url);
  await serves(at, "/", (a) => a.status === 200);
  await weft("projects delete vars3", { code: 0 });
  await serves(at, "/", (a) => a.status === 404);
  await weft("projects get vars3", { code: 5 });
  await weft("projects create vars3 --repo acme/vars", { code: 0 });
  await weft("projects delete vars3", { code: 0 });
});
await step("a step that fails on purpose, to be taken back: does the walk of a draft say so", async () => {
  check(false, "it fails on purpose");
});
done();
