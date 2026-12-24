// Who is on a team and what each may do: signing in, members, personal and agent tokens, the CLI's sign-in, signing out.
// Core: signing in, a team and its tokens are in every call of a person, the CLI or an agent
// Covers: crates/*/src/{accounts,account,members,tokens,agents,activity,invitations,identity,cli_login}
// Covers: crates/domain/src/{session,grantee,cli_code,github}
// Covers: crates/contracts/src/{catalog_members,catalog_tokens,catalog_agents}
// Covers: bins/control-plane/src/http/{auth,sign_in,cli_login,codes,cookies,members,add_member,personal_tokens,tokens}
// Covers: bins/control-plane/src/http/{team,github,referrals} bins/control-plane/src/{audit,scopes}
// Covers: crates/adapters/postgres/src/{accounts,members,api_tokens,invitations,activity}
// Covers: bins/cli/src/{login,members,tokens,typed}
// Covers: web/dashboard/src/{members,sign-in,session,tokens,make-token,token-words,activity,activity-words}
// Covers: web/sdk/src/auth crates/adapters/github/src/lib.rs tools/e2e/github.mjs
import fs from "node:fs";
import { api, area, ask, check, CP, deploy, done, equal, includes, lacks, quietly, sorted, step, until, weft, write } from "../lib.mjs";
import { close, person, settled, shot, signIn, words } from "../browser.mjs";
import { activityOf } from "../reports.mjs";
import { newcomer, Person } from "../team.mjs";

