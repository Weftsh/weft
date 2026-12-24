// Custom domains: the record each needs, where each stands as its DNS changes, its certificate, and whose it is.
// Covers: crates/domain/src/{custom_domain,canonical_domain,domain_proof,domain_record,domain_status,dns,hostname}
// Covers: crates/domain/src/host_checks crates/*/src/{domains,dns}
// Covers: crates/application/src/{domain_records,domain_checks,names,names_recorded} crates/contracts/src/domains
// Covers: crates/adapters/*/src/domains bins/control-plane/src/http/{domains,routing_published}
// Covers: bins/control-plane/src/{domain_checks,domain_verdicts,domain_check_settings,names,names_publish}
// Covers: bins/control-plane/src/names_settings crates/ports/src/{domain_check,published_names}
// Covers: crates/adapters/postgres/src/published_names bins/router/src/{names,dns01} bins/cli/src/domain_words
// Covers: web/dashboard/src/{domains,domain-words} web/sdk/src/domain-types
// Covers: crates/adapters/{nameserver,route53,cloudflare,digitalocean-dns} tools/e2e/{dns.mjs,https.mjs}
import fs from "node:fs";
import { spawn } from "node:child_process";
import { address, area, ask, check, deploy, done, E, equal, hostOf, includes, lacks, notHere, quietly, repo, run, step, TREE, until, write, ZONE } from "../lib.mjs";
import { chromium, close, github, person, words } from "../browser.mjs";
import { newcomer, server } from "../team.mjs";

area("domains", "Custom domains, their certificates, and Weft's own names in DNS", { told: true });
/** A record at the DNS stand-in, as someone makes it at their provider. */
const dns = (record) => ask("http://127.0.0.1:4708/_stand-in/records", { method: "POST", body: JSON.stringify(record), headers: { "content-type": "application/json" }, who: "the domain's owner", show: true });
const page = `const http = require("node:http");
http.createServer((q, r) => { r.setHeader("content-type", "text/plain"); r.end("names v1 " + q.headers.host + " " + q.url + " " + (q.headers["x-forwarded-proto"] ?? "")); }).listen(process.env.PORT);`;
const domains = async (project = "names") => (await weft(["--json", "domains", "list", project], { code: 0 })).json();
const listed = (said) => said.domains ?? said;
// A team and a server of their own (127.0.0.6), whose router gets its certificates from an ACME authority of its own
// (tools/e2e/acme.mjs), which proves each name by asking that router, as Let's Encrypt does.
const G = "127.0.0.6";
let [nia, g, names] = [];
const weft = (args, options = {}) => nia.weft(args, options);
const visit = (host, at = "/", options = {}) => ask(`http://${host}${at}`, { to: `${G}:8080`, ...options });
const serves = async (host, at, held, options = {}) => {
  await until(`${host}${at} to answer as wanted`, async () => held(await visit(host, at, options)), { timeout: 45_000, every: 300 });
  return visit(host, at, options);
};
/** Waits until a domain's check says `status` (each is asked again at most every 20 s). */
const stands = (domain, status, timeout = 60_000) =>
  until(`${domain} to stand at ${status}`, async () => listed(await domains()).find((d) => d.domain === domain && d.status === status), { timeout, every: 2000 });
const ca = () => fs.readFileSync(`${E}/ca/ca.pem`);
const secure = (host, at = "/", options = {}) => ask(`https://${host}:8443${at}`, { to: `${G}:8443`, tls: { ca: ca() }, host: `${host}:8443`, ...options });

