// A static site as its visitors, its browser and its config meet it: clean URLs, redirects, rewrites, headers,
// conditions, images, caching, compression, ranges, and what a deploy warns of.
// Core: the other kind of app, which the router serves from files with no process
// Covers: crates/adapters/{config-vercel,images}
// Covers: bins/router/src/{files,transforms,prefixed,route_vars,matching,gzip,images,image_work,remote_images}
// Covers: bins/router/src/{kept_images,page_cache,page_body,percent,output,routed}
// Covers: crates/domain/src/{images,route_env,route_pattern,routing,deploy_regex,canonical_path,url_style,transforms}
// Covers: crates/domain/src/{negotiation,condition_check,output_conditions,config_warning,vercel_routes,remote_images}
// Covers: crates/domain/src/default_routes web/dashboard/src/config-warnings
import zlib from "node:zlib";
import { area, ask, check, deploy, done, E, equal, hostOf, includes, lacks, repo, serves, step, until, visit, weft, write, put, commit, push, ZONE } from "../lib.mjs";
import fs from "node:fs";
import { Server } from "../team.mjs";

area("site", "A static site: what its visitors get", { told: true });
const long = Array.from({ length: 400 }, (_, i) => `<p>line ${i} of a page worth compressing</p>`).join("\n");
const config = {
  outputDirectory: "public",
  cleanUrls: true,
  trailingSlash: false,
  regions: ["iad1"],
  redirects: [
    { source: "/old", destination: "/about", permanent: true },
    { source: "/moved", destination: "/about", permanent: false },
    { source: "/gone", destination: "https://example.com/new", statusCode: 301 },
    { source: "/posts/:slug", destination: "/blog/:slug", permanent: false },
    { source: "/team", has: [{ type: "query", key: "lang", value: "(?<lang>de|fr)" }], destination: "/:lang/team", permanent: false },
    { source: "/private", missing: [{ type: "cookie", key: "member" }], destination: "/about", permanent: false },
  ],
  rewrites: [
    { source: "/docs/:path*", destination: "/guide" },
    { source: "/hello/:name", destination: "/about" },
    { source: "/beta", has: [{ type: "header", key: "x-beta", value: "yes" }], destination: "/guide" },
    { source: "/outside/:path*", destination: "https://example.com/:path*" },
  ],
  headers: [
    { source: "/(.*)", headers: [{ key: "x-walk", value: "site" }] },
    { source: "/about", headers: [{ key: "cache-control", value: "public, max-age=60" }, { key: "x-frame-options", value: "DENY" }] },
    { source: "/guide", has: [{ type: "query", key: "print" }], headers: [{ key: "x-print", value: "1" }] },
  ],
  images: { sizes: [64, 128], formats: ["image/webp"], remotePatterns: [{ protocol: "https", hostname: "images.example.com" }] },
};
const work = await repo("pages", {
  "vercel.json": config,
  "secret.txt": "not in public/\n",
  "public/index.html": "<h1>pages v1</h1>\n",
  "public/about.html": "<h1>about</h1>\n",
  "public/guide.html": `<h1>guide</h1>\n${long}\n`,
  "public/private.html": "<h1>members</h1>\n",
  "public/404.html": "<h1>nothing here</h1>\n",
  "public/blog/hello.html": "<h1>hello, post</h1>\n",
  "public/de/team.html": "<h1>das Team</h1>\n",
  "public/data.json": '{"a":1}\n',
  "public/style.css": "body { color: red }\n".repeat(80),
  "public/photo.png": fs.readFileSync(`${E}/work/site/public/photo.png`),
});

