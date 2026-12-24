// What a deploy's address serves its visitors: nothing where it runs only workers or crons (decision 0206), the one
// folder its configuration names, however it is spelt (0098), and a name a certificate can be had for (0195).
// Covers: crates/domain/src/{serves,never_served,output_directory,default_routes,processes,alias}
// Covers: crates/adapters/config-procfile crates/application/src/processes bins/router/src/serve
// Covers: web/dashboard/src/{serves-at,worker-only}
import { address, area, check, commit, deploy, done, equal, heard, hostOf, includes, lacks, push, put, repo, serves, step, until, visit, weft, write } from "../lib.mjs";

area("serves", "What a deploy's address serves");
// A variable's value is redacted in the logs, so the worker says how long it is.
const worker = `console.log("worker: started with " + process.env.QUEUE.length + " letters"); setInterval(() => console.log("worker: still working"), 5000);\n`;
/** What no visitor should ever read, beside whatever a repository runs. */
const kept = { "package.json": { name: "wk", private: true }, "worker.js": worker, "notes.txt": "written for ourselves\n", "index.html": "<h1>a leftover page</h1>\n", "config/keys.json": { key: "kept in the repository" } };
/** Every way in to a host is answered as one with no app is. */
async function nobodyThere(host, more = []) {
  for (const path of ["/", "/index.html", "/worker.js", "/package.json", "/notes.txt", "/config/keys.json", "/.weft/", "/.git/config", "/.env", ...more]) {
    const answer = await visit(host, path);
    equal(answer.status, 404, path);
    includes(answer.text, "No app is deployed at", path);
  }
  equal((await visit(host, "/", { method: "POST", body: "a=1", headers: { "content-length": "3" } })).status, 404, "a POST");
}
/** The worker's own lines in the project's logs. */
const working = (project, words) => until(`${project}'s worker in its logs`, async () => {
  const { out } = await weft(`logs ${project} --lines 200`, { code: 0 });
  return words.every((w) => out.includes(w));
}, { every: 1000 });

