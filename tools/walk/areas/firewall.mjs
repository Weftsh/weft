// Each project's firewall and rate limit, for visitors behind a proxy the router trusts (127.0.0.1 here).
// Covers: crates/*/src/firewall crates/domain/src/{ip_net,rate_counts,cloudflare} crates/contracts/src/catalog_firewall
// Covers: bins/router/src/{firewall,limiter,proxy_v2,peers,remote} bins/control-plane/src/http/firewall
// Covers: crates/adapters/postgres/src/firewall bins/cli/src/{firewall,args_firewall}
// Covers: web/dashboard/src/{firewall,firewall-words,cloudflare-in-front}
import { address, area, check, deploy, done, equal, includes, quietly, repo, serves, step, until, visit, weft } from "../lib.mjs";

area("firewall", "Addresses a project lets in, refuses and holds to a rate");
// The one address the router takes a visitor's address from, as a load balancer's (walk.sh).
const PROXY = "127.0.0.9";
let gate;
const from = (visitor, at = "/", options = {}) => visit(gate, at, { from: PROXY, headers: { "x-forwarded-for": visitor, "x-forwarded-proto": "http" }, ...options });
const soon = (visitor, status) => until(`${visitor} to be answered ${status}`, async () => (await from(visitor)).status === status, { timeout: 20_000, every: 300 });

await step("with no rules everyone is let in, and the app is told the visitor's own address", async () => {
  await repo("gate", {
    "server.js": 'require("node:http").createServer((q, r) => { r.setHeader("content-type", "text/plain"); r.end(`gate v1 ${q.url} xff=${q.headers["x-forwarded-for"]} real=${q.headers["x-real-ip"]} proto=${q.headers["x-forwarded-proto"]} host=${q.headers["x-forwarded-host"]}`); }).listen(process.env.PORT);',
    "package.json": { name: "gate", scripts: { start: "node server.js" } },
  });
  await weft("projects create gate --repo acme/gate", { code: 0 });
  await deploy("gate");
  gate = await address("gate");
  await serves(gate, "/", (a) => a.status === 200);
  await weft("firewall show gate", { code: 0 });
  includes((await from("198.51.100.4")).text, "198.51.100.4");
  // What a visitor makes up goes no further than the proxy that added the last address.
  includes((await from("1.2.3.4, 198.51.100.4")).text, "198.51.100.4");
});
await step("an allowed range lets in only itself, and a block inside it wins", async () => {
  await weft("firewall allow gate 198.51.100.0/24", { code: 0 });
  await weft("firewall block gate 198.51.100.66", { code: 0 });
  await weft("firewall show gate", { code: 0 });
  await soon("198.51.100.66", 403);
  equal((await from("198.51.100.4")).status, 200, "an address in the range");
  equal((await from("198.51.100.66")).status, 403, "the blocked address inside it");
  equal((await from("203.0.113.7")).status, 403, "an address outside it");
  equal((await visit(gate)).status, 403, "this machine's own");
});
await step("only the address the proxy added counts: one a visitor writes in the header does not get them in", async () => {
  equal((await from("203.0.113.7, 198.51.100.4")).status, 200, "the proxy says 198.51.100.4");
  equal((await from("198.51.100.4, 203.0.113.7")).status, 403, "the proxy says 203.0.113.7");
});
await step("a rule that is no address is refused, and a rule taken away no longer holds", async () => {
  for (const range of ["everyone", "198.51.100.0/33", "10.0.0", "::/200"]) await weft(["firewall", "block", "gate", range], { code: 3 });
  await weft("firewall remove gate 198.51.100.0/24", { code: 0 });
  await weft("firewall remove gate 198.51.100.66", { code: 0 });
  await weft("firewall remove gate 198.51.100.66");
  await soon("203.0.113.7", 200);
});
await step("each address is held to its rate, told when to come back, and another address is not held for it", async () => {
  await weft("firewall limit gate 3 --per 60", { code: 0 });
  const five = async (visitor) => {
    const answers = [];
    for (let i = 0; i < 5; i += 1) answers.push(await from(visitor));
    return answers;
  };
  // Another address says when the router has the limit: one that had asked before it would have sent some uncounted.
  await quietly(() => until("the limit to be held", async () => (await five("198.51.100.99")).some((a) => a.status === 429), { timeout: 30_000 }));
  const met = await five("198.51.100.100");
  equal(met.map((a) => a.status), [200, 200, 200, 429, 429], "five requests at three a minute");
  const wait = Number(met[4].headers["retry-after"]);
  check(wait > 0 && wait <= 60, `Retry-After is ${met[4].headers["retry-after"]}`);
  equal((await from("198.51.100.250")).status, 200, "another address");
  await weft("firewall limit gate off", { code: 0 });
  await weft("firewall limit gate 0", { code: 3 });
});
await step("with Cloudflare in front, a custom domain answers Cloudflare's addresses alone and the project's own name anyone", async () => {
  await weft("domains add gate gate.walk.example.org", { code: 0 });
  await serves("gate.walk.example.org", "/", (a) => a.status === 200);
  await weft("firewall cloudflare gate on", { code: 0 });
  await until("the domain to refuse this machine", async () => (await visit("gate.walk.example.org", "/", { from: PROXY, headers: { "x-forwarded-for": "203.0.113.7", "x-forwarded-proto": "http" } })).status === 403, { timeout: 20_000 });
  await visit("gate.walk.example.org", "/", { from: PROXY, headers: { "x-forwarded-for": "203.0.113.7", "x-forwarded-proto": "http" } });
  const through = await visit("gate.walk.example.org", "/", { from: PROXY, headers: { "x-forwarded-for": "173.245.48.5", "x-forwarded-proto": "http", "cf-connecting-ip": "203.0.113.9" } });
  equal(through.status, 200, "a request from Cloudflare's address");
  includes(through.text, "203.0.113.9");
  equal((await visit(gate, "/", { from: PROXY, headers: { "x-forwarded-for": "203.0.113.7", "x-forwarded-proto": "http", "cf-connecting-ip": "203.0.113.9" } })).status, 200, "its own name");
  await weft("firewall cloudflare gate off", { code: 0 });
  await weft("firewall show gate", { code: 0 });
});
done();
