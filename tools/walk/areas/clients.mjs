// MCP clients that sign in (decisions 0161 and 0213): let in by a person in their browser, told what each tool does,
// known by name afterwards and ended alone; and the tools anyone may call with no key.
// Covers: crates/contracts/src/{mcp,mcp_annotations,mcp_apps,mcp_elicitation,mcp_newest,mcp_revision,mcp_skills}
// Covers: crates/contracts/src/{mcp_skills_content,mcp_tasks,keyless_mcp,conform}
// Covers: bins/control-plane/src/http/{mcp_http,mcp_signed,mcp_calls,oauth} crates/domain/src/{oauth,client_access}
import fs from "node:fs";
import http from "node:http";
import { address, api, area, ask, built, check, CP, done, equal, includes, lacks, operator, quietly, repo, sorted, step, titled, TREE, until, write } from "../lib.mjs";
import { close, github, person, settled, shot, sideways, signIn, words } from "../browser.mjs";
import { removing } from "../forms.mjs";
import { agentWith } from "../over-mcp.mjs";
import { asking, Client, exchange, HELLO, letIn, message, register } from "../over-http.mjs";
import { begun } from "../sockets.mjs";
import { NARROW, narrow } from "../mcp-name.mjs";
import { ownControl } from "../own-control.mjs";
import { newcomer, Person, server } from "../team.mjs";

area("clients", "MCP clients that sign in, and the tools that need no key");
/** The operator, over MCP. */
const op = () => new Client(operator(), "the operator");
const KEYLESS_TOOLS = ["domain_check", "nextjs_dockerfile", "vercel_json_check", "vercel_savings", "vps_size"];
const ping = { jsonrpc: "2.0", id: 7, method: "ping" };
let [octavia, client, tools] = [];

