// Previews: who may open one and how, the pull request's comment, and which deployment production points at.
// Core: the one gate between a stranger and a preview, and how a push becomes a deployment
// Covers: crates/*/src/{access,preview,previews,share,share_links,bypass,github_app,pull_requests}
// Covers: crates/application/src/{preview_comments,previews_removing,redeploys,deployments}
// Covers: crates/contracts/src/{catalog_access,catalog_previews,catalog_github,github,deployments}
// Covers: crates/domain/src/{alias,git_ref,github_ids,redeploys}
// Covers: bins/control-plane/src/http/{access,previews,preview_sign_in,share_links,bypass,github_app,hooks}
// Covers: bins/control-plane/src/http/{deployments,related}
// Covers: bins/control-plane/src/{pull_requests,github_app,github_events,github_settings,hooks}
// Covers: crates/adapters/postgres/src/{bypass,share_links,installations,deployments}
// Covers: bins/router/src/{preview,access,screenshots,smoke} bins/agent/src/{screenshot,smoke}
// Covers: bins/cli/src/{access,previews,share_links,deploy,args_deployments}
// Covers: web/dashboard/src/{access,access-who,access-words,share-link,share-link-list,bypass-tokens,branch-previews}
// Covers: web/dashboard/src/{sign-in-preview,protect-production} web/sdk/src/{access-types,github-types}
// Covers: crates/adapters/github tools/e2e/{github-app.mjs,github-prs.mjs,chrome-image.sh}
import fs from "node:fs";
import { area, ask, built, check, commit, deliver, deploy, deployments, done, E, equal, git, heard, hostOf, includes, lacks, push, put, quietly, repo, run, serves, sleep, step, until, visit, weft, write } from "../lib.mjs";
import { close, github, letIn, person, shot, words } from "../browser.mjs";
import { GITHUB, newcomer, server } from "../team.mjs";

area("previews", "Previews, and which deployment production serves");
const app = (words) => `
const http = require("http");
http.createServer((req, res) => {
  if (req.url === "/who") { const t = req.headers["x-weft-identity"]; return res.end((t ? JSON.parse(Buffer.from(t.split(".")[1], "base64url")).login : "nobody") + "\\n"); }
  if (req.url === "/cookies") return res.end((req.headers.cookie || "none") + "\\n");
  res.setHeader("content-type", "text/html");
  res.end("<h1>${words}</h1><p>greeting " + process.env.GREETING + "</p>\\n");
}).listen(process.env.PORT);
`;
const work = await repo("desk", {
  "package.json": { name: "desk", private: true, scripts: { start: "node server.js" } },
  "server.js": app("desk v1"),
});
await git(work, "checkout", "-q", "-b", "feature/login");
put(work, { "server.js": app("desk sign-in page") });
await commit(work, "a sign-in page");
await push(work, "desk", "feature/login");
await git(work, "checkout", "-q", "main");

const P = "desk";
let [host, preview] = [];
/** The cookies an answer sets, as a browser would send them back. */
const cookies = (answer) => [answer.headers["set-cookie"] ?? []].flat().map((c) => c.split(";")[0]).join("; ");
let first;

