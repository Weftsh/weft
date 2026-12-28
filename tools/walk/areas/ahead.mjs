// Where a deployment runs that no server can build again, and one that another server built ahead: a preview made from a
// folder, which is not promoted, and a team whose builds are made on a server of their own and handed over in its bucket.
// Covers: crates/application/src/{prebuilds,only_builds,build_place} crates/domain/src/prebuild
// Covers: bins/agent/src/{ahead,shipping} bins/cli/src/ahead crates/contracts/src/work_needs
import fs from "node:fs";
import { address, area, ask, built, deploy, done, equal, heard, includes, put, quietly, repo, SCRATCH, sleep, step, until, weft, write } from "../lib.mjs";
import { newcomer, server } from "../team.mjs";

area("ahead", "Folders not promoted, and builds made ahead on a server for builds", { told: true });
let [ivo, live, tries, builds] = [];
const mine = () => ({ token: ivo.token, as: "ah-ivo" });
const app = (version) => `require("http").createServer((q, r) => r.end("${version}\\n")).listen(process.env.PORT);\n`;
const files = (version, more = {}) => ({ "package.json": { name: "ah", private: true, scripts: { start: "node server.js" } }, "server.js": app(version), ...more });
const at = async (box, project) => quietly(async () => box.visit(await address(project, mine()), "/", { timeout: 20_000 }));
const answers = (box, project, wanted) => until(`${project} to answer ${wanted}`, async () => (await at(box, project)).text === `${wanted}\n`, { timeout: 60_000 });
/** Deploys a folder of `files` to `project`, as \`weft deploy --folder\` does: what it became. */
const folder = async (project, given, args = []) => {
  const from = `${SCRATCH}/ahead-${project}`;
  fs.rmSync(from, { recursive: true, force: true });
  put(from, given);
  const ran = await ivo.weft(["--json", "deploy", project, "--folder", ".", ...args], { code: 0, cwd: from });
  const said = JSON.parse(ran.out.slice(ran.out.indexOf("{")));
  return built(project, { id: (said.deployment ?? said).id, ...mine() });
};
await step("a team with a server for production and one for previews", async () => {
  ivo = await newcomer("ah-ivo");
  live = await server(ivo, { name: "ahp", address: "127.0.0.41", cgroups: true });
  tries = await server(ivo, { name: "ahv", address: "127.0.0.42", cgroups: true });
  await ivo.weft(["servers", "label", live.id, "prod"], { code: 0 });
  await ivo.weft(["servers", "label", tries.id, "preview"], { code: 0 });
});
const NOTHING_TO_BUILD = "is a preview with no commit to build again as production's";
await step("a folder's preview is not promoted, having no commit to build again, and production stays empty until the folder is deployed to it", async () => {
  await ivo.weft("projects create ah-first --repo acme/ah-first", { code: 0 });
  const one = await folder("ah-first", files("first from a folder"), ["--branch", "try"]);
  await heard("ah-first", { id: one.id, ...mine() });
  includes((await ivo.weft(["promote", "ah-first", one.id], { code: 6 })).all, NOTHING_TO_BUILD, "why it is refused");
  equal((await at(live, "ah-first")).status, 404, "what visitors of production's are answered after");
  await folder("ah-first", files("first from a folder"));
  await answers(live, "ah-first", "first from a folder");
  write("production answers from the server for production, though the same folder was built on the one for previews");
}, { timeout: 200_000 });
await step("nor is one where production runs, which goes on with what it served, and the same folder deployed to production goes live there", async () => {
  await repo("ah-shop", files("shop v1"));
  await ivo.weft("projects create ah-shop --repo acme/ah-shop", { code: 0 });
  const first = await deploy("ah-shop", [], mine());
  await answers(live, "ah-shop", "shop v1");
  const one = await folder("ah-shop", files("shop from a folder"), ["--branch", "try"]);
  includes((await ivo.weft(["promote", "ah-shop", one.id], { code: 6 })).all, NOTHING_TO_BUILD, "why it is refused");
  const seen = new Set();
  for (let i = 0; i < 40; i += 1) { const a = await at(live, "ah-shop"); seen.add(`${a.status} ${a.text.trim().slice(0, 60)}`); await sleep(250); }
  equal([...seen], ["200 shop v1"], "what visitors were answered for ten seconds after");
  await folder("ah-shop", files("shop from a folder"));
  await answers(live, "ah-shop", "shop from a folder");
  await heard("ah-shop", mine());
  await ivo.weft(["promote", "ah-shop", first.id], { code: 0 });
  await answers(live, "ah-shop", "shop v1");
}, { timeout: 250_000 });
const S3 = "http://127.0.0.1:5056";
const ran = (text) => text.split("\n").filter((l) => /RELEASE RAN$/.test(l.trim()) && !l.includes("echo")).length;
await step("a deploy built ahead on the team's build server runs its release command once, and is live on the server that built nothing", async () => {
  await ask(`${S3}/walk-ahead`, { method: "PUT" });
  await ivo.weft(["storage", "connect", "--endpoint", S3, "--region", "us-east-1", "--bucket", "walk-ahead", "--access-key-id", "walk-key"], { stdin: "walk-secret\n", code: 0 });
  builds = await server(ivo, { name: "ahb", address: "127.0.0.43", cgroups: true });
  await ivo.weft(["servers", "label", builds.id, "build"], { code: 0 });
  await until("the build server to be online", async () => { const list = (await quietly(() => ivo.weft("--json servers list", { code: 0 }))).json(); return (list.servers ?? list).find((s) => s.id === builds.id).status === "online"; });
  // A claim the app's server already holds is answered as the team stood when it asked: it ends within 20 s.
  await sleep(25_000);
  await repo("ah-rel", files("rel v1", { Procfile: "web: node server.js\nrelease: echo RELEASE RAN\n" }));
  await ivo.weft("projects create ah-rel --repo acme/ah-rel", { code: 0 });
  const hook = /whook_\w+/.exec((await ivo.weft(["webhooks", "create", "--url", "https://hooks.walk.example/ahead", "--event", "deploy.started", "--event", "deploy.succeeded", "--event", "deploy.failed"], { code: 0 })).out)[0];
  const one = await deploy("ah-rel", [], mine());
  await answers(live, "ah-rel", "rel v1");
  includes(builds.said(), `${one.id}}: succeeded`, "what the build server's agent did");
  const log = async () => (await quietly(() => ivo.weft(["deployments", "logs", "ah-rel", one.id, "--lines", "1000"], { max: 1e6 }))).out;
  await until("the release's word in the deployment's log", async () => ran(await log()) > 0);
  await sleep(2000);
  equal(ran(await log()), 1, "times the release ran");
  const told = (await quietly(() => ivo.weft(["--json", "webhooks", "deliveries", hook], { code: 0 }))).json().map((d) => d.event).sort();
  equal(told, ["deploy.started", "deploy.succeeded"], "what the team's webhook is told of it, each once");
  await quietly(() => ivo.weft(["webhooks", "delete", hook], { code: 0 }));
  write("one release, and the app's own server took the build from the bucket");
}, { timeout: 250_000 });
await step("rolled back on that server once its build is gone, a deployment comes back from the bucket and is not released again", async () => {
  const [before] = (await quietly(() => ivo.weft("--json deployments list ah-rel", { code: 0 }))).json().deployments ?? (await quietly(() => ivo.weft("--json deployments list ah-rel", { code: 0 }))).json();
  await repo("ah-rel", files("rel v2", { Procfile: "web: node server.js\nrelease: echo RELEASE RAN\n" }));
  await deploy("ah-rel", [], mine());
  await answers(live, "ah-rel", "rel v2");
  await heard("ah-rel", mine());
  for (const project of fs.readdirSync(`${live.data}/builds`)) for (const f of fs.readdirSync(`${live.data}/builds/${project}`)) if (f.startsWith(before.id)) fs.rmSync(`${live.data}/builds/${project}/${f}`, { recursive: true, force: true });
  await ivo.weft("rollback ah-rel", { code: 0 });
  await answers(live, "ah-rel", "rel v1");
  await sleep(2000);
  const all = (await quietly(() => ivo.weft(["deployments", "logs", "ah-rel", before.id, "--lines", "1000"], { max: 1e6 }))).out;
  equal(ran(all), 1, "times the first deployment's release ran");
}, { timeout: 250_000 });
for (const box of [live, tries, builds]) await box?.stop();
await weft("whoami");
done();