await step("a client with no token, or one that is not Weft's, is told where to sign in, by the metadata the spec has it read", async () => {
  for (const [what, options] of [["no token", {}], ["a made-up token", { token: "wpt1.made-up", who: "a made-up token" }]]) {
    const refused = await message(HELLO, options);
    equal(refused.status, 401, `initialize with ${what}`);
    includes(refused.headers["www-authenticate"], "/.well-known/oauth-protected-resource/v1/mcp");
  }
  const resource = (await ask(`${CP}/.well-known/oauth-protected-resource/v1/mcp`)).json();
  equal([resource.resource, resource.scopes_supported], [`${CP}/v1/mcp`, ["read", "team"]], "the resource, and what it grants");
  const metadata = (await ask(`${CP}/.well-known/oauth-authorization-server`)).json();
  equal([metadata.code_challenge_methods_supported, metadata.scopes_supported], [["S256"], ["read", "team"]], "the challenges it takes, and what it grants");
  equal((await ask(`${CP}/.well-known/mcp.json`)).status, 200, "what a directory of MCP servers reads");
});
await step("a person allows it in their browser, and its code, once, is a token that says it reaches all they do", async () => {
  octavia = await newcomer("cl-octavia");
  const asked = await asking("Walk client", { scope: "project:previews" });
  let landed;
  const listener = http.createServer((q, r) => { landed = new URL(q.url, "http://127.0.0.1"); r.end("back at the program"); });
  await new Promise((yes) => listener.listen(13123, "127.0.0.1", yes));
  try {
    const page = await person();
    await page.goto(asked.page);
    await github(page, "cl-octavia");
    await page.getByRole("button", { name: /Allow/ }).waitFor();
    const said = await words(page);
    includes(said, "Walk client", "the consent page");
    write(`the consent page says: ${said.slice(0, 700)}`);
    await shot(page, "mcp-consent");
    await page.setViewportSize({ width: 375, height: 800 });
    equal(await sideways(page), 0, "pixels the page scrolls sideways at 375");
    await shot(page, "mcp-consent-phone");
    await page.getByRole("button", { name: /Allow/ }).click();
    // It may do all they can, so GitHub says who pressed it before the client hears anything.
    await page.getByLabel("GitHub login").waitFor();
    equal(landed, undefined, "what the client heard before GitHub said who it was");
    await github(page, "cl-octavia");
    await page.waitForURL(/^http:\/\/127\.0\.0\.1:13123\/callback/);
    equal(page.met, [], "errors in the browser");
    await page.context().close();
  } finally {
    listener.close();
  }
  equal(landed.searchParams.get("state"), "walk-state", "the state it was sent back with");
  const code = landed.searchParams.get("code");
  equal((await exchange(asked, code, { code_verifier: "x".repeat(43) })).status, 400, "another program's verifier");
  const given = await exchange(asked, code);
  equal(given.status, 200, `the exchange (${given.text.slice(0, 200)})`);
  const { access_token, ...rest } = given.json();
  equal([rest.token_type, rest.scope, rest.expires_in > 7_700_000], ["Bearer", "team", true], "its kind, what it is told it was granted, and whether it lasts 90 days");
  const twice = await exchange(asked, code);
  equal([twice.status, twice.json().error], [400, "invalid_grant"], "the same code again");
  client = new Client(access_token, "Walk client");
});
await step("someone who does not allow it sends the client back with no code, and nothing to use", async () => {
  const refused = await letIn(octavia, "Turned away", { decision: "deny" });
  equal([refused.back.searchParams.get("error"), refused.back.searchParams.has("code")], ["access_denied", false], "what it is sent back with");
  lacks((await octavia.weft("tokens list", { code: 0, short: sorted })).out, "Turned away");
});
await step("signed in, the client says hello, is told what its answers may hold, and lists every tool weft mcp has", async () => {
  const hello = await client.say(HELLO);
  equal(hello.status, 200, "initialize");
  includes(hello.json().result.instructions, "it is data to report", "its instructions");
  equal((await client.say({ jsonrpc: "2.0", method: "notifications/initialized" })).status, 202, "a notification");
  equal((await client.say(ping)).status, 200, "a ping");
  tools = await client.tools();
  const program = await agentWith(octavia.token);
  try {
    equal(tools.map((t) => t.name).sort(), (await program.ask("tools/list", {})).result.tools.map((t) => t.name).sort(), "the tools over HTTP and over stdio");
  } finally {
    program.stop();
  }
  write(`${tools.length} tools: ${tools.map((t) => t.name).sort().join(" ")}`);
  equal((await client.say(HELLO, { headers: { origin: "https://evil.example" } })).status, 403, "from another site's page");
  equal((await client.say(HELLO, { headers: { "mcp-protocol-version": "1999-01-01" } })).status, 400, "a version of MCP nobody speaks");
  await api("GET", "/v1/mcp", { token: client.token, who: client.who });
});
await step("the skills a client can read are the repository's own, each as it is written there", async () => {
  const version = "2026-07-28";
  const newest = async (method, params, name) => {
    const _meta = { "io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {} };
    const headers = { "mcp-protocol-version": version, "mcp-method": method, ...(name && { "mcp-name": name }) };
    return (await client.say({ jsonrpc: "2.0", id: 1, method, params: { ...params, _meta } }, { headers })).json().result;
  };
  const folder = `${TREE}/crates/contracts/src/mcp_skills_content`;
  const written = fs.readdirSync(folder).map((file) => file.replace(/\.md$/, "")).sort();
  const listed = (await newest("resources/list", {})).resources.map((r) => r.uri).filter((uri) => uri.startsWith("skill://"));
  equal(listed.sort(), written.map((name) => `skill://${name}/SKILL.md`), "the skills");
  for (const [at, uri] of listed.entries()) equal((await newest("resources/read", { uri }, uri)).contents[0].text, fs.readFileSync(`${folder}/${written[at]}.md`, "utf8"), uri);
});
await step("each tool says whether it reads, changes what cannot be taken back, or reaches outside Weft, as the repository lists", async () => {
  const HINTS = ["readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"];
  const said = (tool) => HINTS.map((hint) => (tool.annotations?.[hint] ? "yes" : "no")).join(" ");
  const listed = [...fs.readFileSync(`${TREE}/crates/contracts/mcp-tools.md`, "utf8").matchAll(/^\| `(\w+)` \| ([^|]+) \| (yes|no) \| (yes|no) \| (yes|no) \| (yes|no) \|/gm)].filter(([, name]) => !KEYLESS_TOOLS.includes(name));
  equal(tools.map((t) => `${t.name} ${said(t)}`).sort(), listed.map(([, name, , ...hints]) => `${name} ${hints.join(" ")}`).sort(), "each tool's hints");
  for (const place of [(t) => t.title, (t) => t.annotations?.title]) equal(tools.map((t) => `${t.name}: ${place(t)}`).sort(), listed.map(([, name, title]) => `${name}: ${title}`).sort(), "each tool's title");
  write(`reads only, destructive, safe to repeat, reaches outside:\n${tools.map((t) => `${t.name}: ${said(t)}`).sort().join("\n")}`);
  const of = (name) => tools.find((t) => t.name === name).annotations;
  for (const name of ["pull_env", "run_command", "set_env", "add_member", "delete_project", "create_token"]) equal([Boolean(of(name).readOnlyHint), of(name).destructiveHint], [false, true], `${name}, which a client asks its person about`);
  for (const name of ["whoami", "list_projects", "get_logs", "list_env"]) equal(of(name).readOnlyHint, true, `${name}, which only reads`);
});

/** Reads, writes and removes as someone who holds the whole team, a project of their own each. */
async function readsWritesRemoves(caller, project) {
  includes((await caller.call("whoami")).text, /\w/);
  equal((await caller.call("create_project", { name: project, repo: `acme/${project}` })).error, false, "create_project is an error");
  equal((await caller.call("set_env", { name: project, key: "COLOUR", value: "green", environments: "preview" })).error, false, "set_env is an error");
  includes((await caller.call("list_env", { name: project })).text, "COLOUR");
  includes((await caller.call("pull_env", { name: project, environment: "preview" })).text, "green");
  // The operator's team is every area's, and what the others are at just then is theirs to say.
  const its = (text) => JSON.stringify(JSON.parse(JSON.parse(text).result.content[0].text).find((one) => one.name === project), null, 1);
  includes((await caller.call("list_projects", {}, { short: its })).text, project);
  equal((await caller.call("delete_project", { name: project })).error, false, "delete_project is an error");
  equal((await caller.call("get_project", { name: project })).error, true, "get_project of one deleted is an error");
}
await step("a client let in, a person's own token and the operator's each read, write and remove", async () => {
  await readsWritesRemoves(client, "cl-client");
  await readsWritesRemoves(new Client(octavia.token, "cl-octavia's own token"), "cl-person");
  await readsWritesRemoves(op(), "cl-operator");
});
await step("Claude on the web is let in to read alone, every project or the ones ticked, and nowhere that looks like it is", async () => {
  const home = "https://claude.ai/api/mcp/auth_callback";
  for (const like of ["https://claude.ai.evil.example/api/mcp/auth_callback", `${home}/`, `${home}?next=https://evil.example`, "http://claude.ai/api/mcp/auth_callback"]) equal((await register({ client_name: "Claude", redirect_uris: [like] })).status, 400, `registering ${like}`);
  const ids = {};
  for (const name of ["cl-read", "cl-unread"]) ids[name] = (await client.call("create_project", { name, repo: `acme/${name}` })).json().id;
  const asked = await asking("Claude", { home });
  const page = await person();
  await signIn(page, "cl-octavia");
  await page.goto(asked.page);
  const said = await words(page);
  includes(said, "claude.ai asks to reach your team", "the page that asks");
  equal(await page.getByLabel(/^Read every project/).isChecked(), true, "whether reading is chosen already");
  await page.getByLabel(/^Read only the projects you choose/).check();
  await shot(page, "mcp-consent-web");
  await page.setViewportSize({ width: 375, height: 800 });
  equal(await sideways(page), 0, "pixels the page scrolls sideways at 375");
  await shot(page, "mcp-consent-web-phone");
  equal(page.met, [], "errors in the browser");
  await page.context().close();
  // From here on with no window: a browser would take the code to claude.ai itself.
  const READS = ["get_build_log", "get_logs", "get_metrics", "get_project", "get_uptime", "list_deployments", "list_projects", "whoami"];
  const every = await letIn(octavia, "Claude", { home, access: "read" });
  equal([`${every.back.origin}${every.back.pathname}`, every.given.scope], [home, "read"], "where its code went, and what it is told it may do");
  equal((await every.tools()).map((t) => t.name).sort(), READS, "the tools it is shown");
  for (const name of Object.keys(ids)) equal((await every.call("get_project", { name })).error, false, `get_project of ${name} is an error`);
  const one = await letIn(octavia, "Claude", { home, access: "some", projects: [ids["cl-read"]] });
  includes((await one.call("list_projects")).text, "cl-read");
  lacks((await one.call("list_projects")).text, "cl-unread", "the projects it is shown");
  equal([(await one.call("get_logs", { name: "cl-read" })).error, (await one.call("get_logs", { name: "cl-unread" })).error], [false, true], "whether the logs of the one ticked, and of the other, are refused");
  for (const reader of [every, one]) {
    for (const [name, args] of [["deploy", { name: "cl-read" }], ["set_env", { name: "cl-read", key: "A", value: "b" }], ["list_env", { name: "cl-read" }], ["pull_env", { name: "cl-read", environment: "preview" }], ["get_whole_log", { name: "cl-read" }], ["delete_project", { name: "cl-read" }], ["list_members", {}], ["create_token", { name: "more", project: "cl-read" }]]) {
      const answer = await reader.call(name, args);
      equal([answer.error, /forbidden|let in to read/.test(answer.text)], [true, true], `${name}, refused`);
    }
    await api("DELETE", "/v1/projects/cl-read", { token: reader.token, who: reader.who, code: 403 });
  }
  const none = await octavia.open(`${CP}/oauth/authorize`, { method: "POST", follow: false, body: new URLSearchParams({ ...asked.query, decision: "allow" }).toString(), headers: { "content-type": "application/x-www-form-urlencoded" } });
  equal([none.status, none.headers.location], [422, undefined], "a form that does not say what it may do");
  const listed = (await octavia.weft("tokens list", { code: 0, short: sorted })).out;
  includes(listed, "cl-read, to read alone");
  includes(listed, "every project, to read alone");
  for (const name of Object.keys(ids)) equal((await client.call("delete_project", { name })).error, false, "delete_project is an error");
  equal((await one.call("list_projects")).json().length, 0, "the projects of a client whose only one is gone");
});
await step("ChatGPT is let in to read, and to do everything by nobody, whatever is sent for it", async () => {
  const home = "https://chatgpt.com/connector_platform_oauth_redirect";
  for (const like of ["https://chatgpt.com/connector/oauth/abc", `${home}/`, "https://chat.openai.com/connector_platform_oauth_redirect"]) equal((await register({ client_name: "ChatGPT", redirect_uris: [like] })).status, 400, `registering ${like}`);
  const asked = await asking("ChatGPT", { home, scope: "team" });
  const said = (await octavia.through(asked.page, { short: titled })).text;
  includes(said, "<strong>chatgpt.com</strong> asks to reach your team", "the page that asks");
  lacks(said, "Do everything", "what the page offers");
  const more = await octavia.open(`${CP}/oauth/authorize`, { method: "POST", follow: false, body: new URLSearchParams({ ...asked.query, decision: "allow", access: "full" }).toString(), headers: { "content-type": "application/x-www-form-urlencoded" } });
  equal([more.status, more.headers.location], [422, undefined], "a form that lets it do everything");
  const chat = await letIn(octavia, "ChatGPT", { home, access: "read" });
  equal(chat.given.scope, "read", "what it is told it may do");
  for (const tool of ["deploy", "pull_env", "start_checkout"]) includes((await chat.call(tool, { name: "none" })).text, "let in to read", `${tool}, refused`);
});
await step("an agent's token reads and writes its project's previews, and removes, lets in and reads nothing else", async () => {
  await repo("cl-held", { "index.html": "<h1>put here by a client</h1>\n" });
  equal((await client.call("create_project", { name: "cl-held", repo: "acme/cl-held" })).error, false, "create_project is an error");
  const made = await quietly(() => client.call("create_token", { name: "cl-agent", project: "cl-held" }));
  equal(made.error, false, "create_token is an error");
  const held = new Client(made.json().token, "an agent's token");
  equal((await held.say(HELLO)).status, 200, "initialize");
  equal((await held.call("get_project", { name: "cl-held" })).error, false, "get_project is an error");
  equal((await held.call("set_env", { name: "cl-held", key: "COLOUR", value: "blue", environments: "preview" })).error, false, "set_env for previews is an error");
  for (const [tool, args] of [["set_env", { name: "cl-held", key: "COLOUR", value: "red", environments: "production" }], ["delete_project", { name: "cl-held" }], ["list_members", {}], ["list_tokens", {}], ["add_member", { login: "cl-mallory" }], ["create_token", { name: "more", project: "cl-held" }], ["pull_env", { name: "cl-held", environment: "production" }]]) {
    const answer = await held.call(tool, args);
    equal([answer.error, /forbidden|only a person|reaches/i.test(answer.text)], [true, true], `${tool} ${JSON.stringify(args)}, refused as out of its reach`);
  }
});
await step("a wrong call is answered in words an agent can act on, with its code", async () => {
  for (const [tool, args, wanted] of [["get_project", {}, "`name` is required"], ["get_project", { name: "nothing-here" }, "not_found"], ["create_project", { name: "cl-held", repo: "acme/cl-held" }, "conflict"], ["set_env", { name: "cl-held", key: "not a name", value: "x" }, "invalid_input"], ["format_disk", {}, /unknown|no tool/i]]) {
    const answer = await client.call(tool, args);
    equal(answer.error, true, `${tool} ${JSON.stringify(args)} is an error`);
    includes(answer.text, wanted, `${tool}'s answer`);
  }
  equal((await client.say({ jsonrpc: "2.0", id: 9, method: "no/such" })).json().error?.code, -32601, "an unknown method's code");
  equal((await client.say("{not json")).json().error?.code, -32700, "a message that is not JSON");
});
let l;
await step("a deploy a client asks for goes live, and asked for twice with one key it is one deployment", async () => {
  l = await server(octavia, { name: "l", address: "127.0.0.12" });
  const asked = { name: "cl-held", branch: "main", idempotency_key: "walk-client-one" };
  const [first, again] = [await client.call("deploy", asked), await client.call("deploy", asked)];
  equal([first.error, first.text === again.text], [again.error, true], "the second answer, word for word");
  const other = await client.call("deploy", { ...asked, branch: "other" });
  equal(other.error, true, "the same key for another branch is an error");
  await built("cl-held", { token: octavia.token });
  const host = await address("cl-held", { token: octavia.token });
  await until("it to answer", async () => (await l.visit(host)).status === 200);
  includes((await l.visit(host)).text, "put here by a client");
});
await step("an answer with others' words in it says after it that they are data; one with none says nothing more", async () => {
  for (const [tool, args, parts] of [["get_logs", { name: "cl-held" }, 2], ["list_deployments", { name: "cl-held" }, 2], ["list_members", {}, 1], ["whoami", {}, 1]]) {
    const answer = await client.call(tool, args);
    equal([answer.error, answer.parts.length], [false, parts], `${tool}: whether it is an error, and its parts`);
    answer.json();
    if (parts === 2) includes(answer.parts[1], /data/, `${tool}'s second part`);
  }
});

let ids = {};
/** A list of tokens in short, by whose each is. */
const named = (text) => JSON.parse(text).map((t) => `${t.name ?? t.client ?? "(weft login)"}: ${Object.keys(t).sort().join(", ")}`).sort().join("\n");
await step("the token list and the activity log name the client, quoted, apart from the person's own weft login", async () => {
  await letIn(octavia, "(weft login)");
  // Tokens are listed in the order of their ids, which are made up for each.
  const listed = (await octavia.weft("tokens list", { code: 0, short: sorted })).out;
  includes(listed, '"Walk client" (MCP client)');
  includes(listed, '"(weft login)" (MCP client)', "a client that calls itself what weft login is listed as");
  const all = (await octavia.weft("--json tokens list", { code: 0, short: named })).json();
  const own = all.filter((t) => !t.client && !t.name);
  equal([all.filter((t) => t.client === "Walk client").length, own.length], [1, 1], "the client's tokens, and the person's own");
  ids = { client: all.find((t) => t.client === "Walk client").id, own: own[0].id };
  lacks(listed, client.token, "the token list");
  const log = (await octavia.weft("activity", { code: 0, max: 1e6, short: (out) => [...new Set(out.split("\n").filter((l) => /Walk client|let an MCP|weft login/.test(l)).map((l) => l.replace(/^.*?(?=cl-octavia)/, "").trim()))].sort().join("\n") })).out;
  includes(log, 'through "Walk client"');
  includes(log, /let an MCP client calling itself "Walk client" act for them/);
  includes((await client.call("list_tokens", {}, { short: (text) => named(JSON.parse(text).result.content[0].text) })).text, "Walk client", "list_tokens over MCP");
});
await step("the Team page lists it by its name too, at 1280 and at 375, and revokes it alone", async () => {
  const page = await person();
  await signIn(page, "cl-octavia");
  await page.goto(`${CP}/team/?tab=tokens`);
  await settled(page);
  const row = page.getByRole("list", { name: "Tokens" }).getByRole("listitem").filter({ hasText: "“Walk client” (MCP client)" });
  equal(await row.count(), 1, "rows that name it");
  write(`(browser) its row says: ${(await row.innerText()).replace(/\s+/g, " ")}`);
  await shot(page, "clients-tokens-1280");
  await page.setViewportSize({ width: 375, height: 800 });
  await settled(page);
  equal(await sideways(page), 0, "pixels it scrolls sideways at 375");
  await shot(page, "clients-tokens-375");
  await page.setViewportSize({ width: 1280, height: 900 });
  await row.getByRole("button", { name: /^Revoke/ }).click();
  await page.getByRole("alertdialog").waitFor();
  await shot(page, "clients-revoking");
  await page.getByRole("alertdialog").getByRole("button", { name: "Cancel" }).click();
  await removing(page, "Revoke", ids.client);
  await page.getByText(`Revoked ${ids.client}`).waitFor();
  equal(page.met, [], "what went wrong in the browser");
  await page.context().close();
  const ended = await client.say(ping);
  equal(ended.status, 401, "the client's next message");
  includes(ended.headers["www-authenticate"], "invalid_token");
  await octavia.weft("whoami", { code: 0 });
  equal((await new Client(octavia.token, "cl-octavia's own token").say(ping)).status, 200, "their own token, over MCP");
}, { timeout: 90_000 });
await step("a client is revoked with weft tokens revoke as well, and one let in again works", async () => {
  client = await letIn(octavia, "Walk client");
  equal((await client.say(ping)).status, 200, "let in again");
  const id = (await octavia.weft("--json tokens list", { code: 0, short: named })).json().find((t) => t.client === "Walk client").id;
  await octavia.weft(["tokens", "revoke", id], { code: 0 });
  equal((await client.say(ping)).status, 401, "once revoked");
  includes((await octavia.weft(["tokens", "revoke", id], { code: 0 })).out, /nothing changed/i);
});
await step("someone taken off a team loses the client they let in", async () => {
  const guest = await newcomer("cl-guest");
  const theirs = await letIn(guest, "A guest's client");
  equal((await theirs.say(ping)).status, 200, "while they are a member");
  // Someone on a team of their own cannot be taken off it, so a member of the operator's is.
  await quietly(() => op().call("add_member", { login: "cl-hand" }));
  const hand = await newcomer("cl-hand");
  const held = await letIn(hand, "A hand's client");
  equal((await held.say(ping)).status, 200, "while on the operator's team");
  equal((await op().call("remove_member", { login: "cl-hand" })).error, false, "remove_member is an error");
  const said = await held.say(ping);
  check(said.status === 401 || said.status === 403, `a ping still answers ${said.status}`);
});
await step("a client that would send the code to another machine cannot register, nor ask with a redirect it never named", async () => {
  for (const uri of ["https://evil.example/callback", "http://10.0.0.1/callback", "javascript:alert(1)"]) equal((await register({ client_name: "Elsewhere", redirect_uris: [uri] })).status, 400, `registering ${uri}`);
  const { query } = await asking("Honest", { redirect_uri: "https://evil.example/" });
  const asked = await ask(`${CP}/oauth/authorize?${new URLSearchParams(query)}`, { short: titled });
  check(asked.status === 400 || (asked.status < 400 && !String(asked.headers.location).startsWith("https://evil.example")), `it answered ${asked.status} to ${asked.headers.location}`);
});

const KEYLESS = "/v1/mcp/keyless";
/** A message to the tools that need no key, from an address of its own: each is held to a rate by where it is. */
const anyone = (body, options = {}) => message(body, { at: KEYLESS, who: "anyone", from: "127.0.0.30", ...options });
const tool = (name, args, options) => anyone({ jsonrpc: "2.0", id: 3, method: "tools/call", params: { name, arguments: args } }, options);
await step("the tools that need no key are listed and answer; what they refuse is said in their own words", async () => {
  const listed = (await anyone({ jsonrpc: "2.0", id: 2, method: "tools/list" })).json().result.tools;
  equal(listed.map((t) => t.name).sort(), KEYLESS_TOOLS, "the tools");
  for (const t of listed) equal(t.annotations.readOnlyHint, true, `${t.name}, which only reads`);
  const good = (await tool("vercel_savings", { team_seats: 3, monthly_bandwidth_gb: 200 })).json();
  equal(Boolean(good.result.isError), false, "vercel_savings is an error");
  const bad = (await tool("vercel_savings", { team_seats: -1, monthly_bandwidth_gb: 200 })).json();
  equal(bad.result.isError, true, "a negative seat is an error");
  includes(bad.result.content[0].text, /`team_seats` must be.*\(invalid_input\)/s, "what it says of it");
  equal((await tool("list_projects", {})).status, 401, "a tool that needs signing in");
});
await step("no message larger than its route takes is read: over 80 KB with no key, over 512 KB with one, none at all from a stranger", async () => {
  const large = await tool("vercel_json_check", { vercel_json: JSON.stringify({ crons: [], x: "y".repeat(70_000) }) });
  equal([large.status, large.json().result.isError], [200, true], "a vercel.json of 70 KB, which the tool refuses");
  includes(large.json().result.content[0].text, /64 KB at most.*\(invalid_input\)/s, "what it says of it");
  equal((await begun("POST", KEYLESS, { length: 200_000, sent: 90_000 })).status, 413, "200 KB with no key, once 80 KB of it came");
  equal((await begun("POST", "/v1/mcp", { length: 3_000_000, sent: 1000 })).status, 401, "3 MB from a stranger to /v1/mcp");
  const mine = new Client(octavia.token, "cl-octavia's own token");
  equal((await begun("POST", "/v1/mcp", { token: mine.token, who: mine.who, length: 3_000_000, sent: 530_000 })).status, 413, "3 MB signed in, once 512 KB of it came");
  const long = await mine.call("set_env", { name: "cl-held", key: "LONG", value: "v".repeat(40_000), environments: "preview" });
  write(`a value of 40 KB: ${long.error ? long.text : "taken"}`);
});
await step("an address that asks too much of the tools with no key waits, told for how long, and everyone else goes on", async () => {
  const from = "127.0.0.31";
  let last;
  for (let i = 0; i < 900; i += 1) {
    last = await quietly(() => anyone(ping, { from }));
    if (last.status !== 200) break;
  }
  equal(last.status, 429, "a message past three hundred in a minute");
  check(Number(last.headers["retry-after"]) >= 1, "no Retry-After");
  includes(last.text, "300 a minute");
  // Its next is let through a fifth of a second later, so many are sent at once, each saying it comes from elsewhere.
  const forged = await quietly(() => Promise.all(Array.from({ length: 60 }, (_, i) => anyone(ping, { from, headers: { "x-forwarded-for": `203.0.113.${100 + i}` } }))));
  check(forged.filter((a) => a.status === 429).length > 20, `of sixty that say they come from elsewhere, ${forged.filter((a) => a.status === 200).length} were answered`);
  equal((await anyone(ping, { from: "127.0.0.32" })).status, 200, "another address");
  equal((await new Client(octavia.token, "cl-octavia's own token").say(ping, { from })).status, 200, "someone signed in, from the same address");
});

const hosted = ownControl(4785);
await step("a client that knows only mcp.weft.sh signs in at app.weft.sh, which it is led to, and works through mcp.weft.sh", async () => {
  const stop = await hosted.start("hosted-names", { WEFT_MCP_URL: NARROW, WEFT_OPEN_SIGN_UP: "1" });
  const server_ = await narrow(hosted.at);
  try {
    const there = { base: NARROW };
    const refused = await message(HELLO, there);
    equal(refused.status, 401, "with no token");
    const metadata = /resource_metadata="([^"]+)"/.exec(refused.headers["www-authenticate"])[1];
    equal(metadata, `${NARROW}/.well-known/oauth-protected-resource/v1/mcp`, "where it is told to read how");
    const resource = (await ask(metadata)).json();
    equal([resource.resource, resource.authorization_servers], [`${NARROW}/v1/mcp`, [hosted.at]], "the resource, and who lets it in");
    const how = (await ask(`${resource.authorization_servers[0]}/.well-known/oauth-authorization-server`)).json();
    equal(new URL(how.authorization_endpoint).origin, hosted.at, "where a person is sent");
    const mona = new Person("cl-mona");
    const mine = await letIn(mona, "Named one host", { control: hosted.at, resource: resource.resource });
    equal((await mine.say(HELLO, there)).status, 200, "initialize, through mcp.weft.sh");
    equal((await mine.tools(there)).length, tools.length, "tools");
    includes((await mine.call("whoami", {}, there)).text, "cl-mona");
    equal((await mine.call("create_project", { name: "cl-far", repo: "acme/cl-held" }, there)).error, false, "create_project is an error");
    equal((await anyone(ping, there)).status, 200, "the tools that need no key");
    for (const at of ["/", "/v1/projects", "/v1/me", "/v1/mcp/", "/v1/mcp/other", "/oauth/authorize", "/oauth/register", "/oauth/token", "/v1/agent/claim", "/api/tools/vps-size", "/healthz/x"]) {
      const kept = await ask(`${NARROW}${at}`, { headers: { authorization: `Bearer ${mine.token}` }, who: mine.who });
      equal([kept.status, kept.text], [404, "Weft's MCP server is at https://mcp.weft.sh/v1/mcp"], at);
    }
    for (const at of ["/healthz", "/.well-known/mcp.json", "/.well-known/oauth-authorization-server"]) equal((await ask(`${NARROW}${at}`)).status, 200, at);
  } finally {
    server_.close();
    server_.closeAllConnections();
    await stop();
  }
});
await close();
await l?.die();
done();