let procfile;
await step("a Procfile with only a worker: it runs, its logs come in, and its address answers as one with no app, whatever the repository holds", async () => {
  procfile = await repo("wk", { ...kept, Procfile: "worker: node worker.js\n" });
  await weft("projects create wk --repo acme/wk", { code: 0 });
  await weft("env set wk QUEUE emails", { code: 0 });
  const one = await deploy("wk");
  equal(one.running?.no_site, true, "what the API says: no_site");
  await working("wk", ["worker: started with 6 letters"]);
  write("weft logs wk: worker: started with 6 letters");
  await nobodyThere(await address("wk"), ["/Procfile"]);
  await heard("wk");
  includes((await weft("deployments list wk", { code: 0 })).out, "nothing that answers visitors");
  await weft("projects get wk", { code: 0 });
});
await step("its preview runs the worker with the previews' variables, and answers no visitor either", async () => {
  await weft("env set wk QUEUE try --environment preview", { code: 0 });
  await push(procfile, "wk", "main:refs/heads/try-it");
  const one = await deploy("wk", ["--branch", "try-it"]);
  await until("the preview's worker in the logs", async () => (await weft("logs wk --lines 200", { code: 0 })).out.includes("started with 3 letters"), { every: 1000 });
  const host = hostOf(one.url);
  // Closed to strangers, as any preview is, from the moment the router knows its address.
  await serves(host, "/", (answer) => answer.status === 401);
  for (const path of ["/", "/notes.txt"]) lacks((await visit(host, path)).text, "written for ourselves");
});
await step("a web process added beside the worker opens the address, and taken away again closes it", async () => {
  const web = `require("http").createServer((req, res) => res.end("open for visitors\\n")).listen(process.env.PORT);\n`;
  put(procfile, { Procfile: "worker: node worker.js\nweb: node web.js\n", "web.js": web });
  await commit(procfile, "a web process");
  await push(procfile, "wk");
  await deploy("wk");
  const host = await address("wk");
  equal((await serves(host, "/", (a) => a.status === 200)).text, "open for visitors\n", "with a web process");
  equal((await visit(host, "/notes.txt")).text, "open for visitors\n", "a file's name, which its web process answers");
  put(procfile, { Procfile: "worker: node worker.js\n" });
  await commit(procfile, "the worker alone");
  await push(procfile, "wk");
  await deploy("wk");
  await serves(host, "/", (a) => a.status === 404);
  await nobodyThere(host);
});
await step("a site beside a worker: the folder platform.json names is served, and nothing else of the repository", async () => {
  await repo("wks", { ...kept, "public/index.html": "<h1>the worker's page</h1>\n", "platform.json": { outputDirectory: "public", processes: { worker: "node worker.js" } } });
  await weft("projects create wks --repo acme/wks", { code: 0 });
  await deploy("wks");
  const host = await address("wks");
  includes((await serves(host, "/", (a) => a.status === 200)).text, "the worker's page");
  for (const path of ["/worker.js", "/notes.txt", "/platform.json", "/config/keys.json", "/public/index.html"]) equal((await visit(host, path)).status, 404, path);
});
const ranIt = (project) => until("the cron in the logs", async () => (await weft(`logs ${project} --lines 200`, { code: 0 })).out.includes("cron: ran"), { timeout: 100_000, every: 2000 });
await step("a Procfile with only a cron runs it, and answers no visitor", async () => {
  await repo("wkc", { ...kept, "nightly.js": `console.log("cron: ran")\n`, Procfile: "cron-nightly: * * * * * node nightly.js\n" });
  await weft("projects create wkc --repo acme/wkc", { code: 0 });
  equal((await deploy("wkc")).running?.no_site, true, "what the API says: no_site");
  await heard("wkc");
  await weft("deployments list wkc", { code: 0 });
  await nobodyThere(await address("wkc"), ["/Procfile", "/nightly.js"]);
  await ranIt("wkc");
  write("weft logs wkc: cron: ran");
}, { timeout: 120_000 });
await step("a platform.json with only a command to run at a time answers no visitor, and hands out none of the repository", async () => {
  await repo("wkp", { ...kept, "nightly.js": `console.log("cron: ran")\n`, "platform.json": { crons: [{ command: "node nightly.js", schedule: "* * * * *" }] } });
  await weft("projects create wkp --repo acme/wkp", { code: 0 });
  const one = await deploy("wkp");
  await ranIt("wkp");
  write("weft logs wkp: cron: ran");
  const host = await address("wkp");
  const given = [];
  for (const path of ["/", "/nightly.js", "/worker.js", "/notes.txt", "/config/keys.json", "/package.json", "/platform.json"]) if ((await visit(host, path)).status === 200) given.push(path);
  equal([given, one.running?.no_site], [[], true], "of the repository's files, those handed out, and no_site");
}, { timeout: 120_000 });
await step("a site beside such a schedule is served once platform.json names the project's own folder, with a dot", async () => {
  const schedule = { crons: [{ command: "node nightly.js", schedule: "* * * * *" }] };
  const work = await repo("wks-dot", { "index.html": "<h1>a site with a schedule</h1>\n", "style.css": "h1 { color: teal }\n", "nightly.js": `console.log("cron: ran")\n`, "platform.json": { ...schedule, outputDirectory: "." } });
  await weft("projects create wks-dot --repo acme/wks-dot", { code: 0 });
  const one = await deploy("wks-dot");
  const host = await address("wks-dot");
  includes((await serves(host, "/", (a) => a.status === 200)).text, "a site with a schedule", "/");
  equal((await visit(host, "/style.css")).status, 200, "/style.css");
  check(!one.running?.no_site, "the API says it has no site");
  await ranIt("wks-dot");
  put(work, { "platform.json": schedule });
  await commit(work, "No folder named");
  await push(work, "wks-dot");
  await deploy("wks-dot");
  await until("its address to answer as one with no app", async () => (await visit(host, "/")).status === 404, { timeout: 30_000 });
  for (const path of ["/", "/index.html", "/nightly.js", "/platform.json"]) includes((await visit(host, path)).text, "No app is deployed at", path);
}, { timeout: 150_000 });
await step("a Dockerfile that runs only a worker: with worker-only on it runs without a port, and its address answers as one with no app", async () => {
  await repo("wkd", { ...kept, Dockerfile: `FROM docker.io/library/node:22-alpine\nWORKDIR /app\nCOPY . .\nUSER node\nCMD ["node", "worker.js"]\n` });
  await weft("projects create wkd --repo acme/wkd", { code: 0 });
  await weft("env set wkd QUEUE pictures", { code: 0 });
  includes((await weft("projects update wkd --worker-only on", { code: 0 })).out, "worker-only  on");
  const one = await deploy("wkd");
  equal(one.running?.no_site, true, "what the API says: no_site");
  await working("wkd", ["worker: started with 8 letters"]);
  write("weft logs wkd: worker: started with 8 letters");
  // Its server says that it runs, and a little later what it wrote to its disk.
  await until("its server to say what it wrote", async () => (await heard("wkd")) && JSON.parse((await weft("--json deployments list wkd", { code: 0 })).out)[0].disk_writes);
  includes((await weft("deployments list wkd", { code: 0 })).out, "which answers no visitors");
  await nobodyThere(await address("wkd"), ["/Dockerfile", "/etc/passwd", "/app/worker.js"]);
}, { timeout: 200_000 });
await step("an output directory is one folder however it is written, and one outside the project stops the deploy and says so", async () => {
  const work = await repo("wko", { "package.json": { name: "wko", private: true, scripts: { build: "mkdir -p dist && echo '<h1>built</h1>' > dist/index.html" } }, "secret.txt": "not for visitors\n" });
  await weft("projects create wko --repo acme/wko", { code: 0 });
  let host;
  for (const spelt of ["dist", "./dist", "/dist", "dist/", "src/../dist"]) {
    put(work, { "vercel.json": { outputDirectory: spelt } });
    await commit(work, `outputDirectory ${spelt}`);
    await push(work, "wko");
    await deploy("wko");
    host = await address("wko");
    includes((await serves(host, "/", (a) => a.status === 200)).text, "built", `/ with ${spelt}`);
    for (const path of ["/secret.txt", "/package.json", "/vercel.json", "/dist/index.html"]) equal((await visit(host, path)).status, 404, `${path} with ${spelt}`);
  }
  put(work, { "vercel.json": { outputDirectory: "../dist" } });
  await commit(work, "outside the project");
  await push(work, "wko");
  const failed = await deploy("wko", [], { status: "failed" });
  write(`failed: ${failed.error}`);
  includes(failed.error ?? "", "../dist", "why it failed");
  equal((await visit(host, "/")).status, 200, "production, which goes on");
}, { timeout: 240_000 });
await step("a preview of a branch with a two-letter name has an address a certificate can be had for", async () => {
  const work = await repo("wkq", { "index.html": "<h1>a page</h1>\n" });
  await push(work, "wkq", "main:refs/heads/qa");
  await weft("projects create wkq --repo acme/wkq", { code: 0 });
  await deploy("wkq");
  const host = hostOf((await deploy("wkq", ["--branch", "qa"])).url);
  write(`the preview is at ${host}`);
  check(/^qa-[0-9a-z]{6}--wkq-/.test(host), `the preview's name is ${host}`);
  equal((await serves(host, "/", (a) => a.status === 401)).status, 401, "the preview, which asks who is there");
  const before = host.replace(/^qa-[0-9a-z]{6}--/, "qa--");
  equal((await visit(before, "/")).status, 401, "the name it had before, which still answers");
});
done();