let host;
await step("a project is made from the CLI and its first deploy goes live", async () => {
  await weft("projects create pages --repo acme/pages", { code: 0 });
  await deploy("pages");
  host = hostOf((await weft("--json projects get pages", { code: 0 })).json().url);
  const answer = await serves(host, "/", (a) => a.status === 200);
  includes(answer.text, "pages v1");
  equal(answer.headers["x-walk"], "site", "the header vercel.json sets on every path");
});
await step("a deploy says which keys of vercel.json it does not apply", async () => {
  await until("it to be said to run", async () => /running/.test((await weft("deployments list pages")).out));
  const ran = await weft("deployments list pages", { code: 0 });
  includes(ran.out, /regions/, "the deployment's warnings");
});
await step("clean URLs: /about serves about.html, and /about.html is sent to /about", async () => {
  const about = await visit(host, "/about");
  equal(about.status, 200, "/about");
  includes(about.text, "about");
  equal(about.headers["cache-control"], "public, max-age=60", "the header its own rule sets");
  equal(about.headers["x-frame-options"], "DENY", "the other header its own rule sets");
  const html = await visit(host, "/about.html");
  equal([html.status, html.headers.location], [308, "/about"], "/about.html");
  const slash = await visit(host, "/about/");
  equal([slash.status, slash.headers.location], [308, "/about"], "/about/ with trailingSlash false");
});
await step("redirects: permanent, temporary, with a status of its own, to another site, and with a parameter", async () => {
  const at = async (path, headers) => {
    const a = await visit(host, path, { headers });
    return [a.status, a.headers.location];
  };
  equal(await at("/old"), [308, "/about"], "/old");
  equal(await at("/moved"), [307, "/about"], "/moved");
  equal(await at("/gone"), [301, "https://example.com/new"], "/gone");
  equal(await at("/posts/hello"), [307, "/blog/hello"], "/posts/hello");
  // Written down as it is: on main the visitor's query is left behind, where Next.js's own redirects keep it.
  await at("/old?from=mail");
});
await step("conditions: a redirect only with a query, and one only without a cookie", async () => {
  const team = await visit(host, "/team?lang=de");
  equal(team.status, 307, "/team?lang=de");
  includes(team.headers.location, "/de/team", "where it goes");
  equal((await visit(host, "/team?lang=es")).status, 404, "/team?lang=es, which no rule matches");
  equal((await visit(host, "/private")).status, 307, "/private without the cookie");
  equal((await visit(host, "/private", { headers: { cookie: "member=1" } })).status, 200, "/private with the cookie");
}, { guarded: true });
await step("rewrites to a path answer there without a redirect, and with a header asked for only where it is sent", async () => {
  const docs = await visit(host, "/docs/any/page");
  equal(docs.status, 200, "/docs/any/page");
  includes(docs.text, "<h1>guide</h1>");
  equal((await visit(host, "/hello/ada")).status, 200, "/hello/ada");
  equal((await visit(host, "/beta", { headers: { "x-beta": "yes" } })).status, 200, "/beta with its header");
  equal((await visit(host, "/beta")).status, 404, "/beta without it");
}, { guarded: true });
await step("a rewrite to another site is passed on there", async () => {
  const answer = await visit(host, "/outside/page");
  check(answer.status === 200, `answered ${answer.status} ${answer.text.trim()}`);
}, { known: "the router answers 502 \"Rewrites to other hosts are not supported on Weft yet.\" (bins/router/src/routed.rs); a PRD gap, as Vercel proxies them" });
await step("a header rule with a condition sets its header only when the condition holds", async () => {
  equal((await visit(host, "/guide?print=1")).headers["x-print"], "1", "with ?print");
  equal((await visit(host, "/guide")).headers["x-print"], undefined, "without it");
});
await step("a path with no file gets the site's own 404 page", async () => {
  const answer = await visit(host, "/nothing/here");
  equal(answer.status, 404, "the status");
  includes(answer.text, "nothing here");
});
await step("files outside the output are never served, whatever the path says", async () => {
  for (const path of ["/secret.txt", "/vercel.json", "/../vercel.json", "/%2e%2e/vercel.json", "/..%2fvercel.json", "/%2e%2e%2f%2e%2e%2f%2e%2e%2fetc%2fpasswd", "/.git/config", "/%00"]) {
    const raw = await new Promise((yes, no) => {
      // The path as it is, which URL parsing would tidy.
      import("node:http").then(({ default: http }) => {
        http.request({ hostname: "127.0.0.1", port: 8080, path, headers: { host }, agent: false }, (res) => {
          let text = "";
          res.on("data", (d) => (text += d)).on("end", () => yes({ status: res.statusCode, text }));
        }).on("error", no).end();
      });
    });
    write(`> GET ${host}${path}\n< ${raw.status}\n${raw.text.slice(0, 200)}`);
    check([400, 404].includes(raw.status), `${path} answered ${raw.status}`);
    lacks(raw.text, /root:|not in public|outputDirectory/, path);
  }
}, { guarded: true });
await step("HEAD answers as GET does, with no body", async () => {
  const head = await visit(host, "/about", { method: "HEAD" });
  equal([head.status, head.bytes.length], [200, 0], "HEAD /about");
  equal(head.headers["content-type"], (await visit(host, "/about")).headers["content-type"], "its type");
});
await step("a browser that has a page already is answered 304", async () => {
  const first = await visit(host, "/about");
  check(first.headers.etag, "no ETag on /about");
  const again = await visit(host, "/about", { headers: { "if-none-match": first.headers.etag } });
  equal([again.status, again.bytes.length], [304, 0], "asked again with its ETag");
});
await step("text is compressed for browsers that take gzip, and only for them", async () => {
  const zipped = await visit(host, "/guide", { headers: { "accept-encoding": "gzip, br" } });
  equal(zipped.headers["content-encoding"], "gzip", "its encoding");
  const plain = await visit(host, "/guide");
  equal(plain.headers["content-encoding"], undefined, "without accept-encoding");
  equal(zlib.gunzipSync(zipped.bytes).toString(), plain.text, "what it unpacks to");
  includes(plain.headers.vary ?? "", /accept-encoding/i, "Vary");
});
await step("a range of a file is answered as HTTP lets it be: the part (206), or the whole file", async () => {
  const part = await visit(host, "/style.css", { headers: { range: "bytes=0-9" } });
  check([200, 206].includes(part.status), `answered ${part.status}`);
  write(`a range of 10 bytes answered ${part.status}, ${part.bytes.length} bytes`);
  if (part.status === 206) equal(part.text, "body { col", "the first ten bytes");
});
await step("/_vercel/image resizes a picture the site holds, to the sizes and formats it lists", async () => {
  const webp = await visit(host, "/_vercel/image?url=%2Fphoto.png&w=64&q=75", { headers: { accept: "image/webp" } });
  equal([webp.status, webp.headers["content-type"]], [200, "image/webp"], "a listed width as WebP");
  equal(webp.bytes.subarray(8, 12).toString(), "WEBP", "the picture's own first bytes");
  equal((await visit(host, "/_vercel/image?url=%2Fphoto.png&w=65&q=75")).status, 400, "a width images.sizes does not list");
  equal((await visit(host, "/_vercel/image?url=%2Fmissing.png&w=64&q=75")).status, 404, "a picture that is not there");
  equal((await visit(host, `/_vercel/image?url=%2F${"a".repeat(3072)}.png&w=64&q=75`)).status, 400, "an address longer than any picture's");
});
await step("/_vercel/image fetches no remote picture its patterns do not allow, and none at a private address", async () => {
  for (const url of ["https://evil.example.net/a.png", "http://127.0.0.1:4700/healthz", "http://169.254.169.254/latest/meta-data/", "//evil.example.net/a.png"]) {
    const answer = await visit(host, `/_vercel/image?url=${encodeURIComponent(url)}&w=64&q=75`);
    check(answer.status >= 400 && answer.status < 500, `${url} answered ${answer.status}`);
  }
}, { guarded: true });
await step("a name nobody deployed says so, and so does one with a strange Host", async () => {
  equal((await visit(`nobody.${ZONE}`, "/")).status, 404, "a name nobody has");
  const odd = await ask("http://x/", { to: "127.0.0.1:8080", host: `${host}.evil.test` });
  equal(odd.status, 404, "a name that only starts like the project's");
});
await step("a new deploy is served in place of the last, and old pages go", async () => {
  put(work, { "public/index.html": "<h1>pages v2</h1>\n", "public/new.html": "<h1>new</h1>\n" });
  fs.rmSync(`${work}/public/blog`, { recursive: true });
  await commit(work, "v2");
  await push(work, "pages");
  await deploy("pages");
  await serves(host, "/", (a) => a.text.includes("v2"));
  equal((await visit(host, "/new")).status, 200, "/new");
  equal((await visit(host, "/blog/hello")).status, 404, "a page v2 does not have");
});
await step("a deploy whose vercel.json cannot be read fails, says why, and leaves the site as it was", async () => {
  put(work, { "vercel.json": '{ "outputDirectory": "public", "redirects": [{ "source": "/a" }] }' });
  await commit(work, "broken");
  await push(work, "pages");
  const failed = await deploy("pages", [], { status: "failed" });
  write(`failed: ${failed.error ?? JSON.stringify(failed.failure ?? "")}`);
  includes((await visit(host, "/")).text, "v2", "production");
});
await step("a rewrite is not followed while its server cannot read the variable it fills, and is once it can", async () => {
  await repo("fills", { "vercel.json": { outputDirectory: "public", rewrites: [{ source: "/read/:page", destination: "/$SECTION/:page", env: ["SECTION"] }] }, "public/handbook/one.html": "<h1>page one</h1>\n" });
  await weft("projects create fills --repo acme/fills", { code: 0 });
  await weft("env set fills SECTION handbook", { code: 0 });
  const { id } = await deploy("fills");
  const at = hostOf((await weft("--json projects get fills", { code: 0 })).json().url);
  includes((await serves(at, "/read/one.html", (a) => a.status === 200)).text, "page one");
  // srv_a's router has read them and keeps them, and other areas' visitors use it: one more is started, on a copy.
  const beside = new Server({ name: "fills", address: "127.0.0.56", plain: true });
  const project = fs.readdirSync(`${E}/data-a/builds`).find((one) => fs.existsSync(`${E}/data-a/builds/${one}/${id}.deploy.json`));
  fs.cpSync(`${E}/data-a/builds/${project}`, `${beside.data}/builds/${project}`, { recursive: true, verbatimSymlinks: true });
  fs.copyFileSync(`${E}/data-a/routes.json`, `${beside.data}/routes.json`);
  const kept = `${beside.data}/builds/${project}/${id}.route-env.json`;
  fs.renameSync(kept, `${kept}.away`);
  // A link that points to itself: there, and no read of it works.
  fs.symlinkSync(kept, kept);
  beside.router();
  try {
    const refused = await until("the second router to answer", () => beside.visit(at, "/read/one.html").catch(() => false), { timeout: 20_000 });
    equal([refused.status, refused.text.trim()], [503, "This app is not ready on this server yet. Try again in a moment."], "what a visitor is answered");
    const said = beside.said("router").split("\n").find((line) => line.includes("cannot be served") && line.includes(id));
    for (const word of [project, id, kept]) includes(said ?? "", word, "the router's log");
    lacks(beside.said("router"), "handbook", "the router's log");
    fs.renameSync(`${kept}.away`, kept);
    includes((await beside.visit(at, "/read/one.html")).text, "page one", "the first visitor once it can be read");
  } finally {
    await beside.stop();
  }
  await weft("projects delete fills", { code: 0 });
});
await step("the repository of flow 1 (docs/e2e.md): clean URLs, a redirect, a header, an image", async () => {
  await weft("projects create site --repo acme/site", { code: 0 });
  await deploy("site");
  const at = hostOf((await weft("--json projects get site", { code: 0 })).json().url);
  const front = await serves(at, "/", (a) => a.status === 200);
  equal(front.headers["x-weft-e2e"], "site", "its header");
  equal((await visit(at, "/old")).headers.location, "/about", "/old");
});
done();
