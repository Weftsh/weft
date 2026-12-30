// Signing in on the way to somewhere, in a browser that holds each page to its policy: from a terminal, by this `weft`
// and by an older one, and from a preview of a team that has asked the person onto it.
// Covers: bins/cli/src/login
// Covers: bins/control-plane/src/http/{sign_in,cli_login,preview_sign_in,page_policy,codes,cookies,canonical}
// Covers: crates/domain/src/{session,cookie_site,cli_code} crates/application/src/invitations
// Covers: crates/adapters/postgres/src/invitations web/dashboard/src/{sign-in,sign-in-preview,hosted-links}
// Covers: bins/control-plane/src/http/demo_entry web/dashboard/src/demo
// Covers: bins/control-plane/src/{cookie_reach,demo,trust} crates/adapters/github/src/lib
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import { area, ask, check, CP, deploy, done, E, equal, git, hostOf, includes, lacks, notHere, PATIENCE, push, quietly, repo, run, sleep, step, TREE, W, weft, write } from "../lib.mjs";
import { chromium, close, github, letIn, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { RELEASES } from "../machine.mjs";
import { behindItsOwnCertificate, handsOnTo } from "../own-certificate.mjs";
import { ownControl, PROGRAM } from "../own-control.mjs";
import { newcomer, server, terminal } from "../team.mjs";

area("signin", "Signing in on the way to somewhere");
const HERE = "127.0.0.36";
await chromium(HERE);
/** Every address a page's tab has been at, which its browser's history keeps. */
const history = (page) => {
  const been = [];
  page.on("framenavigated", (frame) => frame === page.mainFrame() && been.push(frame.url()));
  return been;
};
/** `weft login` by `program`, taken through the browser as `login`: the terminal, the tab, and where it had been. */
async function through(login, program) {
  const cli = await terminal(login, program);
  const page = await person();
  const been = history(page);
  await page.goto(cli.url);
  await github(page, login);
  await page.getByRole("button", { name: "Sign the CLI in" }).click();
  // GitHub says who pressed it, however lately this browser signed in.
  await github(page, login);
  await page.getByText(`Signed in as ${login}`).waitFor();
  return { cli, page, been };
}
let back;
await step("weft login in a browser: the button is pressed, the tab says it may be closed, and the terminal has its token", async () => {
  await newcomer("si-oona");
  back = await through("si-oona");
  const { cli, page } = back;
  equal(await cli.ended, 0, "how weft login ended");
  write(`the tab says: ${(await words(page)).trim()}\nweft login said:\n${cli.said()}`);
  equal(page.met, [], "what the browser refused, or met");
  includes((await weft("whoami", { token: "", as: "si-oona", env: { WEFT_CONFIG_DIR: cli.config }, code: 0 })).out, "si-oona");
});
await step("weft login hears the browser past a connection to its port that says nothing, and keeps nothing when it is stopped", async () => {
  const cli = await terminal("si-oona");
  const port = Number(new URL(cli.url).searchParams.get("port"));
  const silent = net.connect(port, "127.0.0.1");
  silent.on("error", () => {});
  await new Promise((yes) => silent.once("connect", yes));
  const page = await person();
  await page.goto(cli.url);
  await github(page, "si-oona");
  await page.getByRole("button", { name: "Sign the CLI in" }).click();
  await github(page, "si-oona");
  const how = await Promise.race([cli.ended, sleep(20_000 * PATIENCE).then(() => "still waiting")]);
  silent.destroy();
  cli.end();
  equal(how, 0, "how weft login ended, or stood after all that time");
  check(cli.token(), "the terminal has no token");
  // Somebody closes the terminal in place of going to the page.
  const left = await terminal("si-oona");
  await sleep(1000);
  left.end();
  await left.ended;
  equal(left.token(), undefined, "a token of a sign-in nobody finished");
}, { timeout: 60_000 });
await step("a browser left signed in gives the terminal nothing when somebody else is at GitHub, and its person can still finish", async () => {
  const cli = await terminal("si-oona");
  const page = await person();
  await page.goto(cli.url);
  await github(page, "si-oona");
  await page.getByRole("button", { name: "Sign the CLI in" }).click();
  await github(page, "si-piet");
  await page.getByText("si-oona asked, and GitHub says that you are si-piet").waitFor();
  write(`the tab says: ${(await words(page)).trim()}`);
  equal(cli.token(), undefined, "a token, while GitHub names somebody else");
  await page.goto(cli.url);
  await page.getByRole("button", { name: "Sign the CLI in" }).click();
  await github(page, "si-oona");
  equal(await Promise.race([cli.ended, sleep(20_000 * PATIENCE).then(() => "still waiting")]), 0, "how weft login ended once si-oona confirmed");
  cli.end();
}, { timeout: 60_000 });
await step("the sign-in screen of the hosted Weft says that signing in is agreeing to the terms, and no other Weft's does", async () => {
  const [line, page] = ["By signing in you agree to the terms", await person()];
  // The browser is at the hosted address, and this control plane answers it there.
  await page.route("https://app.weft.sh/**", async (route) => route.fulfill({ response: await route.fetch({ url: route.request().url().replace("https://app.weft.sh", CP) }) }));
  for (const [at, says] of [["https://app.weft.sh/", true], [`${CP}/`, false]]) {
    await page.goto(at);
    await page.getByRole("link", { name: "Continue with GitHub" }).waitFor();
    await settled(page);
    (says ? includes : lacks)(await words(page), line, `the sign-in screen at ${at}`);
    if (!says) continue;
    equal(await page.getByRole("link", { name: "terms", exact: true }).getAttribute("href"), "https://weft.sh/terms", "where its link goes");
    for (const width of [1280, 375, 320]) {
      await page.setViewportSize({ width, height: 800 });
      equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
      await shot(page, `signin-hosted-${width}`);
    }
  }
  write(`at app.weft.sh it says: ${line}`);
});
await step("nothing the browser's history keeps of it signs anybody in", async () => {
  const last = new URL(back.been.at(-1));
  write(`the last address it was at holds: ${[...last.searchParams.keys()].join(", ")}`);
  for (const at of back.been) check(!decodeURIComponent(at).includes(back.cli.token()), "the token is in an address the browser was at");
  const code = last.searchParams.get("code");
  check(code, "no code in the last address");
  // The code has been used, and whoever finds it has not what the terminal kept to itself.
  const again = await quietly(() => ask(`${CP}/v1/auth/cli/token`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ code, verifier: "0".repeat(64) }) }));
  check(again.status >= 400 && again.status < 500, `the code was answered ${again.status} once more`);
  lacks(again.text, "weft_", "what it was answered");
  write(`the code found there is answered ${again.status}`);
});
await step("an older weft signs in to this control plane too", async () => {
  const older = `${RELEASES}/bin/0.1.0/weft`;
  if (!fs.existsSync(older)) notHere("no older weft: tools/walk/releases.sh <tree> <folder> <the programs before>, then WALK_RELEASES=<folder>");
  const { cli, page } = await through("si-oona", older);
  equal(await cli.ended, 0, "how the older weft login ended");
  equal(page.met, [], "what the browser refused, or met");
  // An older one takes an empty WEFT_TOKEN for a token.
  const env = { WEFT_API_URL: CP, WEFT_CONFIG_DIR: cli.config, WEFT_TOKEN: undefined };
  for (const [which, program] of [["the older weft", older], ["this one, with what the older one kept", W]]) {
    const ran = await quietly(() => run(program, ["whoami"], { env }));
    equal(ran.code, 0, `whoami by ${which}`);
    includes(ran.all, "si-oona", `whoami by ${which}`);
  }
  write("the older weft is signed in, and this one with what it kept");
  await page.context().close();
});

