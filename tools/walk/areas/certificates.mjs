// When a domain's certificate is asked for (decision 0210), on a server with a public address, whose router asks an
// authority it takes for a public one and looks each name up first: a domain that points here, one that points
// elsewhere, ones no name server answers for, one behind Cloudflare; and what the CLI, an agent and the dashboard say.
// Covers: bins/router/src/{tls,issuing,https,challenges,dns01}
// Covers: crates/domain/src/{certificate_orders,dns_challenge,host_tls,domain_status}
// Covers: crates/contracts/src/{tls_status,challenges} crates/*/src/{challenges,certificates}
// Covers: crates/ports/src/challenge_store crates/application/src/domain_checks bins/agent/src/client_challenges
// Covers: crates/adapters/postgres/src/challenges bins/control-plane/src/http/{challenges,domains_tls}
// Covers: crates/adapters/acme tools/e2e/{acme.mjs,cert.sh,resolve.mjs}
import dgram from "node:dgram";
import fs from "node:fs";
import { spawn } from "node:child_process";
import { area, ask, check, deploy, done, E, equal, includes, lacks, notHere, quietly, repo, sleep, step, TREE, until, write } from "../lib.mjs";
import { close, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { newcomer, server } from "../team.mjs";

area("certificates", "Certificates: when each is asked for, and what is said of one that is not here", { told: true });
const HERE = "95.217.0.14";
const ELSEWHERE = "95.217.0.99";
const ACME = "14002";
const log = `${E}/walk/acme-n.log`;
const dns = (record) => ask("http://127.0.0.1:4708/_stand-in/records", { method: "POST", body: JSON.stringify(record), headers: { "content-type": "application/json" }, who: "the domain's owner" });
const at = (name) => `${name}.certs.example.com`;
/** The name server this one server asks, on DNS's own port: it passes on what it is asked to the stand-in, and back. */
const passes = dgram.createSocket("udp4");
passes.on("message", (query, from) => {
  const on = dgram.createSocket("udp4");
  on.on("message", (answer) => (passes.send(answer, from.port, from.address), on.close()));
  on.send(query, 5354, "127.0.0.1");
  setTimeout(() => { try { on.close(); } catch {} }, 4000);
});
await new Promise((yes) => passes.bind(53, "127.0.0.14", yes));
let authority;
/** The authority, and each order it was sent, by name. */
const open = () => {
  authority = spawn("node", [`${TREE}/tools/e2e/acme.mjs`, ACME, `${E}/ca/smtp.key`, `${E}/ca/smtp.pem`, `${E}/ca/ca.pem`, `${E}/ca/ca.key`, `${HERE}:8080`, "127.0.0.1:5353"], { stdio: ["ignore", fs.openSync(log, "a"), "inherit"] });
  fs.writeFileSync(`${E}/walk/pids/acme-n`, String(authority.pid));
};
process.on("exit", () => authority?.kill());
const orders = (name) => (fs.existsSync(log) ? fs.readFileSync(log, "utf8") : "").split("\n").filter((line) => new RegExp(`^order \\d+ for ${at(name)}$`).test(line)).length;

const vera = await newcomer("ce-vera");
const n = await server(vera, { name: "n", address: HERE, internet: { acme: `https://localhost:${ACME}/directory`, dns: "127.0.0.14" }, certified: [at("old")] });
const secure = (name, options = {}) => ask(`https://${at(name)}:8443/`, { to: `${HERE}:8443`, tls: { ca: fs.readFileSync(`${E}/ca/ca.pem`) }, host: `${at(name)}:8443`, ...options });
const standing = async () => (await vera.weft(["--json", "domains", "list", "certs"], { code: 0 })).json();
const listed = (said) => said.domains ?? said;
const domain = async (name) => listed(await standing()).find((d) => d.domain === at(name));
/** What the server's router says of `name`, as `weft servers diagnose` has it. */
const router = async (name) => (await vera.weft(["--json", "servers", "diagnose", n.id], { code: 0 })).json().tls?.find((h) => h.host === at(name));
const says = (name, held, what, timeout = 60_000) => until(`${at(name)} ${what}`, async () => { const said = await router(name); return said && held(said) && said; }, { timeout, every: 2000 });
/** The same with what differs each time taken out: when it is looked at again, and the authority's own numbers. */
const told = (said) => write(`its router says of ${said.host}: ${said.state}${said.detail ? `, ${said.detail}` : ""}${said.observed?.length ? `; it saw ${said.observed.join(", ")}, wanted ${said.expected.join(", ")}` : ""}${said.not_after ? "; until a date" : ""}`);

await step("a domain whose authority cannot be reached is said to be refused and why, and has its certificate once it can be", async () => {
  await repo("certs", { "index.html": "<h1>certs</h1>\n" });
  await vera.weft("projects create certs --repo acme/certs", { code: 0 });
  await deploy("certs", [], { token: vera.token, as: "ce-vera" });
  await dns({ name: at("here"), a: [HERE] });
  const added = await vera.weft(["domains", "add", "certs", at("here")], { code: 0 });
  includes(added.out, /CNAME\s+here\.certs\s+certs-\w+\.weft\.localhost/);
  const refused = await says("here", (s) => s.state === "refused", "to be refused");
  check(refused.detail && refused.failures >= 1 && refused.retry_at > Date.now() - 5000, `it says ${JSON.stringify(refused)}`);
  write(`its router says of ${refused.host}: ${refused.state}, ${refused.detail}; it tries again by itself`);
  const said = await until("the domain's status to give that reason", async () => { const d = await domain("here"); return d.status === "certificate" && d.status_detail === refused.detail && d; }, { timeout: 60_000, every: 2000 });
  write(`weft domains list says: ${said.status}, ${said.status_detail}`);
  open();
  await until("HTTPS to answer", async () => (await secure("here")).status === 200, { timeout: 150_000, every: 2000 });
  includes((await secure("here")).text, "certs");
  await until("it to be live", async () => (await domain("here")).status === "live", { timeout: 60_000, every: 2000 });
  told(await says("here", (s) => s.state === "active", "to be active"));
  equal(orders("here"), 1, "orders the authority took for it");
}, { timeout: 260_000 });
await step("a domain that points here already has its certificate as soon as it is added, though others' name servers never answer", async () => {
  await dns({ name: at("silent"), silent: true });
  await dns({ name: at("away"), a: [ELSEWHERE] });
  await dns({ name: at("quick"), a: [HERE] });
  await dns({ name: at("inside"), a: ["10.1.2.3"] });
  await dns({ name: at("proxied"), a: ["104.16.0.1"] });
  for (const name of ["silent", "nowhere", "away", "inside", "proxied", "quick"]) await vera.weft(["domains", "add", "certs", at(name)], { code: 0 });
  const from = Date.now();
  await until("HTTPS on it", async () => (await secure("quick")).status === 200, { timeout: 40_000, every: 500 });
  write(`it answers over HTTPS after ${((Date.now() - from) / 1000).toFixed(1)} s`);
  equal((await secure("quick")).status, 200, "over HTTPS");
});
await step("one that points elsewhere, one with no record and one nobody answers for are held back, each with its reason", async () => {
  const away = await says("away", (s) => s.state === "waiting_dns", "to wait");
  told(away);
  equal([away.observed, away.expected], [[ELSEWHERE], [HERE]], "the addresses it saw and wanted");
  for (const name of ["nowhere", "silent"]) {
    const said = await says(name, (s) => s.state === "waiting_dns", "to wait");
    told(said);
    includes(said.detail, "waiting for DNS to resolve");
  }
  equal((await until("where it points to be known", async () => { const d = await domain("away"); return d.status === "elsewhere" && d; }, { every: 2000 })).status_detail, ELSEWHERE, "where it points, in domains list");
  equal((await until("the one with no record to wait", async () => { const d = await domain("nowhere"); return d.status === "waiting" && d; }, { every: 2000 })).status, "waiting");
  const silent = await until("the one nobody answers for", async () => { const d = await domain("silent"); return d.status === "unchecked" && d; }, { every: 2000 });
  write(`of the one nobody answers for, weft domains list says: ${silent.status}, ${silent.status_detail}`);
  equal(["away", "nowhere", "silent"].map(orders), [0, 0, 0], "orders the authority took for them");
}, { timeout: 200_000 });
await step("one DNS cannot tell of, behind a private address or Cloudflare, is asked for at once all the same", async () => {
  for (const name of ["inside", "proxied"]) {
    told(await says(name, (s) => s.state === "active", "to be active"));
    equal(orders(name), 1, `orders for ${at(name)}`);
  }
  const proxied = await until("it to be through Cloudflare", async () => { const d = await domain("proxied"); return d.status === "cloudflare" && !d.status_detail && d; }, { timeout: 60_000, every: 2000 });
  write(`weft domains list says of the one at Cloudflare's address: ${proxied.status}`);
});
await step("weft servers diagnose, weft domains list, an agent and the dashboard say all of it, at 1280 and at 375", async () => {
  const names = (text) => text.split("\n").filter((l) => l.includes(".certs.example.com") || /TLS\/ACME/.test(l)).join("\n");
  const said = names((await vera.weft(["servers", "diagnose", n.id], { code: 0, short: names })).out);
  includes(said, new RegExp(`${at("here")}: active \\(certificate until 20\\d\\d-`));
  includes(said, `${at("away")}: waiting on DNS`);
  includes(said, `resolves to ${ELSEWHERE}; expected ${HERE}`);
  const list = (await vera.weft("domains list certs", { code: 0, max: 20_000 })).out;
  includes(list, `It points at ${ELSEWHERE}`);
  const page = await person();
  await signIn(page, "ce-vera");
  await page.goto("http://127.0.0.1:4700/project/?name=certs&tab=domains");
  await page.getByText(at("away")).first().waitFor();
  await settled(page);
  for (const wanted of ["Points elsewhere", "Live", "Waiting for DNS", "Not checked", "Through Cloudflare"]) includes(await words(page), wanted, "the Domains tab");
  await shot(page, "certificates-domains-1280");
  await page.setViewportSize({ width: 375, height: 812 });
  await settled(page);
  equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
  await shot(page, "certificates-domains-375");
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
});
await step("moved here, a domain that pointed elsewhere has its certificate within a minute, and is live", async () => {
  await dns({ name: at("away"), a: [HERE] });
  await until("HTTPS on it", async () => (await secure("away")).status === 200, { timeout: 60_000, every: 1000 });
  await until("it to be live", async () => (await domain("away")).status === "live", { timeout: 60_000, every: 2000 });
  equal(orders("away"), 1, "orders the authority took for it");
});
await step("a certificate in force goes on serving and is renewed near its end, wherever DNS leads by then", async () => {
  await dns({ name: at("here"), a: [ELSEWHERE] });
  await until("it to point elsewhere", async () => (await domain("here")).status === "elsewhere", { timeout: 60_000, every: 2000 });
  equal((await secure("here")).status, 200, "over HTTPS, its DNS moved away");
  told(await says("here", (s) => s.state === "active", "to be active"));
  // Its certificate, kept since before the router started, has 29 days left: under the 30 it is renewed at.
  await dns({ name: at("old"), a: [ELSEWHERE] });
  await vera.weft(["domains", "add", "certs", at("old")], { code: 0 });
  await until("it to be renewed", async () => orders("old") === 1 && (await router("old"))?.not_after > Date.now() + 60 * 86_400_000, { timeout: 60_000, every: 2000 });
  write(`${at("old")}, 29 days from its certificate's end and pointing elsewhere, was given a new one`);
  await sleep(15_000);
  equal([orders("here"), orders("old")], [1, 1], "orders for each since: one is asked for no more than it is needed");
});
await step("a domain held back is asked for all the same after an hour, and refusals are spaced out", async () =>
  notHere("it takes an hour; crates/domain/src/certificate_orders_tests.rs and bins/router/src/tls_gate_tests.rs hold it with a clock of their own"));
await step("a domain taken off is answered no more, and its certificate goes from diagnose", async () => {
  await vera.weft(["domains", "remove", "certs", at("quick")], { code: 0 });
  await until("it to be nobody's", async () => (await secure("quick")).status === 404, { timeout: 45_000 });
  await until("diagnose to leave it out", async () => !(await router("quick")), { timeout: 60_000, every: 2000 });
  lacks((await quietly(() => vera.weft(["servers", "diagnose", n.id], { code: 0 }))).out, at("quick"));
  write("weft servers diagnose no longer names it");
});
await close();
await n.die();
authority?.kill();
done();