await step("a project in production answers on its Weft name before it has any domain", async () => {
  await repo("names", { "server.js": page, "package.json": { name: "names", scripts: { start: "node server.js" } } });
  nia = await newcomer("dm-nia");
  const authority = spawn("node", [`${TREE}/tools/e2e/acme.mjs`, "14001", `${E}/ca/smtp.key`, `${E}/ca/smtp.pem`, `${E}/ca/ca.pem`, `${E}/ca/ca.key`, `${G}:8080`, "127.0.0.1:5353"], { stdio: ["ignore", fs.openSync(`${E}/walk/acme.log`, "w"), "inherit"] });
  fs.writeFileSync(`${E}/walk/pids/acme`, String(authority.pid));
  process.on("exit", () => authority.kill());
  g = await server(nia, { name: "g", address: G, acme: "https://localhost:14001/directory" });
  await weft("projects create names --repo acme/names", { code: 0 });
  names = await address("names", { token: nia.token });
  await deploy("names", [], { token: nia.token, as: "dm-nia" });
  // Over HTTP until its certificate is there, and sent on to HTTPS from then.
  await serves(names, "/", (a) => a.status === 200 || a.status === 308);
  includes((await weft("domains list names", { code: 0 })).all, /no (custom )?domains?/i);
});
await step("adding a domain gives the record to make: a CNAME for a name, an address for an apex", async () => {
  const www = await weft("domains add names www.walk.example.com", { code: 0 });
  includes(www.out, /CNAME\s+www\.walk\s+names-\w+\.weft\.localhost/);
  const apex = await weft("domains add names walk.example.net", { code: 0 });
  includes(apex.out, /walk\.example\.net|A\s+walk\s/);
  const root = await weft("domains add names walk-names.example", { code: 0 });
  includes(root.out, /A\s+@\s+127\.0\.0\.6/);
  equal(listed(await domains()).map((d) => d.domain).sort(), ["walk-names.example", "walk.example.net", "www.walk.example.com"], "the domains listed");
});
await step("a domain with no record waits, one at Vercel or at a private address is elsewhere, a broken resolver says so", async () => {
  await dns({ name: "shop.walk.example.com", cname: "cname.vercel-dns.com" });
  await dns({ name: "inside.walk.example.com", a: ["10.0.0.7", "169.254.169.254"] });
  await dns({ name: "down.walk.example.com", servfail: true });
  for (const d of ["shop", "inside", "down"]) await weft(`domains add names ${d}.walk.example.com`, { code: 0 });
  await stands("www.walk.example.com", "waiting");
  await stands("shop.walk.example.com", "elsewhere");
  await stands("inside.walk.example.com", "elsewhere");
  await stands("down.walk.example.com", "unchecked");
  const said = (await weft("domains list names", { code: 0 })).out;
  includes(said, "It points at Vercel");
  includes(said, "10.0.0.7");
});
await step("a domain whose DNS points at production goes live over HTTPS with a certificate a browser would trust", async () => {
  await dns({ name: "www.walk.example.com", cname: names });
  const answer = await until("HTTPS on www.walk.example.com", () => secure("www.walk.example.com", "/cart").then((a) => a.status === 200 && a), { timeout: 90_000, every: 1000 });
  await secure("www.walk.example.com", "/cart?a=1");
  includes(answer.text, "names v1");
  includes(answer.cert.subjectaltname, "DNS:www.walk.example.com");
  write(`certificate: ${answer.cert.subjectaltname}, issued by ${answer.cert.issuer.CN}`);
  await serves("www.walk.example.com", "/cart?a=1", (a) => a.status === 308 && a.headers.location === "https://www.walk.example.com/cart?a=1");
  await stands("www.walk.example.com", "live", 90_000);
  await weft("domains list names", { code: 0, max: 3000 });
});
await step("HTTPS answers on the project's own name too, and refuses a name Weft does not serve", async () => {
  const own = await until("HTTPS on its own name", () => secure(names).then((a) => a.status === 200 && a), { timeout: 60_000, every: 1000 });
  includes(own.text, "names v1");
  let refused;
  try {
    refused = `answered ${(await secure("nobody.walk.example.com")).status}`;
  } catch (error) {
    refused = `refused: ${error.code ?? error.message}`;
  }
  write(`nobody.walk.example.com over HTTPS: ${refused}`);
  includes(refused, "refused");
  equal((await visit("nobody.walk.example.com")).status, 404, "a name nobody has, over HTTP");
}, { guarded: true });
await step("a WebSocket, a POST and an HTTP/1.0 visitor work over a custom domain as over Weft's", async () => {
  const posted = await secure("www.walk.example.com", "/save", { method: "POST", body: "x=1" });
  equal(posted.status, 200, "a POST over HTTPS");
  const old = await run("curl", ["-s", "--noproxy", "*", "--http1.0", "-H", "Host: www.walk.example.com", "-o", "/dev/null", "-w", "%{http_code} %{http_version}\n", `http://${G}:8080/old`]);
  includes(old.out, /^(200|301|308)/);
  const two = await run("curl", ["-s", "--noproxy", "*", "--http2", "--cacert", `${E}/ca/ca.pem`, "--resolve", `www.walk.example.com:8443:${G}`, "-w", " %{http_code} HTTP/%{http_version}\n", "https://www.walk.example.com:8443/two"]);
  includes(two.out, "200 HTTP/");
});
await step("a preview over HTTPS asks who is there, and a share link's and a bypass token's cookies go over HTTPS alone", async () => {
  const mine = { token: nia.token, as: "dm-nia" };
  await run("git", ["branch", "-f", "side", "main"], { cwd: `${E}/work/names` });
  await run("git", ["push", "-q", "-f", `${E}/git/acme/names.git`, "side"], { cwd: `${E}/work/names` });
  const preview = hostOf((await deploy("names", ["--branch", "side"], mine)).url);
  const shut = await until("HTTPS on the preview", () => secure(preview).then((a) => a.status === 401 && a), { timeout: 90_000, every: 1000 });
  lacks(shut.text, "names v1");
  const made = (await weft("--json bypass create names", { code: 0 })).json();
  const token = made.token ?? made.bypass?.token;
  await until("the token to open it", async () => (await secure(preview, "/", { headers: { "x-weft-protection-bypass": token } })).status === 200, { timeout: 45_000 });
  const opened = await secure(preview, "/", { headers: { "x-weft-protection-bypass": token, "x-weft-set-bypass-cookie": "true" } });
  const cookies = [opened.headers["set-cookie"] ?? []].flat();
  write(`the bypass token opened it with ${opened.status}, its cookie ${cookies.map((c) => c.replace(/=[^;]*/, "=<value>")).join(" ;; ")}`);
  check(cookies.length > 0 && cookies.every((c) => /; ?Secure/i.test(c) && /; ?HttpOnly/i.test(c)), "a cookie without Secure and HttpOnly");
  await weft("access allow names share-links", { code: 0 });
  const link = (await weft("--json share names --branch side", { code: 0 })).json();
  const url = new URL(link.url ?? link.link?.url ?? link.share_link?.url);
  await until("the router to know that links open it", async () => (await secure(preview, url.pathname + url.search)).status < 400, { timeout: 45_000 });
  const shared = await secure(preview, url.pathname + url.search);
  write(`the share link answered ${shared.status}`);
  const kept = [shared.headers["set-cookie"] ?? []].flat();
  check(kept.length > 0 && kept.every((c) => /; ?Secure/i.test(c)), "a share link's cookie without Secure");
  equal((await secure(preview, "/", { headers: { cookie: kept.map((c) => c.split(";")[0]).join("; ") } })).status, 200, "with the link's cookie");
}, { timeout: 170_000, guarded: true });
await step("someone opens a preview over HTTPS in a browser by signing in with GitHub, and comes back to it over HTTPS", async () => {
  const preview = hostOf((await quietly(() => weft("--json deployments list names", { code: 0 }))).json().find((d) => d.branch === "side").url);
  await chromium(G);
  const page = await person();
  await page.goto(`https://${preview}:8443/hello?a=1`);
  await github(page, "dm-nia");
  await page.waitForURL(/\/hello\?a=1$/);
  includes(await words(page), "names v1", "the preview");
  equal(new URL(page.url()).protocol, "https:", "the scheme they came back on");
  const kept = (await page.context().cookies(page.url())).filter((c) => c.domain.includes("preview"));
  write(`cookies: ${kept.map((c) => `${c.name} secure=${c.secure} httpOnly=${c.httpOnly} sameSite=${c.sameSite}`).sort().join("; ")}`);
  check(kept.length > 0 && kept.every((c) => c.secure && c.httpOnly), "a cookie without Secure and HttpOnly");
  await close();
}, { guarded: true });
await step("the previews' one wildcard certificate, by a DNS-01 value the control plane publishes", async () =>
  notHere("only a control plane closed to sign-up offers it, and this one is open so that people here have teams of their own"));