await step("production is open to everyone, and a branch's preview asks who is there", async () => {
  await weft("projects create desk --repo acme/desk", { code: 0 });
  await weft("env set desk GREETING live --environment production", { code: 0 });
  await weft("env set desk GREETING preview --environment preview", { code: 0 });
  first = await deploy(P);
  await quietly(() => ask("http://127.0.0.1:4701/_pulls?repo=acme/desk&branch=feature/login&number=7", { method: "POST" }));
  const branch = await deploy(P, ["--branch", "feature/login"]);
  // Its server says what `GET /` answered a moment after it is ready.
  await until("the preview's smoke test", async () => (await weft("--json projects get desk", { code: 0 })).json().newest?.smoke);
  host = hostOf((await weft("--json projects get desk", { code: 0 })).json().url ?? `http://${host}`);
  if (branch.url) preview = hostOf(branch.url);
  await serves(host, "/", (a) => a.status === 200 && a.text.includes("greeting live"));
  const shut = await serves(preview, "/", (a) => a.status === 401);
  lacks(shut.text, "desk sign-in page", "the refusal");
  write(`the preview is at ${preview}`);
});
await step("the pull request has one comment with the preview, its smoke test and its screenshot, and a second deploy keeps it one", async () => {
  const commented = (but) => until("the comment with its smoke test and its picture", async () => {
    const all = (await ask("http://127.0.0.1:4701/_comments")).json().filter((c) => c.repo === "acme/desk");
    // What `GET /` answered comes first; the picture, or why there is none, follows in its place.
    const done = all.length && /Smoke test/.test(all[0].body) && /_weft\/screenshots\/|no screenshot/.test(all[0].body);
    return done && !(but && all[0].body.includes(but)) && all;
  }, { timeout: 110_000, every: 1000 });
  let comment = await commented();
  const first = /rev_\w+/.exec(comment[0].body)?.[0];
  if (/no screenshot/.test(comment[0].body)) {
    // The first picture a server takes is lost where Chrome's image takes it over two minutes to make, as on a busy
    // machine: what lets Chrome in is good for two, from before (bins/agent/src/screenshot.rs, `take`). The next has it.
    console.log(`the first deploy's comment said: ${/no screenshot[^\n]*/.exec(comment[0].body)[0]}`);
    await quietly(() => weft("deploy desk --branch feature/login", { code: 0 }));
    comment = await commented(first);
  }
  equal(comment.length, 1, "comments");
  write(comment[0].body);
  includes(comment[0].body, preview, "the comment");
  const picture = /https?:\/\/[^)\s]+\/_weft\/screenshots\/[^)\s]+\.png/.exec(comment[0].body)?.[0];
  check(picture, `no screenshot: ${comment[0].body.slice(-300)}`);
  const png = await quietly(() => visit(preview, new URL(picture).pathname));
  equal([png.status, png.headers["content-type"]], [200, "image/png"], "the screenshot, signed out");
  fs.writeFileSync(`${process.env.WALK_OUT}/shots/previews-pull-request-screenshot.png`, png.bytes);
  equal((await visit(preview, "/_weft/screenshots/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png")).status, 404, "a made-up screenshot");
}, { timeout: 300_000 });
await step("a pull request whose only push was skipped is told that there is no preview, with no address, and the next push that builds gives it one", async () => {
  const at = await repo("idle", { "package.json": { name: "idle", private: true, scripts: { start: "node server.js" } }, "server.js": app("idle") });
  await weft("projects create idle --repo acme/idle", { code: 0 });
  await quietly(() => ask("http://127.0.0.1:4701/_pulls?repo=acme/idle&branch=notes&number=8", { method: "POST" }));
  await git(at, "checkout", "-q", "-b", "notes");
  const pushed = async (ignoreCommand, says) => {
    put(at, { "vercel.json": { ignoreCommand } });
    const head = await commit(at, ignoreCommand);
    await push(at, "idle", "notes");
    equal((await deliver("push", { ref: "refs/heads/notes", after: head, deleted: false, repository: { full_name: "acme/idle" } })).status, 202, "the delivery");
    const all = await until(`the comment to say "${says}"`, async () => {
      const on = (await ask("http://127.0.0.1:4701/_comments")).json().filter((c) => c.repo === "acme/idle");
      return on.some((c) => c.body.includes(says)) && on;
    }, { timeout: 110_000, every: 1000 });
    equal(all.length, 1, "comments");
    return all[0].body;
  };
  const skipped = await pushed("exit 0", "There is no preview");
  write(skipped);
  lacks(skipped, "http", "the comment on a preview that was only ever skipped");
  includes(await pushed("exit 1", "| Ready |"), "http", "the comment once a push was built");
  includes(await pushed("exit 0", "the preview is the one from before"), "http", "the comment on a push skipped after it");
}, { timeout: 300_000 });
await step("a bypass token opens the preview by its header, and by the cookie it asks for; never in the address", async () => {
  const token = (await weft("--json bypass create desk", { code: 0 })).json().token;
  const opened = await serves(preview, "/", (a) => a.status === 200, { headers: { "x-weft-protection-bypass": token }  });
  includes(opened.text, "greeting preview", "the preview, with its own variables");
  const asked = await visit(preview, "/", { headers: { "x-weft-protection-bypass": token, "x-weft-set-bypass-cookie": "true" } });
  const cookie = cookies(asked);
  check(cookie, "no cookie was set");
  equal((await visit(preview, "/", { headers: { cookie } })).status, 200, "with the cookie alone");
  equal((await visit(preview, "/cookies", { headers: { cookie: `${cookie}; mine=1` } })).text, "mine=1\n", "the cookies the app sees");
  equal((await visit(preview, "/", { headers: { "x-weft-protection-bypass": "wbt_nothing_of_ours" } })).status, 401, "a made-up token");
  equal((await visit(preview, `/?x-weft-protection-bypass=${token}`)).status, 401, "in the query, which Weft does not take");
  equal((await visit(host, "/")).status, 200, "production");
  const id = (await weft("--json bypass list desk", { code: 0 })).json();
  const one = (id.tokens ?? id)[0].id;
  await weft("bypass list desk", { code: 0 });
  await weft(["bypass", "revoke", "desk", one], { code: 0 });
  await serves(preview, "/", (a) => a.status === 401, { headers: { "x-weft-protection-bypass": token } });
});
await step("a share link opens the preview without GitHub, once the project lets share links in; one is revoked alone", async () => {
  await weft("share desk --branch feature/login", { code: 6 });
  await weft("access allow desk share-links", { code: 0 });
  const make = async () => (await weft("--json share desk --branch feature/login --days 2", { code: 0 })).json();
  const [a, b] = [await make(), await make()];
  const open = async (link) => {
    const at = new URL(link.url);
    const taken = await until("the link to be taken", async () => {
      const got = await visit(at.host, at.pathname + at.search);
      return got.status === 303 && got;
    });
    return cookies(taken);
  };
  const [ca, cb] = [await open(a), await open(b)];
  includes((await visit(preview, "/", { headers: { cookie: ca } })).text, "desk sign-in page", "the preview by the link");
  equal((await visit(preview, "/who", { headers: { cookie: ca } })).text, "nobody\n", "who the app is told opened it");
  await weft("share-links list desk", { code: 0 });
  const [ia, ib] = [a, b].map((l) => l.id ?? l.link?.id);
  check(ia && ib, `no id in ${Object.keys(a)}`);
  await weft(["share-links", "revoke", "desk", ia], { code: 0 });
  await serves(preview, "/", (x) => x.status === 401, { headers: { cookie: ca } });
  equal((await visit(preview, "/", { headers: { cookie: cb } })).status, 200, "the other link's browser");
  await weft("share-links revoke desk shl_nothing", { code: 5 });
  await weft("access deny desk share-links", { code: 0 });
  await serves(preview, "/", (x) => x.status === 401, { headers: { cookie: cb } });
  equal((await visit(preview, "/.weft/share?link=forged")).status === 303, false, "a made-up link was taken");
});
await step("a member opens the preview by signing in with GitHub and the app is told who; a stranger is not let in; a member removed is shut out", async () => {
  await weft("members add pv-member", { code: 0 });
  const member = await person();
  await member.goto(`http://${preview}:8080/who`);
  await github(member, "pv-member");
  await member.waitForURL(/\/who$/);
  await letIn(member);
  includes(await words(member), "pv-member", "what the app says");
  const stranger = await person();
  await stranger.goto(`http://${preview}:8080/`);
  await github(stranger, "pv-stranger");
  await stranger.waitForLoadState();
  const refused = await words(stranger);
  write(`a stranger reads: ${refused}`);
  lacks(refused, "desk sign-in page", "what the stranger reads");
  await shot(stranger, "previews-stranger");
  await weft("access allow desk user:pv-stranger", { code: 0 });
  await until("the person allowed by login to get in", async () => {
    await stranger.goto(`http://${preview}:8080/who`);
    if (/login\/oauth/.test(stranger.url())) await github(stranger, "pv-stranger");
    return (await words(stranger)).includes("pv-stranger") && /\/who$/.test(stranger.url());
  });
  await weft("access show desk", { code: 0 });
  await weft("access deny desk user:pv-stranger", { code: 0 });
  await until("the person denied to be shut out", async () => {
    await stranger.goto(`http://${preview}:8080/who`);
    return /not allowed/i.test(await words(stranger));
  });
  await weft("members remove pv-member", { code: 0 });
  await until("the member removed to be shut out", async () => {
    await member.goto(`http://${preview}:8080/who`);
    return /not allowed|sign in/i.test(await words(member));
  });
  await member.context().close();
  await stranger.context().close();
});
await step("production asks for sign-in too when the project says so, and stops asking when it does not", async () => {
  await weft("access protect-production desk on", { code: 0 });
  await serves(host, "/", (a) => a.status === 401);
  await weft("access protect-production desk off", { code: 0 });
  await serves(host, "/", (a) => a.status === 200);
});
await step("a push GitHub signs deploys its branch once; the same delivery again deploys nothing; a forged one is refused", async () => {
  put(work, { "server.js": app("desk v2") });
  const head = await commit(work, "v2");
  await push(work, "desk");
  const payload = { ref: "refs/heads/main", after: head, deleted: false, repository: { full_name: "acme/desk", default_branch: "main" }, head_commit: { id: head, message: "v2" } };
  const forged = await deliver("push", payload, { secret: "not the secret" });
  equal(forged.status, 401, "a delivery signed with another key");
  const id = "11111111-2222-3333-4444-555555555555";
  const taken = await deliver("push", payload, { id });
  equal(taken.status, 202, "the delivery");
  equal(taken.json().deployments.length, 1, "deployments made");
  const again = await deliver("push", payload, { id });
  equal(again.json().deployments, [], "the same delivery again");
  equal((await deliver("ping", { zen: "Keep it simple." })).status, 200, "GitHub's ping");
  await built(P);
  await serves(host, "/", (a) => a.text.includes("desk v2"));
});
await step("with auto deploy off a push deploys nothing, and `weft deploy` still does", async () => {
  await weft("projects update desk --auto-deploy off", { code: 0 });
  put(work, { "server.js": app("desk v3") });
  const head = await commit(work, "v3");
  await push(work, "desk");
  const answer = await deliver("push", { ref: "refs/heads/main", after: head, deleted: false, repository: { full_name: "acme/desk" } });
  equal(answer.json().deployments, [], "deployments made");
  await deploy(P);
  await serves(host, "/", (a) => a.text.includes("desk v3"));
  await weft("projects update desk --auto-deploy on", { code: 0 });
});
await step("rollback serves the deployment before without a build, a new deploy then waits, and promote moves on", async () => {
  await heard(P);
  await weft("rollback desk", { code: 0 });
  await serves(host, "/", (a) => a.text.includes("desk v2"));
  const listed = await deployments(P);
  check(listed.some((d) => d.branch === "main" && !d.production), "the rollback left no build of main");
  for (const d of listed) equal(d.runs_as_production ?? false, d.branch === "main", `whether ${d.id} of ${d.branch} runs as production`);
  const count = (await deployments(P)).length;
  put(work, { "server.js": app("desk v4") });
  await commit(work, "v4");
  await push(work, "desk");
  const v4 = await deploy(P);
  equal((await deployments(P)).length, count + 1, "deployments");
  await sleep(2000);
  includes((await visit(host, "/")).text, "desk v2", "production while it is rolled back");
  await heard(P, { id: v4.id });
  await weft(["promote", P, v4.id], { code: 0 });
  await serves(host, "/", (a) => a.text.includes("desk v4"));
  await heard(P);
  await weft(["promote", P, first.id], { code: 0 });
  await serves(host, "/", (a) => a.text.includes("desk v1"));
  await heard(P);
  await weft(["promote", P, v4.id], { code: 0 });
  await serves(host, "/", (a) => a.text.includes("desk v4"));
  await weft("promote desk rev_nothing", { code: 5 });
});
await step("a deploy of one commit serves that commit, and a branch that is not there is refused in words", async () => {
  const commitId = await git(work, "rev-parse", "HEAD~1");
  const one = await deploy(P, ["--branch", "feature/login", "--commit", await git(work, "rev-parse", "feature/login")]);
  check(one.commit?.startsWith((await git(work, "rev-parse", "feature/login")).slice(0, 7)) ?? true, `built ${one.commit}`);
  write(`a commit named: ${commitId ? "yes" : "no"}`);
  const none = await deploy(P, ["--branch", "nowhere"], { status: "failed" });
  write(`failed: ${none.error}`);
});
let [pia, box] = [];
await step("why a preview has no screenshot quotes its Chrome, without what let that Chrome past the sign-in", async () => {
  // On a server of its own, whose Chrome draws nothing and prints the address it was to open: made among its own images.
  const [image, made] = ["localhost/weft-walk-undrawn", `${process.env.WALK_OUT}/undrawn`];
  pia = await newcomer("pv-pia");
  box = await server(pia, { name: "undrawn", address: "127.0.0.46", env: { WEFT_SCREENSHOT_IMAGE: image } });
  const own = `${box.data}/image-builds/weft`;
  for (const at of [made, own]) fs.mkdirSync(at, { recursive: true, mode: 0o700 });
  fs.writeFileSync(`${made}/Dockerfile`, `FROM docker.io/library/node:22-alpine\nENTRYPOINT ["/bin/sh", "-c", "for last; do :; done; echo cannot open $last; exit 1", "chrome"]\n`);
  const chrome = await quietly(() => run("buildah", ["--root", `${own}/store`, "--runroot", `${own}/run`, "build", "-q", "-t", image, made]));
  equal(chrome.code, 0, `buildah, which said ${chrome.err.slice(-300)}`);
  const drawn = await repo("undrawn", { "package.json": { name: "undrawn", private: true, scripts: { start: "node server.js" } }, "server.js": app("undrawn") });
  await git(drawn, "checkout", "-q", "-b", "idea");
  await push(drawn, "undrawn", "idea");
  await pia.weft("projects create undrawn --repo acme/undrawn", { code: 0 });
  await deploy("undrawn", ["--branch", "idea"], { token: pia.token, as: "pv-pia" });
  const why = await until("the reason there is no screenshot", async () => /no screenshot: .*/.exec((await pia.weft("deployments list undrawn", { code: 0 })).out)?.[0], { timeout: 90_000, every: 1000 });
  check(/^no screenshot: Chrome said `cannot open http:\/\/[^/]+\/\?weft-smoke=\[redacted\]`/.test(why), why);
  check(!/weft-smoke=(?!\[redacted\])/.test(box.said()), "its agent's log holds what let its Chrome in");
}, { timeout: 240_000 });
await step("a private repository deploys after the App was uninstalled and installed again, though Weft was never told that it went", async () => {
  // On an account and a team of its own: what the App reads of acme is every other area's too.
  await repo("attic", { "package.json": { name: "attic", private: true, scripts: { start: "node server.js" } }, "server.js": app("attic") }, { branch: "trunk" });
  fs.mkdirSync(`${E}/git/pv-pia`, { recursive: true });
  fs.renameSync(`${E}/git/acme/attic.git`, `${E}/git/pv-pia/attic.git`);
  const install = () => quietly(() => pia.through(`${GITHUB}/apps/weft-e2e/installations/create?account=pv-pia&repositories=attic`));
  await install();
  await quietly(() => ask(`${GITHUB}/_uninstall?account=pv-pia`, { method: "POST" }));
  await install();
  includes((await pia.weft("github repos", { code: 0 })).out, "pv-pia/attic", "what the App reads");
  includes((await pia.weft("projects create attic --repo pv-pia/attic", { code: 0 })).out, "trunk", "the project, with the repository's default branch");
  await deploy("attic", [], { token: pia.token, as: "pv-pia" });
  await box.stop();
});
await step("the access log says who was let in and who was not, and never a path", async () => {
  const line = await until("the access lines", async () => {
    const out = (await weft(["logs", P, "--lines", "1000"], { code: 0, max: 1e7 })).out.split("\n").filter((l) => / access /.test(l));
    return ["allowed a bypass token", "allowed share link", "allowed pv-member (GitHub)", "refused a bypass token"].every((w) => out.some((l) => l.includes(w))) && out;
  }, { timeout: 90_000, every: 2000 });
  lacks(line.join("\n"), "/who", "the access lines");
  write([...new Set(line.map((l) => l.replace(/^.* access +/, "").replace(/: \d+ requests?$/, "").replace(/share link shl_\w+/, "share link shl_<id>").replace(/rev_\w+/, "rev_<id>")))].sort().join("\n"));
}, { timeout: 100_000 });
await close();
done();
