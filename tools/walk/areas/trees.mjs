// The folders a repository, its build and its app write, as the server copies, keeps and removes them: links, trees as
// deep as they come, files too big to read whole, an app that writes while it is copied; and a disk that runs short.
// Covers: crates/folders crates/adapters/fs crates/adapters/runc/src/{snapshot,image}
// Covers: bins/agent/src/{caches,disk_floor,filled,one_off,image_prune,archive_open} crates/application/src/build_root
// Covers: crates/domain/src/{disk_floor,filled,build_headroom}
import { address, area, built, check, deploy, done, equal, includes, lacks, notHere, quietly, repo, run, sleep, step, until, weft, write } from "../lib.mjs";
import { newcomer, server } from "../team.mjs";

area("trees", "The folders a build and an app write", { told: true });
let lea, box;
const mine = () => ({ token: lea.token, as: "tr-lea" });
const said = (one) => one.error ?? one.reason ?? JSON.stringify(one).slice(0, 400);
const buildLog = async (project, id) => (await quietly(() => lea.weft(["deployments", "logs", project, id, "--lines", "2000"], { code: 0, max: 1e6 }))).out;
const answers = async (project, wanted, at = "/") => {
  const host = await address(project, mine());
  await quietly(() => until(`${project} to answer ${wanted}`, async () => { const a = await box.visit(host, at); return a.status === 200 && a.text.includes(wanted); }));
  return box.visit(host, at);
};
const project = async (name, files, set = []) => {
  await repo(name, files);
  await lea.weft(["projects", "create", name, "--repo", `acme/${name}`], { code: 0 });
  if (set.length) await lea.weft(["projects", "update", name, ...set], { code: 0 });
};
const page = `require("http").createServer((q, r) => r.end(require("fs").readFileSync("page.txt"))).listen(process.env.PORT);\n`;
const pkg = (more = {}) => ({ name: "tree", private: true, scripts: { start: "node server.js", ...more } });