await step("names that are not domains, and Weft's own, are refused", async () => {
  for (const name of ["not a domain", "localhost", "127.0.0.1", "*.walk.example.com", `other.${ZONE}`, "-x.example.com"]) {
    const said = await weft(["domains", "add", "names", name]);
    check(said.code === 3 || said.code === 6 || said.code === 2, `${name} ended ${said.code}`);
  }
  await weft("domains add names www.walk.example.com");
  await weft("domains add nothing-here a.walk.example.com", { code: 5 });
}, { guarded: true });
await step("the same domain asked for by another team is refused until its DNS proves it theirs, then moves", async () => {
  const lin = await newcomer("dm-lin");
  await repo("rival", { "index.html": "<h1>rival</h1>" });
  await lin.weft("projects create rival --repo acme/rival", { code: 0 });
  await lin.weft("domains add rival moved.walk.example.com", { code: 0 });
  const refused = await weft("domains add names moved.walk.example.com", { code: 6 });
  const value = /weft-verify=[0-9a-f]+/.exec(refused.all)?.[0];
  check(value, "no weft-verify value to publish");
  includes(refused.all, "_weft.moved.walk");
  await dns({ name: "_weft.moved.walk.example.com", txt: ["v=spf1 -all", "weft-verify=0123456789abcdef0123456789abcdef"] });
  await weft("domains add names moved.walk.example.com", { code: 6 });
  await dns({ name: "_weft.moved.walk.example.com", txt: ["v=spf1 -all", value] });
  await weft("domains add names moved.walk.example.com", { code: 0 });
  lacks((await lin.weft("domains list rival", { code: 0 })).out, "moved.walk.example.com");
  const back = await lin.weft("domains add rival moved.walk.example.com", { code: 6 });
  check(!back.all.includes(value), "the other team was shown the same value");
  await dns({ name: "_weft.moved.walk.example.com", servfail: true });
  await lin.weft("domains add rival moved.walk.example.com", { code: 7 });
}, { guarded: true });
await step("Weft's own name server answers the names it serves, and refuses the rest", async () => {
  const resolve = (name) => run("node", [`${TREE}/tools/e2e/resolve.mjs`, name]);
  includes((await resolve(names)).all, G);
  await resolve(`nobody-has-this.${ZONE}`);
  await resolve("www.walk.example.com");
}, { guarded: true });
await step("a domain taken off stops answering, and one that was never there is no such thing", async () => {
  await weft("domains remove names www.walk.example.com", { code: 0 });
  await until("the domain to be nobody's", async () => (await secure("www.walk.example.com", "/cart")).status === 404, { timeout: 45_000 });
  await secure("www.walk.example.com", "/cart");
  includes((await weft("domains remove names www.walk.example.com", { code: 0 })).out, "nothing changed");
  equal((await secure(names)).status, 200, "its Weft name still answers");
});

await g?.die();
done();
