// The kinds of app a repository can hold: a build output with middleware, functions in api/, a workspace's folder, a
// platform.json with a release, a worker and crons, a Dockerfile, and one the project itself says how to build.
// Covers: crates/adapters/{frameworks,config-dockerfile,config-procfile,config-vercel,toolchains}
// Covers: bins/agent/src/{building,build_hooks,functions.mjs,node-helpers.mjs,on-bun.mjs,preload,runtimes,toolchains}
// Covers: bins/agent/src/{crons,cron_commands}
// Covers: crates/application/src/{api_functions,build_commands,build_hook,build_system,deploy_config,image_build,skip}
// Covers: crates/application/src/crons
// Covers: crates/domain/src/{api_functions,api_routes,build_system,bun,cron,deploy_spec,gatsby,preset,project_build}
// Covers: crates/domain/src/{processes,toolchain,version_range,build_output} bins/router/src/{middleware,prerender}
// Covers: crates/ports/src/{toolchains,config} web/dashboard/src/{build-settings,build-words}
// Covers: crates/application/src/{memory_set,memory_shown} crates/contracts/src/app_memory
// Covers: crates/domain/src/memory bins/control-plane/src/http/project_memory
// Covers: skills/weft/{platform.schema.json,vercel-json-keys.json}
import { area, built, check, commit, deliver, deploy, deployments, done, E, equal, git, hostOf, includes, lacks, push, put, quietly, repo, run, serves, step, until, visit, weft, write } from "../lib.mjs";

area("kinds", "The kinds of app a repository can hold", { told: true });
const hostname = async (project) => hostOf((await weft(["--json", "projects", "get", project], { code: 0 })).json().url);
const buildLog = async (project, id) => (await quietly(() => weft(["deployments", "logs", project, id, "--lines", "1000"], { code: 0, max: 1e6 }))).out;
const warnings = (one) => (one.warnings ?? []).map((w) => (typeof w === "string" ? w : JSON.stringify(w)));