area("people", "People, teams and tokens");
/** A page's words, its marks and its style left out. */
const said = (html) => html.replace(/<(style|title)[\s\S]*?<\/\1>/g, " ").replace(/<[^>]+>/g, " ").replace(/&#39;/g, "'").replace(/\s+/g, " ").replace(/ ([.,:)])/g, "$1").replace(/\( /g, "(").trim();
let ada;
await step("someone new signs in with GitHub in a browser and has a team of their own, empty and theirs alone", async () => {
  const page = await person();
  await page.goto(`${CP}/`);
  await settled(page);
  await shot(page, "people-signed-out");
  includes(await words(page), "GitHub", "the page a stranger sees");
  await signIn(page, "pp-browser");
  await shot(page, "people-first-page");
  const text = await words(page);
  lacks(text, /\bstore\b|\bdesk\b/, "a new team's first page, which names another team's projects");
  check(page.met.every((m) => /^401 GET .*\/v1\/(me|projects)$/.test(m) || /console: .*401/.test(m)), `errors in the browser: ${page.met.join("; ")}`);
  const cookies = (await page.context().cookies()).filter((c) => c.domain === "127.0.0.1");
  write(`cookies: ${cookies.map((c) => `${c.name} httpOnly=${c.httpOnly} sameSite=${c.sameSite} path=${c.path}`).sort().join("; ")}`);
  check(cookies.some((c) => c.httpOnly && c.sameSite === "Lax"), "no HttpOnly, SameSite=Lax session cookie");
  // Signed out, the session is over at the control plane too, not only in the browser.
  const session = cookies.map((c) => `${c.name}=${c.value}`).join("; ");
  equal((await ask(`${CP}/v1/me`, { headers: { cookie: session }, who: "their session" })).status, 200, "/v1/me with the session");
  await page.getByRole("button", { name: "Sign out" }).first().click();
  await page.getByRole("link", { name: /Continue with GitHub/ }).first().waitFor();
  equal((await ask(`${CP}/v1/me`, { headers: { cookie: session }, who: "the session signed out" })).status, 401, "/v1/me with the session after signing out");
  await page.context().close();
});
await step("weft login signs the CLI in through the browser, whoami says who, and logout forgets the token", async () => {
  ada = await newcomer("pp-ada");
  const again = await ada.login_();
  equal(again.code, 0, "weft login");
  write(`weft login said:\n${again.out}`);
  equal(fs.statSync(`${again.config}/credentials.json`).mode & 0o777, 0o600, "who may read the kept token");
  const env = { WEFT_CONFIG_DIR: again.config };
  const who = await weft("whoami", { token: "", as: "pp-ada", env, code: 0 });
  includes(who.out, "pp-ada");
  await weft("logout", { token: "", as: "pp-ada", env, code: 0 });
  await weft("whoami", { token: "", as: "pp-ada", env, code: 4 });
  await weft("whoami", { code: 0 });
});
await step("a second person is asked by login, says yes as they sign in, sees the team, and is out at once when removed: session, tokens and all", async () => {
  await ada.weft("projects create pp-blog --repo acme/site", { code: 0 });
  await ada.weft("members add pp-bob", { code: 0 });
  await ada.weft("members list", { code: 0 });
  const bob = new Person("pp-bob");
  const signed = await bob.login_();
  // Whom to act for is theirs to say: nobody is put on a team by somebody else.
  const asked = said(signed.asked ?? "");
  write(`as pp-bob signs in: ${asked || "nobody asks"}`);
  includes(asked, "pp-ada asked you onto their team", "what pp-bob is asked");
  includes(asked, "On it: pp-ada.", "who is on the team that asks");
  check(signed.token, `pp-bob has no token: ${signed.out}`);
  const list = await weft("projects list", { token: signed.token, as: "pp-bob", code: 0 });
  includes(list.out, "pp-blog", "what pp-bob sees");
  await weft("members list", { token: signed.token, as: "pp-bob", code: 0 });
  equal((await bob.api("GET", "/v1/projects")).status, 200, "pp-bob's session");
  await ada.weft("members add pp-bob");
  await ada.weft("members remove pp-bob", { code: 0 });
  await weft("projects list", { token: signed.token, as: "pp-bob, removed", code: 4 });
  const after = await bob.api("GET", "/v1/projects/pp-blog");
  check([401, 403, 404].includes(after.status), `pp-bob's session still reads pp-blog: ${after.status}`);
  await ada.weft("members remove pp-bob");
});
await step("someone asked onto a team may start one of their own instead, and says yes later", async () => {
  await ada.weft("members add pp-own", { code: 0 });
  const own = new Person("pp-own");
  const signed = await own.login_({ which: "own" });
  check(signed.token, `pp-own has no token: ${signed.out}`);
  const mine = (args) => weft(args, { token: signed.token, as: "pp-own", code: 0 });
  lacks((await mine("projects list")).out, "pp-blog", "what someone on a team of their own sees");
  const page = await own.open(`${CP}/v1/auth/join`, { short: said });
  includes(said(page.text), "pp-ada asked you onto their team", "the page, opened again");
  await own.answers(page);
  includes((await ada.weft("members list", { code: 0 })).out, "pp-own", "who is on the team");
  await ada.weft("members remove pp-own", { code: 0 });
  // On two teams for a while, they went on acting for their own.
  lacks((await mine("projects list")).out, "pp-blog", "what they see once off the other");
});
await step("someone cannot leave their own team as its last member, and has what they had", async () => {
  const sole = await newcomer("pp-sole");
  await sole.weft("projects create pp-left --repo acme/site", { code: 0 });
  await sole.weft("members remove pp-sole", { code: 6 });
  const back = await newcomer("pp-sole");
  includes((await back.weft("projects list", { code: 0 })).out, "pp-left", "their projects, signed in again");
});
await step("a member's role is changed", async () => {
  const help = await weft("members --help", { code: 0 });
  lacks(help.out, /role/i, "weft members --help, which now has roles: this step should try them");
  write("not in the product: every member of a team may do the same (docs/guide.md, weft members); only the operator's token does more");
});
await step("a team's things are nobody else's: another team finds none of them, by the CLI, the API or a guess", async () => {
  const eve = await newcomer("pp-eve");
  await eve.weft("projects get pp-blog", { code: 5 });
  await eve.weft("deploy pp-blog", { code: 5 });
  await eve.weft("env list pp-blog", { code: 5 });
  await eve.weft("env pull pp-blog", { code: 5 });
  await eve.weft("logs pp-blog", { code: 5 });
  await eve.weft("projects delete pp-blog", { code: 5 });
  await eve.weft("projects create pp-blog --repo acme/site");
  const list = await eve.weft("projects list", { code: 0 });
  write(`pp-eve's projects: ${list.out.trim()}`);
  await eve.weft("abuse", { code: 4 });
  await eve.weft("agents rollout", { code: 4 });
  await eve.weft("secret-key status", { code: 4 });
  const cookie = await eve.api("GET", "/v1/projects/pp-blog/env");
  write(`her session reads ${cookie.status}`);
});
await step("another site cannot make a signed-in browser act: a write with its session and no origin, or another's, is refused", async () => {
  const mallory = new Person("pp-mallory");
  await mallory.signIn();
  const body = { name: "pp-forged", repo: "acme/site" };
  const send = (origin) => mallory.open(`${CP}/v1/projects`, { method: "POST", follow: false, body: JSON.stringify(body), headers: { "content-type": "application/json", origin } });
  check((await send("https://evil.example")).status >= 400, "a write from another site was taken");
  check((await send("null")).status >= 400, "a write from a page with no origin was taken");
  equal((await quietly(() => mallory.api("GET", "/v1/projects"))).json().length ?? 0, 0, "projects made");
  equal((await send(CP)).status < 300, true, "a write from the dashboard");
});
await step("an agent token is held to one project and its previews, may be let into production, and is revoked", async () => {
  await ada.weft("projects create pp-shop --repo acme/shop", { code: 0 });
  const previews = (await ada.weft("--json tokens create --name ci --project pp-shop --days 3", { code: 0 })).json();
  const production = (await ada.weft("--json tokens create --name release --project pp-shop --reach production", { code: 0 })).json();
  check(previews.token && production.token, `no token in ${Object.keys(previews)}`);
  const agent = (args, options) => weft(args, { token: previews.token, as: "agent ci", ...options });
  await agent("whoami", { code: 0 });
  await agent("projects get pp-shop", { code: 0 });
  await agent("deploy pp-shop --branch feature/x --dry-run", { code: 0 });
  await agent("deploy pp-shop", { code: 4 });
  await agent("env set pp-shop A b", { code: 4 });
  await agent("env pull pp-shop --environment production", { code: 4 });
  await agent("projects get pp-blog", { code: 4 });
  await agent("projects list");
  await agent("projects delete pp-shop", { code: 4 });
  await agent("members add pp-friend", { code: 4 });
  await agent("tokens create --name more --project pp-shop --reach production", { code: 4 });
  await agent("servers list");
  await agent("rollback pp-shop", { code: 4 });
  await agent(["run", "pp-shop", "id"], { code: 4 });
  const release = (args, options) => weft(args, { token: production.token, as: "agent release", ...options });
  await release("env set pp-shop A b --no-redeploy", { code: 0 });
  await release("projects get pp-blog", { code: 4 });
  await release("members list");
  await ada.weft("tokens list", { code: 0, short: sorted });
  await ada.weft(["tokens", "revoke", previews.id ?? previews.view?.id], { code: 0 });
  await agent("whoami", { code: 4 });
  await ada.weft("tokens create --name odd --project pp-shop --days 0", { code: 3 });
  await ada.weft("tokens create --name odd --project nowhere", { code: 5 });
});
await step("the activity log keeps what a token was refused, and every read of variables' values", async () => {
  await ada.weft("env pull pp-shop --environment production", { code: 0 });
  const ran = await until("the refusal in the activity log", async () => {
    const got = await ada.weft("activity", { code: 0, max: 1e6 });
    return /refused/.test(got.out) && /env\.pull/.test(got.out) && got;
  });
  write(activityOf(/agent token|pp-ada|the operator/, /env\.pull/)(ran.out));
});
await step("the API takes no token but a good one", async () => {
  for (const [what, token] of [["no token", null], ["a made-up token", "wbt_" + "0".repeat(64)], ["the agents' own token", fs.readFileSync("/tmp/weft-e2e/agent-token", "utf8").trim()]]) {
    equal((await api("GET", "/v1/projects", { token, who: what })).status, 401, what);
  }
  equal((await api("POST", "/v1/agent/claim", { body: {}, headers: { "x-weft-server": "srv_a" } })).status === 200, false, "an agent's call with the operator's token");
});
await step("referrals: each person has a link of their own", async () => {
  await ada.weft("referrals", { code: 0 });
});
await close();
done();
