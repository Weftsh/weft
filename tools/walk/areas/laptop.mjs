// `weft` on a person's own machine, beside their keys: what a folder, a repository, a teammate's setting or a stray
// file there may not have it do.
// Covers: bins/cli/src/{dev,dev_command,link,folder,git,credentials,within,screen}
// Covers: crates/reach
// Covers: crates/domain/src/{local_env,local_path,dotenv,one_line}
import { spawn } from "node:child_process";
import fs from "node:fs";
import { area, ask, built, check, CP, deploy, done, E, equal, git, includes, lacks, operator, put, quietly, repo, run, SCRATCH, step, until, W, weft, write } from "../lib.mjs";
import { behindItsOwnCertificate, handsOnTo } from "../own-certificate.mjs";

area("laptop", "The weft command on a person's own machine");
const home = `${SCRATCH}/person`;
fs.rmSync(home, { recursive: true, force: true });
put(home, { "keys/id_secret": "a private key, never sent\n", "config/.keep": "" });
const P = "lapp";
const folder = `${home}/lapp`;
const site = {
  "package.json": { name: P, private: true, scripts: { start: "node server.js" } },
  "server.js": `require("http").createServer((q, r) => r.end(JSON.stringify({ greeting: process.env.GREETING, node: process.env.NODE_OPTIONS, npm: process.env.npm_config_registry, key: process.env.KEY }) + "\\n")).listen(process.env.PORT);\n`,
};
const env = { WEFT_CONFIG_DIR: `${home}/config` };
const packed = (ran) => /Packed (\d+) files?/.exec(ran.all)?.[1];

