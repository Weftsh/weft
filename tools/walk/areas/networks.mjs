// A team's apps calling each other by name, only where a private network lets them.
// Covers: crates/*/src/{networks,network} crates/domain/src/container_network crates/contracts/src/catalog_networks
// Covers: bins/control-plane/src/http/networks crates/adapters/postgres/src/networks
// Covers: bins/cli/src/{networks,args_networks}
// Covers: web/dashboard/src/{networks-page,network-card,network-words,new-network,make-private,private-address}
// Covers: web/sdk/src/network-types crates/adapters/runc/src/{network,network_upgrade}
// Covers: bins/agent/src/{hosts,caller_ports,table} bins/router/src/callers web/dashboard/app/networks
import { address, area, check, deploy, done, equal, includes, lacks, repo, serves, step, until, visit, weft } from "../lib.mjs";

area("networks", "Private networks between a team's apps");
let [front, shop, swap] = [];
const call = (project, path) => visit(front, `/call/${project}/${path}`);
const answers = (project, path, wanted, timeout = 45_000) =>
  serves(front, `/call/${project}/${path}`, (a) => (wanted instanceof RegExp ? wanted.test(a.text) : a.text.includes(wanted)), { timeout });

await step("two apps of a team, in no network, cannot call each other", async () => {
  await weft("projects create front --repo acme/front", { code: 0 });
  await weft("projects create shop --repo acme/shop", { code: 0 });
  await deploy("front");
  [front, shop] = [await address("front"), await address("shop")];
  await deploy("shop");
  await serves(shop, "/", (a) => a.status === 200);
  await answers("shop", "caller", /answered 403|ENOTFOUND shop\.internal/);
});
await step("in a network together, one calls the other by name, and the other is told who called", async () => {
  await weft("networks create backstage", { code: 0 });
  await weft("networks create backstage", { code: 6 });
  await weft("networks create Not_A_Name", { code: 3 });
  await weft("networks add backstage shop front", { code: 0 });
  await weft("networks show backstage", { code: 0 });
  const said = await answers("shop", "caller", "checked");
  includes(said.text, /called by team:\S+:project:front:\S+, checked, at shop/);
  check(/shop\.internal/.test((await visit(front, "/hosts", { short: (hosts) => hosts.split("\n").filter((l) => /\b(shop|front|billing)\b/.test(l)).join("\n") })).text), "the app's hosts file does not name shop.internal");
  includes((await visit(shop, "/caller", { headers: { "x-weft-caller": "eyJhbGciOiJub25lIn0.eyJzdWIiOiJmcm9udCJ9." } })).text, "called by no app");
  await weft("networks list", { code: 0 });
});
await step("a name no project has does not resolve, and a stranger on the internet cannot use an internal name", async () => {
  includes((await call("billing", "")).text, "could not be called");
  const outside = await visit("shop.internal", "/");
  equal(outside.status, 404, "shop.internal asked for from outside");
});
await step("a private project answers its network and nobody else", async () => {
  await weft("access private shop on", { code: 0 });
  await serves(shop, "/", (a) => a.status === 404);
  includes((await answers("shop", "caller", "checked")).text, "200");
  await weft("access private shop off", { code: 0 });
  await serves(shop, "/", (a) => a.status === 200);
});
await step("a project has two versions on its server, the newer one served", async () => {
  const version = (n) => ({
    "package.json": { name: "swap", private: true, scripts: { start: "node server.js" } },
    "server.js": `require("http").createServer((q, r) => r.end("swap v${n}\\n")).listen(process.env.PORT);\n`,
  });
  await weft("projects create swap --repo acme/swap", { code: 0 });
  swap = await address("swap");
  for (const n of [1, 2]) {
    await repo("swap", version(n), { message: `v${n}` });
    await deploy("swap");
    await serves(swap, "/", (a) => a.text.includes(`swap v${n}`));
  }
});
await step("a project made private answers no visitor within seconds, while an app started again on its server does not listen", async () => {
  const listensAfter = 30_000;
  await repo("dawdler", {
    "package.json": { name: "dawdler", private: true, scripts: { start: "node server.js" } },
    "server.js": `const app = require("http").createServer((q, r) => { r.end("dawdler\\n"); if (q.url === "/crash") setTimeout(() => process.exit(1), 50); });
setTimeout(() => app.listen(process.env.PORT), ${listensAfter});
`,
  });
  await weft("projects create dawdler --repo acme/dawdler", { code: 0 });
  await deploy("dawdler");
  const dawdler = await address("dawdler");
  await serves(dawdler, "/", (a) => a.status === 200);
  const crashed = Date.now();
  await visit(dawdler, "/crash");
  // Whichever of these the agent hears of while it waits for the app, the next is read beside that wait.
  for (let i = 0; i < 2; i++) {
    await weft("access private shop on", { code: 0 });
    await serves(shop, "/", (a) => a.status === 404);
    await weft("access private shop off", { code: 0 });
    await serves(shop, "/", (a) => a.status === 200);
  }
  check(Date.now() - crashed < listensAfter, "the changes waited for the app to listen");
});
await step("a rollback while another app on the server does not listen yet takes no visitor from the version that answers", async () => {
  // The step before leaves the server waiting for the app that crashed there, which listens half a minute after.
  await weft("rollback swap", { code: 0 });
  // A visitor whose version nothing starts yet is held first, and refused only after 30 seconds: so how long each waits counts.
  const [refused, waited] = [[], []];
  await until("swap to answer with its first version", async () => {
    const asked = Date.now();
    const a = await visit(swap, "/");
    waited.push(Date.now() - asked);
    if (a.status !== 200) refused.push(a.status);
    return a.text.includes("swap v1");
  }, { timeout: 90_000, every: 300 });
  equal(refused.length, 0, "visitors refused while the rollback waited");
  check(Math.max(...waited) < 10_000, `a visitor waited ${Math.max(...waited)} ms for an answer while the rollback waited`);
}, { timeout: 250_000 });
await step("a project taken out of the network is refused again, and the log says who tried", async () => {
  await weft("networks remove backstage front", { code: 0 });
  includes((await answers("shop", "caller", "answered 403")).text, "403");
  await until("shop's log to say so", async () => /refused a call from front's production/.test((await weft("logs shop")).out), { timeout: 90_000, every: 2000 });
});
await step("deleting a network leaves its projects as they were", async () => {
  await weft("networks delete backstage", { code: 0 });
  await weft("networks show backstage", { code: 5 });
  lacks((await weft("networks list", { code: 0 })).out, "backstage");
  equal((await visit(shop)).status, 200, "shop");
});
done();
