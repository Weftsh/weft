// What anyone may ask of the control plane with no key, the API's own document, and writes sent twice.
import fs from "node:fs";
import { api, area, ask, check, CP, done, equal, includes, lacks, sha256, step, TREE, titled, weft, write } from "../lib.mjs";

area("tools", "The keyless tools, the API's document, and writes that happen once");
const tool = (name, body, options = {}) =>
  ask(`${CP}/api/tools/${name}`, { method: "POST", who: "anyone", body: typeof body === "string" ? body : JSON.stringify(body), headers: { "content-type": "application/json" }, max: 5000, ...options });

await step("the control plane says it is well, and what it is", async () => {
  equal((await ask(`${CP}/healthz`)).status, 200, "/healthz");
  equal((await ask(`${CP}/nothing-here-at-all`, { headers: { accept: "application/json" } })).status, 404, "a page that is not there");
  equal((await api("GET", "/v1/nothing", {})).status, 404, "an operation that is not there");
  equal((await api("GET", "/v1/projects", { token: null })).status, 401, "a call with no token");
  equal((await api("GET", "/v1/projects", { token: "wpt1.made-up", who: "a made-up token" })).status, 401, "a call with a made-up token");
});
await step("the vercel.json checker reads every key as a deploy would", async () => {
  const good = await tool("vercel-json-check", { vercel_json: { cleanUrls: true, redirects: [{ source: "/a", destination: "/b" }], functions: { "api/*.js": { maxDuration: 10 } }, regions: ["fra1"], crons: [{ path: "/api/tick", schedule: "0 5 * * *" }] } });
  equal(good.status, 200, "a file Weft takes");
  await tool("vercel-json-check", { vercel_json: { redirects: "not a list" } });
  await tool("vercel-json-check", {});
  await tool("vercel-json-check", { vercel_json: '{"cleanUrls": tru' });
});
await step("the savings, server size, domain and Dockerfile tools answer an agent with no key", async () => {
  const savings = await tool("vercel-savings", { team_seats: 3, monthly_bandwidth_gb: 200, function_gb_hours: 40, function_invocations: 2_000_000, image_optimizations: 8000, build_minutes: 120 });
  equal(savings.status, 200, "vercel-savings");
  const size = await tool("vps-size", { framework: "next", productions: 1, previews: 2, monthly_bandwidth_gb: 50, database: "none" });
  equal(size.status, 200, "vps-size");
  const domain = await tool("domain-check", { domain: "www.shop.example.com" });
  equal(domain.status, 200, "domain-check");
  includes(domain.text, "letsencrypt");
  const file = await tool("nextjs-dockerfile", { package_manager: "pnpm", node_major: 22 });
  equal(file.status, 200, "nextjs-dockerfile");
  includes(file.text, "node:22-alpine");
});
await step("a wrong body is refused with the shape wanted, a huge one and one that is not JSON are refused too", async () => {
  for (const [name, body] of [["vercel-savings", { team_seats: -1 }], ["vps-size", { framework: "next", productions: 0 }], ["domain-check", {}], ["nextjs-dockerfile", { package_manager: "bower" }]]) {
    equal((await tool(name, body)).status, 400, `${name} given ${JSON.stringify(body)}`);
  }
  equal((await tool("domain-check", "{not json")).status, 400, "not JSON");
  const huge = await tool("domain-check", { domain: "a".repeat(200_000) });
  check(huge.status === 400 || huge.status === 413, `200 KB was answered ${huge.status}`);
  await tool("domain-check", { domain: 'x"; rm -rf /; echo "' });
});
await step("another site's page may call the tools, and only them", async () => {
  const before = await ask(`${CP}/api/tools/domain-check`, { method: "OPTIONS", headers: { origin: "https://weft.sh", "access-control-request-method": "POST", "access-control-request-headers": "content-type" } });
  check(before.status === 200 || before.status === 204, `the preflight answered ${before.status}`);
  equal(before.headers["access-control-allow-origin"], "*", "who may read the answer");
  const api_ = await ask(`${CP}/v1/projects`, { method: "OPTIONS", headers: { origin: "https://evil.example", "access-control-request-method": "GET", "access-control-request-headers": "authorization" } });
  check(!api_.headers["access-control-allow-origin"], "the API itself lets another site's page read it");
});
await step("the API's OpenAPI document is the one in the repository, and needs no token", async () => {
  const served = await ask(`${CP}/v1/openapi.json`, { short: () => "the document, its operations below" });
  equal(served.status, 200, "/v1/openapi.json");
  equal(sha256(served.text), sha256(fs.readFileSync(`${TREE}/docs/openapi.json`, "utf8")), "the document's hash");
  const said = served.json();
  write(`OpenAPI ${said.openapi}: ${Object.keys(said.paths).length} paths, ${Object.values(said.paths).flatMap((p) => Object.keys(p)).length} operations`);
  write(Object.entries(said.paths).flatMap(([at, how]) => Object.keys(how).map((m) => `${m.toUpperCase()} ${at}`)).sort().join("\n"));
});
await step("a write sent twice with one Idempotency-Key happens once; another body under it is refused", async () => {
  const send = (key, body) => api("POST", "/v1/projects", { body, headers: { "idempotency-key": key } });
  const first = await send("walk-create", { name: "once", repo: "acme/once" });
  equal(first.status, 201, "the first");
  const again = await send("walk-create", { name: "once", repo: "acme/once" });
  equal([again.status, again.text], [first.status, first.text], "the second, word for word");
  const other = await send("walk-create", { name: "twice", repo: "acme/twice" });
  check(other.status >= 400, `another body under the same key answered ${other.status}`);
  equal((await send("walk-create-2", { name: "once", repo: "acme/once" })).status, 409, "the same project under a key of its own");
  await weft("--idempotency-key walk-cli projects create once-cli --repo acme/once", { code: 0 });
  await weft("--idempotency-key walk-cli projects create once-cli --repo acme/once", { code: 0 });
  equal((await weft("--json projects list", { code: 0, short: (list) => `those named once*: ${JSON.parse(list).map((p) => p.name).filter((n) => /^once/.test(n)).join(" ")}` })).json().filter((p) => p.name === "once-cli").length, 1, "projects named once-cli");
});
await step("the CLI says what it is, its commands, and what is mistyped", async () => {
  await weft("--version", { code: 0 });
  const help = await weft("--help", { code: 0 });
  includes(help.out, "deploy");
  await weft("deplyo shop", { code: 2 });
  await weft("projects create", { code: 2 });
  await weft("projects list", { api: "http://127.0.0.1:9", code: 7 });
  await weft("projects list", { token: "not-a-token", as: "a wrong token", code: 4 });
  await weft("projects get nothing-here", { code: 5 });
  await weft("whoami", { code: 0 });
  const said = await weft("--json projects get nothing-here", { code: 5 });
  JSON.parse(said.out || said.err);
  lacks(said.all, "panicked");
});
await step("a request Weft's own pages would not send is refused, and its pages say what a browser may load", async () => {
  const page = await ask(`${CP}/`, { short: titled });
  includes(page.headers["content-security-policy"] ?? "", "default-src");
  write(`the dashboard's policy: ${page.headers["content-security-policy"]}`);
  const climbing = await ask(`${CP}/..%2f..%2fetc/passwd`);
  lacks(climbing.text, "root:");
  equal((await api("POST", "/v1/projects", { body: "{broken" })).status, 400, "a broken body");
});
await step("the marketplace says what there is and what is on its way, and starts nothing that is not ready", async () => {
  const catalog = (await weft("--json marketplace catalog", { code: 0, short: (out) => `${JSON.parse(out).length ?? JSON.parse(out).templates.length} templates` })).json();
  const templates = catalog.templates ?? catalog;
  check(templates.length > 0, "nothing in the marketplace");
  await weft("marketplace catalog", { code: 0 });
  const soon = templates.find((t) => t.availability === "coming_soon" || t.status === "coming_soon");
  if (soon) check((await weft(["marketplace", "provision", soon.id, "tl-soon"])).code !== 0, `${soon.id}, on its way, was started`);
  check((await weft(["marketplace", "provision", "nothing-like-it", "tl-none"])).code !== 0, "a template there is not was started");
  await weft("marketplace show tl-none", { code: 5 });
  await weft("marketplace list", { code: 0 });
});
done();
