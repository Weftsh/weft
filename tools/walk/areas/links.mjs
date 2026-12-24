// What a build holds behind links, as package managers, frameworks and people make them: a build output's functions and
// prerendered pages, a static site's files, folders and pictures, an image's own; and links that lead out of the build.
// Covers: crates/folders crates/domain/src/{build_output,build_output_check,output_within}
// Covers: bins/router/src/{files,file_body,build_root,output} crates/adapters/runc/src/{image,roots}
// Covers: crates/adapters/frameworks/src/statics
import fs from "node:fs";
import { address, area, built, deploy, done, E, equal, lacks, repo, serves, sleep, step, visit, weft, write } from "../lib.mjs";

area("links", "Files a build reaches through links", { told: true });
const photo = fs.readFileSync(`${E}/work/site/public/photo.png`);
const node = (type) => ({ runtime: "nodejs22.x", handler: "index.js", launcherType: "Nodejs", ...(type ? { type } : {}) });
const handler = `const fs = require("node:fs"), path = require("node:path");
let count = 0;
module.exports = (req, res) => res.end(\`rendered \${(count += 1) > 0} \${new URL(req.url, "http://x").pathname} with \${fs.readFileSync(path.join(__dirname, "data", "word.txt"), "utf8").trim()}\\n\`);
`;
/** The functions of a build output: one that renders, one that is a link to it, a page rendered ahead, one like it. */
const functions = {
  "functions/render.func/.vc-config.json": node(),
  "functions/render.func/index.js": handler,
  "functions/render.func/data": { link: "../../shared/data" },
  "functions/same.func": { link: "render.func" },
  "functions/ahead.func": { link: "render.func" },
  "functions/ahead.prerender-config.json": { expiration: 3600, fallback: "ahead.prerender-fallback.html" },
  "functions/ahead.prerender-fallback.html": "<h1>rendered ahead</h1>\n",
  "functions/late.func": { link: "render.func" },
  "functions/late.prerender-config.json": { expiration: 3600, fallback: "late.prerender-fallback.html" },
  "functions/late.prerender-fallback.html": { link: "ahead.prerender-fallback.html" },
  "shared/data/word.txt": "a word kept once\n",
};
const inside = (files) => Object.fromEntries(Object.entries(files).map(([name, text]) => [`prebuilt/${name}`, text]));
const builds = { buildCommand: "mkdir -p .vercel && cp -a prebuilt .vercel/output" };
const config = (routes) => ({ version: 3, routes });