let ola, preview;
const who = `const http = require("http");
http.createServer((q, r) => { const t = q.headers["x-weft-identity"]; r.end("the preview, for " + (t ? JSON.parse(Buffer.from(t.split(".")[1], "base64url")).login : "nobody") + "\\n"); }).listen(process.env.PORT);
`;
await step("a team of someone's own, with a preview and two people asked onto it", async () => {
  ola = await newcomer("si-ola");
  await server(ola, { name: "sign", address: HERE, plain: true });
  const work = await repo("si-app", { "package.json": { name: "si-app", private: true, scripts: { start: "node server.js" } }, "server.js": who });
  await git(work, "branch", "idea");
  await push(work, "si-app", "idea");
  await ola.weft("projects create si-app --repo acme/si-app", { code: 0 });
  preview = hostOf((await deploy("si-app", ["--branch", "idea"], { token: ola.token, as: "si-ola" })).url);
  for (const login of ["si-pia", "si-rex"]) await ola.weft(["members", "add", login], { code: 0 });
}, { timeout: 200_000 });
/** Opens the preview as `login`, who signs in on the way: the tab, on the page that asks which team they are to act for. */
async function opens(login) {
  const page = await person();
  await page.goto(`http://${preview}:8080/a/page?of=it`);
  await github(page, login);
  await page.getByRole("button", { name: "Join si-ola's team" }).waitFor({ timeout: 10_000 });
  return page;
}
/** They land in the preview, once its server has heard that they joined. */
async function lands(page, login) {
  await page.waitForURL(/\/a\/page\?of=it$/);
  await letIn(page);
  includes(await words(page), `the preview, for ${login}`, "where they land");
}
await step("someone asked onto a team who opens its preview first is asked as they sign in, presses Join, and lands in the preview", async () => {
  const page = await opens("si-pia");
  await settled(page);
  write(`si-pia reads: ${await words(page)}`);
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 800 });
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `signin-asked-${width}`);
  }
  await page.getByRole("button", { name: "Join si-ola's team" }).click();
  await lands(page, "si-pia");
  equal(page.met.filter((m) => !/\b401\b/.test(m)), [], "what the browser refused, or met");
  includes((await ola.weft("members list", { code: 0 })).out, "si-pia", "who is on the team");
  await page.context().close();
});
await step("someone who starts a team of their own there instead is still kept out of the preview, and may join for it", async () => {
  const page = await opens("si-rex");
  await page.getByRole("button", { name: "Start a team of my own" }).click();
  await page.getByText("You go on acting for the team you are on").waitFor();
  write(`si-rex reads: ${await words(page)}`);
  equal(await page.getByRole("button", { name: "Start a team of my own" }).count(), 0, "ways to start a second team");
  await page.getByRole("button", { name: "Join si-ola's team" }).click();
  await lands(page, "si-rex");
  await page.goto(`${CP}/`);
  await page.getByRole("button", { name: "Sign out" }).first().waitFor();
  await settled(page);
  lacks(await page.locator("main").innerText(), "si-app", "the projects of the team they go on acting for");
  equal(page.met.filter((m) => !/\b401\b/.test(m)), [], "what the browser refused, or met");
  await page.context().close();
});
await step("a control plane whose GitHub is behind a certificate that only its SSL_CERT_FILE knows signs people in, and without that line nobody", async () => {
  const heard = [];
  const hand = handsOnTo(4701, () => {}, "127.0.0.1");
  const proxy = await behindItsOwnCertificate(4783, (asked, answer) => (heard.push(`${asked.method} ${asked.url.split("?")[0]}`), hand(asked, answer)), "127.0.0.1");
  const own = ownControl(4782);
  const env = { WEFT_GITHUB_URL: proxy, WEFT_GITHUB_API_URL: proxy, WEFT_OPEN_SIGN_UP: "1", WEFT_DASHBOARD_DIR: `${TREE}/web/dashboard/out` };
  const log = (name) => fs.readFileSync(`${E}/walk/cp-${name}.log`, "utf8");
  const exchanged = "POST /login/oauth/access_token";
  let stop = await own.start("proxied", { ...env, SSL_CERT_FILE: `${E}/ca/ca.pem` });
  const page = await person();
  await signIn(page, "si-quin", { at: `${own.at}/` });
  check(heard.includes(exchanged), "the sign-in did not go through the proxy");
  includes(log("proxied"), `SSL_CERT_FILE names ${E}/ca/ca.pem: calls to GitHub go by it`, "what it says as it starts");
  equal(log("proxied").match(/calls to vendors go by the authority/g)?.length, 1, "warnings that calls go by it");
  await page.context().close();
  await stop();
  heard.length = 0;
  stop = await own.start("unproxied", { ...env, SSL_CERT_FILE: undefined });
  const refused = await person();
  await refused.goto(`${own.at}/`);
  await refused.getByRole("link", { name: /Continue with GitHub/ }).first().click();
  await github(refused, "si-quin");
  await refused.getByText("UnknownIssuer").waitFor();
  write(`without it, si-quin reads: ${await words(refused)}`);
  equal(heard.includes(exchanged), false, "whether GitHub was handed the code");
  await refused.context().close();
  await stop();
}, { timeout: 60_000 });
await step("an operator's digest of a reviewer's password starts a control plane, and the password in its place does not", async () => {
  const own = ownControl(4779);
  const password = "si-reviewers-own-password";
  const digest = (input) => spawnSync(PROGRAM, ["digest-password"], { input, env: {}, encoding: "utf8", timeout: 20_000 });
  const made = digest(`${password}\n`);
  equal(made.status, 0, "how digest-password ended");
  check(/^\$argon2id\$v=19\$\S+\n$/.test(made.stdout), "it printed something else than one digest");
  const short = digest("too short\n");
  equal([short.status === 0, short.stdout], [false, ""], "whether a short password has a digest");
  includes(short.stderr, "fewer than 16 characters");
  const reviewer = { WEFT_DEMO: "1", WEFT_DEMO_REVIEWER_EMAIL: "si-reviewer@example.com" };
  await (await own.start("reviewer", { ...reviewer, WEFT_DEMO_REVIEWER_DIGEST: made.stdout.trim() }))();
  const env = { ...own.settings, ...reviewer, WEFT_DEMO_REVIEWER_DIGEST: password };
  const refused = spawnSync(PROGRAM, [], { env, encoding: "utf8", timeout: 20_000 });
  equal(refused.status, 1, "how a control plane with the password for its digest ended");
  includes(refused.stderr, "WEFT_DEMO_REVIEWER_DIGEST is not an Argon2id digest");
  for (const said of [refused.stderr, fs.readFileSync(`${E}/walk/cp-reviewer.log`, "utf8")]) {
    for (const secret of [password, made.stdout.trim(), reviewer.WEFT_DEMO_REVIEWER_EMAIL]) lacks(said, secret, "what it said as it started");
  }
}, { timeout: 60_000 });
await step("a control plane with WEFT_DEMO=1 answers a browser in the demo from samples and lets it change nothing, and without it takes it for nobody", async () => {
  const own = ownControl(4779);
  const cookie = "weft_session=demo_walk";
  const who = () => ask(`${own.at}/v1/me`, { who: "a browser in the demo", headers: { cookie } });
  let stop = await own.start("demo", { WEFT_DEMO: "1" });
  includes(fs.readFileSync(`${E}/walk/cp-demo.log`, "utf8"), "the demo is on (WEFT_DEMO)", "what it says as it starts");
  const demo = await who();
  equal([demo.status, demo.json().team], [200, "demo"], "who it is told it is");
  includes(demo.json().demo, "all of it is made-up sample data, and nothing in it can be changed");
  const shown = (path) => ask(`${own.at}/v1/projects${path}`, { who: "a browser in the demo", headers: { cookie } });
  const failed = (await shown("/blog")).json().newest;
  equal(failed.status, "failed", "how the newest build of the demo's blog ended");
  const log = (await shown(`/blog/deployments/${failed.id}/logs`)).json();
  includes(log.lines.at(-1).text, "POSTS_API_URL is not set", "the end of the log of the demo's failed build");
  const made = await ask(`${own.at}/v1/projects`, {
    method: "POST", who: "a browser in the demo", body: '{"name":"si-shop","repo":"acme/shop"}',
    headers: { cookie, origin: own.at, "content-type": "application/json" },
  });
  equal(made.status, 403, "a project made in the demo");
  includes(made.text, `${own.at}/v1/auth/github`, "where to sign in instead");
  lacks((await own.op("projects list", { code: 0 })).all, "si-shop", "the projects there are");
  await stop();
  stop = await own.start("no-demo", {});
  equal((await who()).status, 401, "the same browser where the demo is off");
  await stop();
}, { timeout: 60_000 });
await step("somebody signed out looks around the demo from the sign-in page, goes on from it to GitHub, and the link takes nobody's session", async () => {
  const own = ownControl(4778);
  const stop = await own.start("look-around", { WEFT_DEMO: "1", WEFT_OPEN_SIGN_UP: "1", WEFT_DASHBOARD_DIR: `${TREE}/web/dashboard/out` });
  const page = await person();
  const bar = page.getByRole("banner").getByText("This is sample data");
  const looks = async () => {
    await page.goto(`${own.at}/`);
    await page.getByRole("link", { name: "Look around the demo" }).click();
    await bar.waitFor();
  };
  await looks();
  // A page without samples asks for nothing, so it is whole whatever the demo answers by now.
  await page.getByRole("link", { name: "Marketplace", exact: true }).click();
  await page.getByText("The demo leaves this out").waitFor();
  for (const width of [1280, 375, 320]) {
    await page.setViewportSize({ width, height: 800 });
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `signin-demo-${width}`);
  }
  write(`the demo's marketplace says: ${await words(page)}`);
  await page.getByRole("button", { name: "Leave the demo" }).click();
  await looks();
  await page.getByRole("banner").getByRole("link", { name: "Continue with GitHub" }).click();
  await github(page, "si-vera");
  await page.getByRole("banner").getByText("si-vera").waitFor();
  equal(await bar.count(), 0, "bars of the demo, signed in");
  await page.goto(`${own.at}/v1/auth/demo`);
  await page.getByRole("banner").getByText("si-vera").waitFor();
  await page.context().close();
  await stop();
}, { timeout: 60_000 });
await close();
done();