await step("a build output with middleware: it redirects, refuses, rewrites, and lets a request on with a header and a cookie", async () => {
  await weft("projects create edge --repo acme/edge", { code: 0 });
  const one = await deploy("edge");
  for (const w of warnings(one)) write(`warning: ${w}`);
  const host = await hostname("edge");
  await serves(host, "/", (a) => a.status === 200);
  equal((await visit(host, "/about")).status, 200, "/about, a static page");
  const old = await visit(host, "/old");
  equal([old.status, new URL(old.headers.location, `http://${host}`).pathname], [307, "/about"], "/old, redirected by middleware");
  equal((await visit(host, "/account")).status, 401, "/account without the cookie");
  const member = await visit(host, "/account/me", { headers: { cookie: "member=ada" } });
  equal([member.status, member.text], [200, "rendered /account/me for ada\n"], "/account/me with the cookie");
  includes(String(member.headers["set-cookie"]), "seen=1", "the cookie middleware sets");
  equal(member.headers["x-served-by"], "middleware", "the header middleware sets");
  includes((await visit(host, "/beta")).text, "about", "/beta, rewritten by middleware");
  equal((await visit(host, "/api/edge", { headers: { cookie: "member=ada" } })).text, "edge /api/edge member=ada\n", "an edge function");
  equal((await visit(host, "/anything")).text, "rendered /anything for a visitor\n", "a function, for a path middleware does not watch");
  equal((await visit(host, "/account", { headers: { "x-middleware-subrequest": "_middleware", "x-middleware-next": "1" } })).status, 401, "a visitor's own middleware headers, which skip nothing");
}, { guarded: true });
await step("functions in api/ answer beside the site's files, called as Vercel calls them", async () => {
  await repo("funcs", {
    "package.json": { name: "funcs", private: true },
    "vercel.json": { functions: { "api/slow.js": { maxDuration: 1 } } },
    "public/index.html": "<h1>funcs</h1>\n",
    "api/hello.js": `module.exports = (req, res) => res.status(200).json({ hello: req.query.name ?? "world", method: req.method, body: req.body ?? null, cookie: req.cookies.a ?? null });\n`,
    "api/users/[id].js": `export default (req, res) => res.send("user " + req.query.id);\n`,
    "api/web.mjs": `export function GET(request) { return new Response("web " + new URL(request.url).searchParams.get("q"), { headers: { "x-kind": "web" } }); }\n`,
    "api/edge.js": `export const config = { runtime: "edge" };\nexport default (request) => Response.json({ edge: new URL(request.url).pathname });\n`,
    "api/slow.js": `module.exports = (req, res) => setTimeout(() => res.send("late"), 5000);\n`,
    "api/broken.js": `module.exports = () => { throw new Error("broken on purpose"); };\n`,
    "api/_lib/db.js": `module.exports = "not a function";\n`,
    "api/thing.py": `def handler(request): pass\n`,
  });
  await weft("projects create funcs --repo acme/funcs", { code: 0 });
  const one = await deploy("funcs");
  for (const w of warnings(one)) write(`warning: ${w}`);
  const host = await hostname("funcs");
  await serves(host, "/", (a) => a.status === 200);
  const hello = await visit(host, "/api/hello?name=ada", { method: "POST", body: '{"a":1}', headers: { "content-type": "application/json", "content-length": "7", cookie: "a=b" } });
  equal(hello.json(), { hello: "ada", method: "POST", body: { a: 1 }, cookie: "b" }, "/api/hello");
  equal((await visit(host, "/api/users/42")).text, "user 42", "/api/users/42");
  equal((await visit(host, "/api/web?q=x")).text, "web x", "/api/web");
  equal((await visit(host, "/api/edge")).json(), { edge: "/api/edge" }, "/api/edge");
  equal((await visit(host, "/api/slow")).status, 504, "a function past its maxDuration");
  equal((await visit(host, "/api/broken")).status, 500, "a function that throws");
  equal((await visit(host, "/api/hello.js")).json().hello, "world", "/api/hello.js, the function and not its source");
  for (const path of ["/api/_lib/db", "/package.json", "/vercel.json", "/api/_lib/db.js", "/api/thing"]) equal((await visit(host, path)).status, 404, path);
}, { guarded: true });
await step("a folder of a workspace is built and served on its own, with the workspace's package manager", async () => {
  await repo("mono", {
    "package.json": { name: "mono", private: true, packageManager: "pnpm@9.15.0" },
    "pnpm-workspace.yaml": "packages:\n  - apps/*\n",
    "pnpm-lock.yaml": "lockfileVersion: '9.0'\n\nsettings:\n  autoInstallPeers: true\n  excludeLinksFromLockfile: false\n\nimporters:\n\n  .: {}\n\n  apps/web: {}\n",
    "apps/web/package.json": { name: "web", private: true, scripts: { build: `mkdir -p dist && node -e "require('fs').writeFileSync('dist/index.html', 'built by ' + process.env.npm_config_user_agent.split(' ')[0])"` } },
    "apps/web/vercel.json": { outputDirectory: "dist" },
  });
  await weft("projects create mono --repo acme/mono --root-directory apps/web", { code: 0 });
  await deploy("mono");
  equal((await serves(await hostname("mono"), "/", (a) => a.status === 200)).text, "built by pnpm/9.15.0", "what it serves");
});
let host;
let work;
await step("platform.json: a web process, a release run before traffic, a worker, rewrites, headers, and a vercel.json beside it not used", async () => {
  work = await repo("conf", {
    "package.json": { name: "conf", private: true },
    "server.js": `require("http").createServer((req, res) => { console.log(req.method + " " + req.url); res.end("conf at " + req.url + "\\n"); }).listen(process.env.PORT);\n`,
    "worker.js": `console.log("worker: started"); setInterval(() => console.log("worker: still working"), 20000);\n`,
    "nightly.js": `console.log("nightly for " + process.env.SITE);\n`,
    "vercel.json": { buildCommand: "echo vercel.json was used" },
    "platform.json": {
      $schema: "https://weft.sh/schema/platform.json",
      processes: { web: "node server.js", worker: "node worker.js", release: `node -e "console.log('release: migrations ran for ' + process.env.SITE)"` },
      rewrites: [{ source: "/old-api/:path*", destination: "/api/:path*" }],
      headers: [{ source: "/(.*)", headers: [{ key: "x-weft-config", value: "platform.json" }] }],
      crons: [{ path: "/api/tick", schedule: "* * * * *" }, { command: "node nightly.js", schedule: "* * * * *" }],
      build: { env: { SITE_NAME: "Conf", API_TOKEN: "not-a-real-one" } },
    },
  });
  await weft("projects create conf --repo acme/conf", { code: 0 });
  await weft("env set conf SITE here", { code: 0 });
  const one = await deploy("conf");
  for (const w of warnings(one)) write(`warning: ${w}`);
  includes(warnings(one).join("\n"), "API_TOKEN", "the warnings");
  includes(warnings(one).join("\n"), "vercel.json", "the warnings");
  host = await hostname("conf");
  const answer = await serves(host, "/old-api/users", (a) => a.status === 200);
  equal([answer.text, answer.headers["x-weft-config"]], ["conf at /api/users\n", "platform.json"], "a rewritten path");
  const log = await buildLog("conf", one.id);
  includes(log, "release: migrations ran for here", "the build's output");
  lacks(log, "vercel.json was used", "the build's output");
});
await step("a deploy file with a misspelt key stops the deploy, names the key, and production goes on", async () => {
  const good = (await git(work, "show", "HEAD:platform.json")).replace('"destination"', '"destinaton"');
  put(work, { "platform.json": good });
  await commit(work, "a typo");
  await push(work, "conf");
  const failed = await deploy("conf", [], { status: "failed" });
  write(`failed: ${failed.error}`);
  includes(failed.error ?? "", "destinaton", "why it failed");
  equal((await visit(host, "/x")).status, 200, "production");
});
await step("a build that fails, and a server that never listens, fail their deploys saying why, and production goes on", async () => {
  await git(work, "checkout", "-q", "-B", "broken", "HEAD~1");
  put(work, { "platform.json": { buildCommand: "echo about to fail; exit 3", processes: { web: "node server.js" } } });
  await commit(work, "a build that fails");
  await push(work, "conf", "broken");
  const one = await deploy("conf", ["--branch", "broken"], { status: "failed" });
  write(`failed: ${one.error}`);
  put(work, { "platform.json": { processes: { web: "echo connecting to $SITE; exit 1" } } });
  await commit(work, "a server that stops");
  await push(work, "conf", "broken");
  const two = await deploy("conf", ["--branch", "broken"], { status: "failed" });
  write(`failed: ${two.error}`);
  equal((await visit(host, "/x")).status, 200, "production");
});
await step("a commit the project's ignoreCommand skips deploys nothing", async () => {
  await git(work, "checkout", "-q", "-B", "skipped", "main");
  put(work, { "platform.json": { ignoreCommand: "exit 0", processes: { web: "node server.js" } } });
  await commit(work, "nothing to deploy");
  await push(work, "conf", "skipped");
  const pushed = await deliver("push", { ref: "refs/heads/skipped", after: await git(work, "rev-parse", "HEAD"), deleted: false, repository: { full_name: "acme/conf" } });
  check(pushed.status < 300, `GitHub's push was answered ${pushed.status}`);
  const one = await until("the push's deployment to end", async () => (await deployments("conf")).find((d) => d.branch === "skipped" && !["queued", "building"].includes(d.status)), { timeout: 60_000 });
  write(`its deployment is ${one.status}: ${one.error ?? one.skipped ?? one.skipped_by ?? one.reason ?? ""}`);
  check(one.status !== "ready", "it was deployed");
  // Someone who asks for that branch gets it, whatever the command says.
  equal((await deploy("conf", ["--branch", "skipped"])).status, "ready", "deployed by hand");
});
await step("a Dockerfile's image is built and run as it says, with the project's variables as its build arguments", async () => {
  await repo("box", {
    Dockerfile: `FROM docker.io/library/node:22-alpine\nARG GREETING=unset\nWORKDIR /app\nCOPY . .\nRUN echo "built with GREETING=$GREETING" > /app/built.txt && chown -R node:node /app\nEXPOSE 3000\nCMD ["node", "server.js"]\n`,
    "server.js": `const fs = require("fs"); const net = require("net");
require("http").createServer((req, res) => {
  if (req.url === "/reach") { const s = net.connect(4700, "127.0.0.1"); s.on("connect", () => res.end("reached the control plane")); s.on("error", (e) => res.end("refused " + e.code)); return; }
  if (req.url === "/ls") return res.end(fs.existsSync("${E}") + " " + Object.keys(process.env).filter((k) => /AGENT|SECRET_KEY|DATABASE/.test(k)).join());
  res.end("image at " + req.url + ": " + fs.readFileSync("/app/built.txt", "utf8").trim() + "; os " + /PRETTY_NAME="(\\w+)/.exec(fs.readFileSync("/etc/os-release", "utf8"))[1] + "\\n");
}).listen(3000);\n`,
  });
  await weft("projects create box --repo acme/box", { code: 0 });
  await weft(["env", "set", "box", "GREETING", "hello from a build variable"], { code: 0 });
  const one = await deploy("box");
  const at = await hostname("box");
  equal((await serves(at, "/hello", (a) => a.status === 200)).text, "image at /hello: built with GREETING=hello from a build variable; os Alpine\n", "what it answers");
  includes((await visit(at, "/reach")).text, "refused", "the server's own loopback, from inside");
  equal((await visit(at, "/ls")).text, "false ", "the server's folders and the agent's settings, from inside");
  const log = await buildLog("box", one.id);
  includes(log, /STEP 5/i, "the build's output");
  const ran = await weft(["run", "box", "cat /app/built.txt"], { timeout: 90_000 });
  equal(ran.code, 0, "weft run in a copy of the image");
}, { timeout: 200_000, guarded: true });
await step("a repository says which Node it runs on, and gets it", async () => {
  await repo("asked", {
    "package.json": { name: "asked", private: true, engines: { node: "20.x" }, scripts: { start: "node server.js" } },
    "server.js": `require("http").createServer((req, res) => res.end("on Node " + process.version.split(".")[0] + "\\n")).listen(process.env.PORT);\n`,
  });
  await weft("projects create asked --repo acme/asked", { code: 0 });
  await deploy("asked");
  equal((await serves(await hostname("asked"), "/", (a) => a.status === 200)).text, "on Node v20\n", "what it runs on");
}, { timeout: 180_000 });
await step("a project's own build settings and production branch are used where the repository says nothing", async () => {
  const plain = await repo("plain", { "README.md": "# plain\n" }, { branch: "trunk" });
  await git(plain, "branch", "main");
  await push(plain, "plain", "main");
  await weft("projects create plain --repo acme/plain --production-branch trunk", { code: 0 });
  await weft(["projects", "update", "plain", "--build-command", "mkdir -p out && echo '<h1>Mine</h1>' > out/index.html", "--output-directory", "out"], { code: 0 });
  await deploy("plain", ["--branch", "trunk"]);
  const at = await hostname("plain");
  equal((await serves(at, "/", (a) => a.status === 200)).text, "<h1>Mine</h1>\n", "what trunk serves");
  const main = await deploy("plain", ["--branch", "main"]);
  equal(main.production, false, "whether main's deploy is in production");
  await weft("projects update plain --production-branch=-x", { code: 3 });
  await weft(["projects", "update", "plain", "--output-directory", "../up"], { code: 3 });
  await weft("projects get plain", { code: 0 });
});
await step("a project given less memory says so before and after the deploy that sets it aside, and what is no amount is refused", async () => {
  const memory = async () => (await quietly(() => weft("projects get plain", { code: 0 }))).out;
  includes(await memory(), "Memory: production 512 MB, previews", "what it has until it says");
  const set = await weft("projects update plain --memory-production 128", { code: 0 });
  includes(set.out, "Memory: production 128 MB from its next deploy (512 MB now)", "what the change says");
  const refused = await weft("projects update plain --root-directory elsewhere --memory-production 64", { code: 3 });
  includes(refused.err, "`64` is not an amount of memory Weft gives an app", "what 64 is told");
  lacks(await memory(), "elsewhere", "the project, whose other change was refused with it");
  await deploy("plain", ["--branch", "trunk"]);
  await until("the deploy's memory to be what is set aside", async () => (await memory()).includes("Memory: production 128 MB, previews"));
  equal((await visit(await hostname("plain"), "/")).status, 200, "what it answers with less");
  includes((await weft("activity", { code: 0, max: 1e6 })).out, "memory was production 512 MB (default), previews 256 MB (default); now production 128 MB", "the activity log");
});
await step("a production spread to a server whose agent is from before memory settings: that server is named, with what it has there", async () => {
  // No agent this old is here to be started: the server is a row, which calls no more, and the spread on it another. Both are
  // gone again before Weft takes the server for a failed one.
  const psql = (sql) => quietly(() => run("psql", ["-qAt", "postgres://weft@127.0.0.1:13432/postgres", "-c", sql], { code: 0 }));
  const older = "srv_walkolder";
  try {
    await psql(`INSERT INTO servers (id, team, agent_version, first_seen, last_seen, memory_mb) SELECT '${older}', team, '0.1.0', now, now, 2048 FROM projects, (SELECT (extract(epoch FROM now()) * 1000)::bigint AS now) t WHERE name = 'plain'`);
    await psql(`INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) SELECT team, id, '${older}', 512, 'starting', (extract(epoch FROM now()) * 1000)::bigint FROM projects WHERE name = 'plain'`);
    includes((await weft("projects get plain", { code: 0 })).out, `Memory: production 128 MB: ${older} serves it at 512 MB, as its agent is from before memory settings. Update it, then deploy; previews`, "what is said while it is spread there");
  } finally {
    await psql(`DELETE FROM spreads WHERE server = '${older}'; DELETE FROM servers WHERE id = '${older}'`);
  }
  lacks((await quietly(() => weft("projects get plain", { code: 0 }))).out, older, "the project, spread nowhere");
});
await step("crons of a deploy file: a path called and a command run, each minute, and the worker beside them", async () => {
  const lines = await until("the crons to run", async () => {
    const out = (await weft("logs conf --lines 1000", { code: 0, max: 1e7 })).out;
    return ["/api/tick answered 200", "nightly for here", "exited with code 0", "worker: started"].every((w) => out.includes(w)) && out;
  }, { timeout: 100_000, every: 2000 });
  for (const w of ["nightly for here", "exited with code 0", "worker: started", "/api/tick answered 200"]) write(lines.split("\n").find((l) => l.includes(w)).replace(/^.*?\d\d:\d\d(:\d\d)?\S*\s+/, ""));
}, { timeout: 120_000 });
done();