/** What a path answers, in a line. */
async function look(host, at, headers = {}) {
  const got = await visit(host, at, { headers });
  return [got.status, /^(text|application\/json)/.test(got.headers["content-type"] ?? "text") ? got.text.trim() : got.headers["content-type"]];
}
await step("a build output: static files, a function, functions that are links to one, and pages rendered ahead", async () => {
  await repo("output", {
    "vercel.json": builds,
    ...inside({
      "config.json": config([{ handle: "filesystem" }, { src: "/.*", dest: "/render" }]),
      ...functions,
      "static/index.html": "<h1>home</h1>\n",
      "static/linked.html": { link: "index.html" },
      "static/photo.png": photo,
      "static/pictures/first.png": { link: "../photo.png" },
      "static/gallery": { link: "pictures" },
    }),
  });
  await weft("projects create output --repo acme/output", { code: 0 });
  const one = await deploy("output");
  for (const w of one.warnings ?? []) write(`warning: ${typeof w === "string" ? w : JSON.stringify(w)}`);
  const host = await address("output");
  await serves(host, "/", (a) => a.status === 200);
  equal(await look(host, "/"), [200, "<h1>home</h1>"], "/");
  equal(await look(host, "/linked.html"), [200, "<h1>home</h1>"], "a page that is a link to another");
  for (const at of ["/photo.png", "/pictures/first.png", "/gallery/first.png"]) equal(await look(host, at), [200, "image/png"], at);
  equal(await look(host, "/anything"), [200, "rendered true /anything with a word kept once"], "a function that reads a file through a link");
  equal(await look(host, "/same"), [200, "rendered true /same with a word kept once"], "a function that is a link to another");
  for (const at of ["/ahead", "/late"]) {
    const got = await visit(host, at);
    equal([got.status, got.text.trim(), got.headers["x-vercel-cache"]], [200, "<h1>rendered ahead</h1>", "PRERENDER"], at);
  }
});
await step("a build output of functions alone, with no static/ beside them: they answer, and so do the pages rendered ahead", async () => {
  await repo("onlyfuncs", { "vercel.json": builds, ...inside({ "config.json": config([{ handle: "filesystem" }, { src: "/.*", dest: "/render" }]), ...functions }) });
  await weft("projects create onlyfuncs --repo acme/onlyfuncs", { code: 0 });
  const one = await deploy("onlyfuncs");
  for (const w of one.warnings ?? []) write(`warning: ${typeof w === "string" ? w : JSON.stringify(w)}`);
  const host = await address("onlyfuncs");
  await serves(host, "/anything", (a) => a.status === 200);
  equal(await look(host, "/same"), [200, "rendered true /same with a word kept once"], "a function");
  equal(await look(host, "/ahead"), [200, "<h1>rendered ahead</h1>"], "a page rendered ahead");
  equal(await look(host, "/late"), [200, "<h1>rendered ahead</h1>"], "a page rendered ahead, its file a link");
});
await step("a build output whose functions/ leads back to a folder above it fails its own deploy, saying so, and the next one builds", async () => {
  await repo("again", { "vercel.json": builds, ...inside({ "config.json": config([{ handle: "filesystem" }]), ...functions, "functions/again": { link: ".." }, "static/index.html": "<h1>again</h1>\n" }) });
  await weft("projects create again --repo acme/again", { code: 0 });
  const one = await deploy("again", [], { status: "failed" });
  write(`failed: ${one.error}`);
  equal((await deploy("output")).status, "ready", "another project's next deploy");
});
await step("a static site whose folder is a link to the one its build made, with files, folders and pictures that are links", async () => {
  await repo("linked", {
    "vercel.json": { outputDirectory: "dist", cleanUrls: true, images: { sizes: [64], formats: ["image/webp"] } },
    dist: { link: "build/site" },
    "build/site/index.html": "<h1>linked</h1>\n",
    "build/site/about.html": { link: "index.html" },
    "build/site/img/photo.png": photo,
    "build/site/cover.png": { link: "img/photo.png" },
    "build/site/assets": { link: "img" },
    "build/site/beside.html": { link: "../../notes.html" },
    "build/site/machine.html": { link: "/etc/hostname" },
    "build/site/etc": { link: "/etc" },
    "notes.html": "<h1>beside the site, in the repository</h1>\n",
  });
  await weft("projects create linked --repo acme/linked", { code: 0 });
  await deploy("linked");
  const host = await address("linked");
  await serves(host, "/", (a) => a.status === 200);
  equal(await look(host, "/about"), [200, "<h1>linked</h1>"], "a page that is a link");
  for (const at of ["/img/photo.png", "/cover.png", "/assets/photo.png"]) equal(await look(host, at), [200, "image/png"], at);
  for (const at of ["%2Fcover.png", "%2Fassets%2Fphoto.png"]) {
    const small = await visit(host, `/_vercel/image?url=${at}&w=64&q=75`, { headers: { accept: "image/webp" } });
    equal([small.status, small.headers["content-type"]], [200, "image/webp"], `a picture resized through a link (${at})`);
  }
  equal((await visit(host, "/beside")).status, 404, "a file of the repository outside the site");
  for (const at of ["/machine", "/etc/hostname", "/etc/passwd"]) equal((await visit(host, at)).status, 404, `${at}, the server's own`);
}, { guarded: true });
await step("a site whose whole folder is a link out of the build shows nothing of the server", async () => {
  await repo("leaves", { "vercel.json": { outputDirectory: "dist" }, dist: { link: "/etc" }, "index.html": "<h1>leaves</h1>\n" });
  await weft("projects create leaves --repo acme/leaves", { code: 0 });
  await weft("--json deploy leaves", { code: 0 });
  const host = await address("leaves");
  const one = await built("leaves", { status: null });
  write(`the deployment is ${one.status}`);
  await sleep(6000);
  const got = await visit(host, "/hostname", { short: (text) => (text.trim() === fs.readFileSync("/etc/hostname", "utf8").trim() ? "the server's own /etc/hostname" : text.slice(0, 200)) });
  // The page that says no app is there names the site's own address, whose letters may hold a short name of the server's.
  lacks(got.text.replaceAll(host, ""), fs.readFileSync("/etc/hostname", "utf8").trim(), "a visitor's answer");
  equal(got.status, 404, "the server's /etc/hostname");
}, { guarded: true });
await step("an image whose app stands behind links of its own", async () => {
  await repo("current", {
    Dockerfile: `FROM docker.io/library/node:22-alpine\nWORKDIR /srv/releases/1\nCOPY server.js page.html ./\nRUN ln -s releases/1 /srv/current && ln -s /srv/current/page.html /srv/index.html\nWORKDIR /srv/current\nEXPOSE 3000\nCMD ["node", "/srv/current/server.js"]\n`,
    "server.js": `const fs = require("fs");\nrequire("http").createServer((req, res) => res.end([process.cwd(), fs.readFileSync("/srv/index.html", "utf8").trim(), fs.readdirSync("/srv").sort().join()].join(" | ") + "\\n")).listen(3000);\n`,
    "page.html": "<h1>release one</h1>\n",
  });
  await weft("projects create current --repo acme/current", { code: 0 });
  await deploy("current");
  const host = await address("current");
  equal((await serves(host, "/", (a) => a.status === 200)).text, "/srv/releases/1 | <h1>release one</h1> | current,index.html,releases\n", "what the app reads through its links");
}, { timeout: 200_000 });
await step("a repository that commits .weft-image, where its image's files go, as a link out of itself is built beside the others, which stay", async () => {
  await repo("crowd", {
    Dockerfile: `FROM docker.io/library/node:22-alpine\nWORKDIR /srv\nCOPY server.js .\nEXPOSE 3000\nCMD ["node", "server.js"]\n`,
    "server.js": `require("http").createServer((req, res) => res.end("crowd v1\\n")).listen(3000);\n`,
    ".weft-image": { link: "../.." },
  });
  await weft("projects create crowd --repo acme/crowd", { code: 0 });
  await deploy("crowd");
  equal((await serves(await address("crowd"), "/", (a) => a.status === 200)).text, "crowd v1\n", "what it answers");
  equal((await visit(await address("output"), "/linked.html")).status, 200, "a project built before it");
}, { timeout: 200_000, guarded: true });
done();