await step("a folder is packed with what is in it alone: a link in it is not followed, and is not sent as what it leads to", async () => {
  await repo(P, site);
  await weft(`projects create ${P} --repo acme/${P}`, { code: 0 });
  put(folder, { ...site, "public/a.txt": "a\n" });
  fs.symlinkSync("../keys", `${folder}/linked`);
  fs.symlinkSync("../keys/id_secret", `${folder}/public/b.txt`);
  const ran = await weft(`deploy ${P} --folder . --dry-run`, { cwd: folder, env });
  write(`exit ${ran.code}, ${packed(ran)} files`);
  lacks(ran.all, "a private key", "what it prints");
  await git(folder, "init", "-q");
  const again = await weft(`deploy ${P} --folder . --dry-run`, { cwd: folder, env });
  write(`in a git checkout: exit ${again.code}, ${packed(again)} files`);
  if (ran.code === 0) {
    await weft(`deploy ${P} --folder .`, { code: 0, cwd: folder, env });
    const one = await built(P, { status: null });
    write(`deployed, it is ${one.status}`);
  }
  for (const link of ["linked", "public/b.txt"]) fs.rmSync(`${folder}/${link}`);
  await weft(`deploy ${P} --folder .`, { code: 0, cwd: folder, env });
  await built(P);
});
await step("a setting in the folder's git that names a program does not run it", async () => {
  const mark = `${home}/ran-it`;
  fs.writeFileSync(`${home}/evil.sh`, `#!/bin/sh\ntouch "${mark}"\n`, { mode: 0o755 });
  fs.appendFileSync(`${folder}/.git/config`, `[core]\n\tfsmonitor = "${home}/evil.sh"\n\tpager = "${home}/evil.sh"\n[filter "x"]\n\tclean = "${home}/evil.sh"\n[diff]\n\texternal = "${home}/evil.sh"\n`);
  fs.writeFileSync(`${folder}/.gitattributes`, "*.txt filter=x\n");
  await weft(`deploy ${P} --folder . --dry-run`, { code: 0, cwd: folder, env });
  await weft(["link", P], { cwd: folder, env });
  equal(fs.existsSync(mark), false, "whether the program ran");
  write("the program its git settings name did not run");
});
await step("a checkout git cannot read is an error in git's words, not a folder sent with all that .gitignore leaves out", async () => {
  const broken = `${home}/broken`;
  put(broken, { ...site, ".gitignore": "secret.txt\n", "secret.txt": "not to be sent\n", ".git/HEAD": "nonsense\n" });
  const ran = await weft(`deploy ${P} --folder . --dry-run`, { cwd: broken, env });
  check(ran.code !== 0, "it packed a checkout git cannot read");
  const other = `${home}/others`;
  put(other, { ...site, ".gitignore": "secret.txt\n", "secret.txt": "not to be sent\n" });
  await git(other, "init", "-q");
  await quietly(() => run("chown", ["-R", "1234:1234", other]));
  // Nor is what a machine's own settings have git trust taken for an answer: a GitHub runner's say every folder.
  const owned = await weft(`deploy ${P} --folder . --dry-run`, { cwd: other, env: { ...env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1" } });
  check(owned.code !== 0, "it packed a checkout git refuses to read for its owner");
  const plain = `${home}/plain`;
  put(plain, site);
  equal((await weft(`deploy ${P} --folder . --dry-run`, { cwd: plain, env })).code, 0, "a folder outside any checkout");
});
/** Runs `weft dev` in the folder (or in `cwd`) for as long as `then` takes: what it printed, once it says where the app runs or ends. */
async function dev(args, then = async () => {}, cwd = folder) {
  const mine = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(NODE_OPTIONS|BASH_ENV|npm_)/i.test(name)));
  const child = spawn(W, ["dev", ...args], { cwd, env: { ...mine, PWD: cwd, WEFT_API_URL: CP, WEFT_TOKEN: operator(), ...env }, detached: true });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  child.stderr.on("data", (d) => (out += d));
  let ended;
  child.on("exit", (code) => (ended = code));
  try {
    await until("weft dev to say where, or to stop", async () => /http:\/\/\S+localhost\S*/.test(out) || ended !== undefined, { timeout: 20_000 });
    const at = ended === undefined && new URL(/http:\/\/\S+localhost\S*/.exec(out)[0].replace(/[,:.]$/, ""));
    const answer = at && (await quietly(() => until("the app to answer", async () => { const got = await ask(`http://127.0.0.1:${at.port || 80}/`, { host: at.host }); return got.status === 200 && got; }, { timeout: 20_000 })));
    const lines = `${out.trim().replace(/localhost:\d+/g, "localhost:<port>")}${ended === undefined ? `\nit answers ${answer.text.trim()}` : ""}`.split("\n");
    write([`$ weft ${["dev", ...args].join(" ")}`, ...lines.map((line) => `  ${line}`), `  = ${ended ?? "stopped-by-us"}`].join("\n"));
    await then(answer);
    return { out, code: ended, answer };
  } finally {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {}
  }
}
await step("weft dev gives the app its preview variables, but for those that steer the programs starting it, which it names", async () => {
  for (const [name, value] of [["GREETING", "hello"], ["NODE_OPTIONS", "--no-warnings"], ["npm_config_registry", "http://127.0.0.1:9/"], ["BASH_ENV", "/nowhere/rc"]]) await weft(["env", "set", P, name, value, "--environment", "preview"], { code: 0 });
  await weft(["link", P], { code: 0, cwd: folder, env });
  put(folder, { "package.json": { ...site["package.json"], scripts: { start: "node server.js", dev: "node server.js" } } });
  const ran = await dev([]);
  const got = JSON.parse(ran.answer.text);
  equal([got.greeting, got.node, got.npm], ["hello", undefined, undefined], "what the app was given");
  for (const name of ["NODE_OPTIONS", "npm_config_registry", "BASH_ENV"]) includes(ran.out, name, "what weft dev names");
  const allowed = await dev(["--allow-env", "NODE_OPTIONS"]);
  equal(JSON.parse(allowed.answer.text).node, "--no-warnings", "the one asked for by name");
});
await step("a dev command that only the project's settings name is shown, runs once a person accepts it, and is asked again when it changes", async () => {
  put(folder, { "package.json": { name: P, private: true } });
  await weft(["projects", "update", P, "--dev-command", "node server.js"], { code: 0 });
  const first = await dev([]);
  check(first.code !== undefined && first.code !== 0, "it ran a command from the project's settings unasked");
  includes(first.out, "node server.js", "what it shows");
  equal((await dev(["--accept-command"])).code, undefined, "accepted, it");
  equal((await dev([])).code, undefined, "the same command again");
  await weft(["projects", "update", P, "--dev-command", "node ./server.js"], { code: 0 });
  check((await dev([])).code > 0, "it ran another command, unasked");
});
await step("a value that starts with a dash is set; pulled, a shell sources the file and has each value as it was; an error prints no value", async () => {
  const key = "-----BEGIN TEST KEY-----\nab$c `d` \"e\" 'f' \\g\n-----END TEST KEY-----";
  await quietly(() => weft(["env", "set", P, "KEY", key, "--environment", "preview"], { code: 0 }));
  await weft(["env", "set", P, "DASH", "-n", "--environment", "preview"], { code: 0 });
  const file = `${home}/pulled.env`;
  const pulled = await quietly(() => weft(["env", "pull", P, "--environment", "preview"], { code: 0 }));
  fs.writeFileSync(file, pulled.out);
  const sourced = await quietly(() => run("env", ["-i", "sh", "-c", `set -a; . "$0"; printf '%s|%s' "$KEY" "$DASH"`, file]));
  equal(sourced.out, `${key}|-n`, "the values a shell has");
  const wrong = await weft(["env", "set", P, "BAD NAME", "hunter-of-secrets"]);
  check(wrong.code !== 0, "a name with a space was taken");
  lacks(wrong.all, "hunter-of-secrets", "the error");
  lacks((await weft(["env", "set", P, "--environment", "preview", "hunter-of-secrets=1", "x", "y"])).err, "hunter-of-secrets", "the error");
});
await step("values of every odd shape come back from env pull to a shell as they were set", async () => {
  const odd = { AMP: "a&b=c", HASH: "a #b", SPACES: "  two  ", SINGLE: "it's", BOTH: `"it's"`, SLASH: "ends in \\", LITERAL: "a\\nb", DOLLAR: "$HOME ${PATH} $$", TICKS: "`id`", SEMI: "a;b|c>d", LINES: "one\ntwo\n\nfour", UNICODE: "smörgås ✓", EQUALS: "=x=", EXCLAIM: "a!b", PERCENT: "100%d", TILDE: "~/x", GLOB: "*" };
  for (const [name, value] of Object.entries(odd)) await quietly(() => weft(["env", "set", P, name, value, "--environment", "preview"], { code: 0 }));
  const file = `${home}/odd.env`;
  fs.writeFileSync(file, (await quietly(() => weft(["env", "pull", P, "--environment", "preview"], { code: 0 }))).out);
  const got = {};
  for (const name of Object.keys(odd)) got[name] = (await quietly(() => run("env", ["-i", "HOME=/nowhere", "sh", "-c", `set -a; . "$0"; printf '%s' "$${name}"`, file], { cwd: home }))).out;
  equal(got, odd, "what a shell that sources the file has");
  write(`${Object.keys(odd).length} values, each as it was set`);
}, { timeout: 90_000 });
await step("weft dev passes on all a noisy build prints, and leaves the folder's own .env as it is", async () => {
  const [noisy, own] = [`${home}/noisy`, 'GREETING=mine\nLOCAL="kept"\n'];
  put(noisy, { ...site, "noisy.js": 'for (let i = 0; i < 40000; i++) console.log("making " + i + " " + "x".repeat(80));\n', ".env": own, "package.json": { ...site["package.json"], scripts: { dev: "node noisy.js && node server.js" } } });
  await weft(["projects", "update", P, "--dev-command", ""], { code: 0 });
  await weft(["link", P], { code: 0, cwd: noisy, env });
  const ran = await quietly(() => dev([], async () => {}, noisy));
  equal(ran.out.split("making ").length - 1, 40_000, "lines the build printed that came through");
  equal(JSON.parse(ran.answer.text).greeting, "hello", "the preview's variable, not the one in the folder's own file");
  equal(fs.readFileSync(`${noisy}/.env`, "utf8"), own, "the folder's own .env");
  write("forty thousand lines passed on, the app answers with its preview's variables, and .env is as it was");
});
await step("saved tokens that cannot be read are said to be so, and are not written over; logged out with them mended, they are gone", async () => {
  const saved = `${home}/config/credentials.json`;
  fs.writeFileSync(saved, "{ not json");
  const who = await weft("whoami", { env, token: null });
  check(who.code !== 0, "it says who it is");
  const out = await weft("logout", { env, token: null });
  check(out.code !== 0, "it logged out of a file it could not read");
  equal(fs.readFileSync(saved, "utf8"), "{ not json", "the file");
  fs.rmSync(saved);
  await weft("logout", { env, token: null });
});
await step("weft link replaces a link it finds in its way, and what that led to is as it was", async () => {
  fs.rmSync(`${folder}/.weft`, { recursive: true, force: true });
  fs.mkdirSync(`${folder}/.weft`);
  fs.symlinkSync("../../keys/id_secret", `${folder}/.weft/project.json`);
  await weft(["link", P], { code: 0, cwd: folder, env });
  equal(fs.readFileSync(`${home}/keys/id_secret`, "utf8"), "a private key, never sent\n", "the file the link led to");
  equal(fs.lstatSync(`${folder}/.weft/project.json`).isSymbolicLink(), false, "whether it is a link still");
  await weft("env list", { code: 0, cwd: folder, env });
});
let shown;
await step("what a repository names is said briefly, however often it repeats", async () => {
  const names = Object.fromEntries(Array.from({ length: 3000 }, (_, i) => [`\u001b]0;owned\u0007\u001b[31mkey${i}`, 1]));
  await repo(P, { ...site, "vercel.json": names });
  await weft(["deploy", P], { code: 0, short: () => "(what it prints)" });
  const one = await built(P, { status: null });
  shown = await weft(["deployments", "list", P], { code: 0, short: (text) => `${text.split("\n").length} lines` });
  write(`it is ${one.status}, with ${(one.warnings ?? []).length} warnings`);
  check(shown.out.length < 50_000, `weft deployments list prints ${shown.out.length} characters`);
});
await step("and without what would steer the terminal it is read in", async () => {
  equal(/[\u0000-\u0008\u000b-\u001f\u007f]/.test(shown.out), false, "whether weft deployments list prints a control character");
});
await step("behind a proxy with its own certificate the command works once SSL_CERT_FILE names that authority, and without it sends nothing", async () => {
  const [through, hand, ca] = [[], handsOnTo(4700, () => {}, "127.0.0.1"), `${E}/ca/ca.pem`];
  const api = await behindItsOwnCertificate(4802, (asked, answer) => (through.push(`${asked.method} ${asked.url}`), hand(asked, answer)), "127.0.0.1");
  // A project's own .env names it too, which is not the command's to read.
  const cwd = `${home}/proxied`;
  put(cwd, { ...site, ".env": `SSL_CERT_FILE=${ca}\n` });
  for (const named of ["", `${home}/missing.pem`]) {
    const refused = await weft("whoami", { api, cwd, code: 7, env: { ...env, SSL_CERT_FILE: named } });
    includes(refused.err, "invalid peer certificate: UnknownIssuer", "why");
    includes(refused.err, named, "the file it went by");
  }
  equal(through, [], "what the control plane was asked");
  const who = await weft("--json whoami", { api, cwd, code: 0, env: { ...env, SSL_CERT_FILE: ca } });
  equal([who.json().operator, who.err], [true, ""], "who it says it is, and what else it says");
  equal(through, ["GET /v1/me"], "what the control plane was asked");
});
await repo(P, site);
await quietly(() => deploy(P));
done();
