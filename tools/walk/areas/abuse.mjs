// A report of abuse from anyone, and what the operator does with it; and the reputation check.
// Covers: crates/*/src/{abuse,reputation} crates/contracts/src/catalog_abuse crates/adapters/*/src/abuse
// Covers: bins/*/src/abuse bins/control-plane/src/http/abuse bins/control-plane/src/{reputation,web_risk_settings}
// Covers: crates/adapters/webrisk tools/e2e/webrisk.mjs
import { address, api, area, ask, check, CP, deploy, done, equal, includes, lacks, quietly, repo, run, serves, step, TREE, until, visit, weft } from "../lib.mjs";
import { reportsOf } from "../reports.mjs";
import { Person } from "../team.mjs";

area("abuse", "Reports of abuse, takedowns and the reputation check");
const site = { "index.html": "<h1>bank login</h1>" };
let lure;
const own = { code: 0, short: reportsOf(["lure", "listed"]) };
await step("anyone can report an app by its address, once for each reason; a page Weft does not serve cannot be", async () => {
  await repo("lure", site);
  await weft("projects create lure --repo acme/lure", { code: 0 });
  await deploy("lure");
  lure = await address("lure");
  await serves(lure, "/", (a) => a.status === 200);
  const page = await ask(`${CP}/report?address=${encodeURIComponent(`https://${lure}/`)}`, { max: 6000 });
  equal(page.status, 200, "the report page");
  const report = (body) => api("POST", "/report", { token: null, who: "a visitor", body });
  const taken = await report({ address: `https://${lure}/login`, reason: "phishing", details: "It asks for my bank's password." });
  equal(taken.status, 201, "a report");
  await report({ address: `https://${lure}/login`, reason: "phishing", details: "Again." });
  equal((await report({ address: "https://example.com/", reason: "phishing", details: "Not Weft's." })).status, 400, "a page that is not on Weft");
  await report({ address: `https://${lure}/`, reason: "because", details: "" });
  const marked = await report({ address: `https://${lure}/`, reason: "malware", details: "<script>alert(1)</script>" });
  lacks(marked.text, "<script>alert(1)");
});
await step("the operator reads the reports; a member or a stranger cannot", async () => {
  const said = await weft("abuse", own);
  includes(said.out, "lure");
  const stranger = new Person("ab-sam");
  const { token } = await stranger.login_();
  await weft("abuse", { token, as: "ab-sam", code: 4 });
  await weft(["abuse", "takedown", "lure", "--reason", "mine now"], { token, as: "ab-sam", code: 4 });
});
await step("a report that is nothing is dismissed", async () => {
  const reports = (await weft("--json abuse", own)).json();
  const one = (reports.reports ?? reports).find((r) => r.reason === "malware" || /malware/.test(JSON.stringify(r)));
  check(one, "no malware report");
  await weft(["abuse", "dismiss", one.id], { code: 0 });
  await weft(["abuse", "dismiss", one.id]);
});
await step("a project taken down stops answering everywhere at once, cannot deploy, and its team is told why", async () => {
  // Due while it is down, for the step after it is restored.
  await quietly(() => weft("jobs enqueue lure --path /late --delay 3 --attempts 1", { code: 0 }));
  await weft(["abuse", "takedown", "lure", "--reason", "Phishing for a bank's customers"], { code: 0 });
  await serves(lure, "/", (a) => a.status === 404 || a.status === 410 || a.status === 451, { timeout: 70_000 });
  await until("its name to leave DNS", async () => (await run("node", [`${TREE}/tools/e2e/resolve.mjs`, lure])).code !== 0);
  await run("node", [`${TREE}/tools/e2e/resolve.mjs`, lure]);
  const deployed = await weft("deploy lure", {});
  check(deployed.code !== 0, "it still deploys");
  includes((await weft("projects get lure", { code: 0 })).out, "Phishing for a bank's customers");
  await weft("abuse", own);
});
await step("restored, it answers again as it did", async () => {
  await weft("abuse restore lure", { code: 0 });
  includes((await serves(lure, "/", (a) => a.status === 200, { timeout: 70_000 })).text, "bank login");
  await weft("abuse restore lure");
});
await step("a background job that came due while it was taken down has kept its one attempt for the app", async () => {
  const job = async () => (await quietly(() => weft("--json jobs list lure", { code: 0 }))).json().jobs[0];
  await until("the job to be delivered", async () => (await job()).last, { timeout: 30_000 });
  // A site of plain files takes no POST and says so itself; the router, with no route for it yet, said 404.
  equal((await job()).last.status, 405, "what the job was answered");
});
await step("an app the reputation check finds listed is taken down with no person asking", async () => {
  await repo("listed", site);
  await weft("projects create listed --repo acme/listed", { code: 0 });
  const listed = await address("listed");
  await ask("http://127.0.0.1:4707/_stand-in/listings", { method: "POST", who: "Web Risk", body: JSON.stringify({ uri: `https://${listed}/`, threatTypes: ["SOCIAL_ENGINEERING"] }) });
  await deploy("listed");
  await until("listed to be taken down", async () => (await visit(listed)).status === 404 && /taken down|SOCIAL|phishing/i.test((await weft("projects get listed")).out), { timeout: 100_000, every: 2000 });
  await weft("projects get listed", { code: 0 });
  // Its team does not get out of a takedown by deleting the project and making it again (decision 0193).
  includes((await weft("projects delete listed", { code: 4 })).all, "ask this control plane's operator");
  await weft("abuse restore listed", { code: 0 });
  await weft("projects delete listed", { code: 0 });
});
done();