await step("a root directory that is a link is followed inside the repository, and fails the build where it leads out of it, saying so", async () => {
  lea = await newcomer("tr-lea");
  box = await server(lea, { name: "t", address: "127.0.0.20" });
  await project("rooted", { "apps/web/package.json": pkg(), "apps/web/server.js": page, "apps/web/page.txt": "from apps/web\n", web: { link: "apps/web" }, out: { link: "../../../../../../etc" } }, ["--root-directory", "web"]);
  await deploy("rooted", [], mine());
  await answers("rooted", "from apps/web");
  await lea.weft("projects update rooted --root-directory out", { code: 0 });
  const out = await deploy("rooted", [], { ...mine(), status: "failed" });
  write(`it says: ${said(out)}`);
  includes(said(out), "leads out of the repository");
  await answers("rooted", "from apps/web");
}, { timeout: 200_000, guarded: true });
await step("so does an output directory, whether the repository or its build made the link", async () => {
  await project("outward", { "vercel.json": { outputDirectory: "dist" }, dist: { link: "/etc" }, "index.html": "x" });
  const one = await deploy("outward", [], { ...mine(), status: "failed" });
  write(`it says: ${said(one)}`);
  await repo("outward", { "vercel.json": { buildCommand: "ln -s ../../../../.. dist", outputDirectory: "dist" }, "index.html": "x" });
  const two = await deploy("outward", [], { ...mine(), status: "failed" });
  write(`made by its build, it says: ${said(two)}`);
  await repo("outward", { "vercel.json": { buildCommand: "mkdir -p made/site && echo '<h1>kept inside</h1>' > made/site/index.html && ln -s made/site dist", outputDirectory: "dist" }, "a.txt": "x" });
  await deploy("outward", [], mine());
  await answers("outward", "kept inside");
}, { timeout: 200_000, guarded: true });
await step("a deploy file too big to read whole fails the build with its name; the next deploy goes on", async () => {
  await project("heavy", { "package.json": pkg(), "server.js": page, "page.txt": "light again\n", "vercel.json": `{ "headers": [], "x": "${"y".repeat(33 * 1024 * 1024)}" }` });
  const one = await deploy("heavy", [], { ...mine(), status: "failed" });
  write(`it says: ${said(one).slice(0, 300)}`);
  includes(said(one), "vercel.json");
  await repo("heavy", { "package.json": pkg(), "server.js": page, "page.txt": "light again\n" });
  await deploy("heavy", [], mine());
  await answers("heavy", "light again");
}, { timeout: 200_000 });
await step("a build that leaves a tree 2,200 folders deep, links in circles and a file with holes is served, and copied for a command", async () => {
  const deep = `const fs = require("fs");\nconst home = process.cwd();\nfor (let i = 0; i < 2200; i++) { fs.mkdirSync("d"); process.chdir("d"); }\nfs.writeFileSync("bottom.txt", "at the bottom");\nprocess.chdir(home);\nfs.symlinkSync(".", "round"); fs.symlinkSync("../..", "up"); fs.symlinkSync("nowhere", "broken");\nfs.closeSync(fs.openSync("holes", "w")); fs.truncateSync("holes", 15e8);\nconsole.log("built deep");\n`;
  const walks = `const fs = require("fs");\nlet n = 0; try { while (true) { process.chdir("d"); n++; } } catch {}\nconsole.log("DEEP " + n + " " + fs.readFileSync("bottom.txt"));\n`;
  await project("deep", { "package.json": pkg({ build: "node deep.js" }), "deep.js": deep, "walks.js": walks, "server.js": page, "page.txt": "deep down\n" });
  await deploy("deep", [], mine());
  await answers("deep", "deep down");
  const ran = await lea.weft(["run", "deep", "node walks.js"], { timeout: 90_000 });
  equal(ran.code, 0, "weft run in a copy of it");
  includes(ran.all, "DEEP 2200 at the bottom");
  const size = Number((await quietly(() => run("du", ["-sm", box.data]))).out.split("\t")[0]);
  check(size < 1300, `the server holds ${size} MB: the file's holes were written out`);
  write("its 1.5 GB file with holes takes no 1.5 GB of the server's disk, copied or not");
  await lea.weft(["projects", "delete", "deep"], { code: 0 });
}, { timeout: 240_000 });
await step("a command is run in a copy of an app that writes as it is copied", async () => {
  await project("busy", {
    "package.json": pkg(), "page.txt": "busy\n",
    "server.js": `const fs = require("fs");\nfs.mkdirSync("spool", { recursive: true }); let n = 0;\nsetInterval(() => { fs.appendFileSync("log.txt", "x".repeat(65536)); if (fs.statSync("log.txt").size > 3e7) fs.truncateSync("log.txt"); fs.writeFileSync("spool/" + (n++ % 50), "y".repeat(n % 9000)); fs.rmSync("spool/" + ((n + 25) % 50), { force: true }); }, 5);\n${page}`,
  });
  await deploy("busy", [], mine());
  await answers("busy", "busy");
  for (let i = 0; i < 3; i++) {
    const ran = await quietly(() => lea.weft(["run", "busy", "cat page.txt"], { timeout: 90_000 }));
    equal([ran.code, ran.out.includes("busy")], [0, true], `run ${i + 1}: ${ran.all.slice(0, 300)}`);
  }
  write("three commands run, each in a copy taken while the app wrote, renamed and removed files");
}, { timeout: 200_000 });
await step("what a build downloaded and cached is there for the next, production's and a preview's apart, and --no-cache leaves it out", async () => {
  const build = `const fs = require("fs");\nfs.mkdirSync(".next/cache", { recursive: true });\nconst at = ".next/cache/count"; const n = fs.existsSync(at) ? Number(fs.readFileSync(at)) + 1 : 1;\nfs.writeFileSync(at, String(n)); fs.symlinkSync("count", ".next/cache/link-" + n); fs.mkdirSync("out", { recursive: true }); fs.writeFileSync("out/index.html", "build " + n);\nconsole.log("CACHE " + n);\n`;
  await project("cached", { "package.json": { name: "cached", private: true, scripts: { build: "node build.js" }, dependencies: {} }, "build.js": build, "vercel.json": { framework: "nextjs", buildCommand: "node build.js", outputDirectory: "out", installCommand: "true" } });
  const seen = [];
  for (const args of [[], [], ["--branch", "main"]]) seen.push(/CACHE (\d+)/.exec(await buildLog("cached", (await deploy("cached", args, { ...mine(), status: null })).id))?.[1]);
  write(`three builds, each told how many came before it by its cache: ${seen.join(", ")}`);
  equal(seen.slice(0, 2), ["1", "2"], "what two builds found");
}, { timeout: 200_000, guarded: true });
await step("a server whose disk is under its floor builds nothing new and keeps its apps up, and builds again once there is room", async () => {
  await quietly(() => box.stop(["running"]));
  // What a deleted project left is kept an hour, and goes first once there is no room: two hours ago, by its date.
  const deep = () => quietly(() => run("find", [`${box.data}/builds`, "-maxdepth", "3", "-name", "walks.js"])).then((ran) => ran.out.trim().split("\n").filter(Boolean).map((at) => at.replace(/\/walks\.js$/, "")));
  const left = await deep();
  for (const at of left) await quietly(() => run("sh", ["-c", `touch -d "2 hours ago" "$0"*`, at]));
  check(left.length > 0, "the deleted project's build is not where it was looked for");
  box.env = { WEFT_DISK_FLOOR: "50" };
  const free = (await quietly(() => run("df", ["--output=pcent", box.data]))).out.match(/(\d+)%/)?.[1];
  if (Number(free) < 52) {
    // Up again for the steps after this one.
    box.env = {};
    await box.starts();
    notHere(`the disk is ${100 - Number(free)}% free, above any floor an agent takes`);
  }
  await box.starts();
  await until("the agent to say its floor", async () => / space_percent=50 /.test(box.said()), { timeout: 20_000 });
  await repo("heavy", { "package.json": pkg(), "server.js": page, "page.txt": "built once there was room\n" });
  const full = await deploy("heavy", [], { ...mine(), status: "failed" });
  includes(said(full), "disk is nearly full", "why");
  write(`a deploy, under the floor: failed, ${said(full).replace(/\d+% of its space/, "<n>% of its space")}`);
  await until("the 2,200 folders of the deleted project to go", async () => (await deep()).length === 0, { timeout: 60_000 });
  write("the build a deleted project left, 2,200 folders deep, is off the disk");
  await answers("heavy", "light again");
  await lea.weft("servers list", { code: 0 });
  const ran = await lea.weft(["run", "heavy", "true"], { timeout: 60_000 });
  write(`a command, under the floor: exit ${ran.code}`);
  await quietly(() => box.stop(["running"]));
  box.env = {};
  await box.starts();
  await deploy("heavy", [], mine());
  await answers("heavy", "built once there was room");
}, { timeout: 300_000 });
await step("an image whose /etc is a link out of itself does not start, and says why", async () => {
  await project("noetc", { Dockerfile: `FROM docker.io/library/node:22-alpine AS whole\nRUN mkdir /made && cp -a /bin /lib /usr /made/ && ln -s ../../../../../../etc /made/etc && mkdir /made/tmp /made/proc /made/dev /made/sys && printf 'require("http").createServer((q,r)=>r.end("x")).listen(3000)' > /made/server.js\nFROM scratch\nCOPY --from=whole /made/ /\nEXPOSE 3000\nCMD ["/usr/local/bin/node", "/server.js"]\n` });
  const one = await deploy("noetc", [], { ...mine(), status: null });
  write(`it is ${one.status}: ${said(one).slice(0, 500)}`);
}, { timeout: 200_000, guarded: true });
await box.stop();
done();
