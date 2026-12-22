// An agent over MCP: `weft mcp` on its own machine with an agent token, and the control plane's /v1/mcp signed in by OAuth.
import crypto from "node:crypto";
import http from "node:http";
import { api, area, ask, built, check, CP, done, equal, includes, lacks, repo, step, weft, write } from "../lib.mjs";
import { close, person, github, shot, sideways, words } from "../browser.mjs";
import { Agent } from "../over-mcp.mjs";

area("mcp", "Agents over MCP");
let agent;
let token;
let tools = [];
await step("an agent's token held to one project's previews drives weft mcp: it says who it is and lists its tools", async () => {
  await repo("botany", { "server.js": 'require("node:http").createServer((q, r) => r.end(`botany v1 ${q.url}`)).listen(process.env.PORT);', "package.json": { name: "botany", scripts: { start: "node server.js" } } });
  await weft("projects create botany --repo acme/botany", { code: 0 });
  token = (await weft("--json tokens create --name walk-claude --project botany", { code: 0 })).json().token;
  agent = new Agent(token);
  const hello = await agent.ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "walk", version: "1" } });
  write(`mcp initialize: ${JSON.stringify(hello.result).slice(0, 700)}`);
  check(hello.result?.serverInfo?.name, "no serverInfo");
  agent.tell("notifications/initialized");
  tools = (await agent.ask("tools/list", {})).result.tools;
  write(`${tools.length} tools: ${tools.map((t) => t.name).sort().join(" ")}`);
  check(tools.every((t) => t.inputSchema?.type === "object" && t.description), "a tool without a schema or a description");
  includes((await agent.call("whoami")).text, "walk-claude");
});
let deployment;
await step("the agent deploys a branch; asked again with the same key it is the same deployment", async () => {
  const first = await agent.call("deploy", { name: "botany", branch: "fix/leaf", idempotency_key: "walk-one" });
  check(!first.error, first.text);
  const again = await agent.call("deploy", { name: "botany", branch: "fix/leaf", idempotency_key: "walk-one" });
  const id = (a) => (a.json().deployment ?? a.json()).id;
  equal(id(again), id(first), "the deployment the second call answered");
  deployment = id(first);
  const other = await agent.call("deploy", { name: "botany", branch: "another", idempotency_key: "walk-one" });
  check(other.error, "the same key with another branch was taken");
  await built("botany", { id: deployment, status: null });
  const list = await agent.call("list_deployments", { name: "botany" });
  check(list.json().length === 1, "more than one deployment");
});
await step("it may read its project's log and not deploy production, roll back, read another project or the team's settings", async () => {
  check(!(await agent.call("get_logs", { name: "botany" })).error, "get_logs refused");
  await weft("projects create not-its --repo acme/not-its", { code: 0 });
  for (const [tool, args] of [
    ["deploy", { name: "botany" }],
    ["rollback", { name: "botany" }],
    ["set_env", { name: "botany", key: "A", value: "b", environments: "production" }],
    ["list_env", { name: "not-its" }],
    ["get_project", { name: "not-its" }],
    ["list_members", {}],
    ["create_token", { name: "more" }],
    ["show_storage", {}],
    ["delete_project", { name: "botany" }],
  ]) {
    if (!tools.some((t) => t.name === tool)) {
      write(`(no tool named ${tool})`);
      continue;
    }
    const answer = await agent.call(tool, args);
    check(answer.error, `${tool} ${JSON.stringify(args)} was allowed`);
  }
  lacks((await agent.call("list_projects")).text, /"name": ?"(?!botany)/, "the projects it sees");
});
await step("a tool that is not there, an input it does not take, and a line that is not JSON-RPC are answered as errors", async () => {
  check((await agent.call("format_disk")).error, "an unknown tool");
  check((await agent.call("get_project", {})).error, "a missing input");
  const bad = await agent.ask("no/such", {});
  equal(bad.error?.code, -32601, "an unknown method's code");
  agent.stop();
});
await step("the team's log names the agent, not a person", async () => {
  includes((await weft("activity", { code: 0, short: (log) => `what walk-claude did\n${log.split("\n").filter((l) => /walk-claude/.test(l)).join("\n")}` })).out, "walk-claude");
});

const rpc = (body, { token: bearer = null, headers = {} } = {}) =>
  api("POST", "/v1/mcp", { token: bearer, who: bearer ? "an MCP client" : "nobody", body, headers: { accept: "application/json, text/event-stream", ...headers } });
const hello = { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "walk", version: "1" } } };
let metadata;
await step("an MCP client with no token is told where to sign in, by the metadata the spec has it read", async () => {
  const refused = await rpc(hello);
  equal(refused.status, 401, "initialize with no token");
  includes(refused.headers["www-authenticate"], "/.well-known/oauth-protected-resource/v1/mcp");
  equal((await ask(`${CP}/.well-known/oauth-protected-resource/v1/mcp`)).json().resource, `${CP}/v1/mcp`, "the resource");
  metadata = (await ask(`${CP}/.well-known/oauth-authorization-server`)).json();
  equal(metadata.code_challenge_methods_supported, ["S256"], "the challenges it takes");
});
const register = (body) => api("POST", "/oauth/register", { token: null, who: "an MCP client", body });
let person_token;
await step("a person allows it in their browser, and its code, once, is a token that acts as them", async () => {
  await weft("members add mc-octavia", { code: 0 });
  const registered = await register({ client_name: "Walk client", redirect_uris: ["http://127.0.0.1/callback"] });
  equal(registered.status, 201, "registering");
  const client = registered.json().client_id;
  let landed;
  const listener = http.createServer((q, r) => { landed = new URL(q.url, "http://127.0.0.1"); r.end("back at the program"); });
  await new Promise((yes) => listener.listen(0, "127.0.0.1", yes));
  const back = `http://127.0.0.1:${listener.address().port}/callback`;
  const verifier = crypto.randomBytes(32).toString("base64url");
  const query = { response_type: "code", client_id: client, redirect_uri: back, code_challenge: crypto.createHash("sha256").update(verifier).digest("base64url"), code_challenge_method: "S256", state: "walk-state", resource: `${CP}/v1/mcp` };
  try {
    const page = await person();
    await page.goto(`${CP}/oauth/authorize?${new URLSearchParams(query)}`);
    await github(page, "mc-octavia");
    await page.getByRole("button", { name: /Allow/ }).waitFor();
    includes(await words(page), "Walk client", "the consent page");
    write(`the consent page says: ${(await words(page)).slice(0, 700)}`);
    await shot(page, "mcp-consent");
    await page.setViewportSize({ width: 375, height: 800 });
    equal(await sideways(page), 0, "pixels the page scrolls sideways at 375");
    await shot(page, "mcp-consent-phone");
    await page.getByRole("button", { name: /Allow/ }).click();
    await page.waitForURL(/\/callback/);
    equal(page.met, [], "errors in the browser");
    await page.context().close();
  } finally {
    listener.close();
  }
  equal(landed.searchParams.get("state"), "walk-state", "the state it was sent back with");
  const exchange = (fields) => ask(`${CP}/oauth/token`, { method: "POST", who: "an MCP client", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams({ grant_type: "authorization_code", client_id: client, redirect_uri: back, code: landed.searchParams.get("code"), code_verifier: verifier, ...fields }).toString() });
  const wrong = await exchange({ code_verifier: crypto.randomBytes(32).toString("base64url") });
  equal(wrong.status, 400, "another program's verifier");
  const given = await exchange({});
  write(`exchange: ${given.status} ${wrong.status === 400 && given.status !== 200 ? given.text : `${given.json().token_type} for ${given.json().expires_in > 7_700_000 ? "90 days" : given.json().expires_in}`}`);
  equal(given.status, 200, `the exchange (${given.text.slice(0, 200)})`);
  person_token = given.json().access_token;
  const twice = await exchange({});
  equal([twice.status, twice.json().error], [400, "invalid_grant"], "the same code again");
});
await step("signed in, the client initialises, lists the tools and calls them; another site's page cannot", async () => {
  check(person_token, "no token from the step before");
  const said = await rpc(hello, { token: person_token });
  equal(said.status, 200, "initialize");
  equal((await rpc({ jsonrpc: "2.0", method: "notifications/initialized" }, { token: person_token })).status, 202, "a notification");
  const listed = await quiet_list();
  equal(listed.map((t) => t.name).sort(), tools.map((t) => t.name).sort(), "the tools over HTTP and over stdio");
  includes((await rpc({ jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "whoami", arguments: {} } }, { token: person_token })).text, "mc-octavia");
  equal((await rpc(hello, { token: person_token, headers: { origin: "https://evil.example" } })).status, 403, "from another site's page");
  await api("GET", "/v1/mcp", { token: person_token, who: "an MCP client" });
});
async function quiet_list() {
  const answer = await api("POST", "/v1/mcp", { token: person_token, who: "an MCP client", body: { jsonrpc: "2.0", id: 2, method: "tools/list" }, headers: { accept: "application/json, text/event-stream" } });
  return answer.json().result.tools;
}
await step("a client that would send the code to another machine cannot register, nor ask with a redirect it never named", async () => {
  for (const uri of ["https://evil.example/callback", "http://10.0.0.1/callback", "javascript:alert(1)"]) {
    equal((await register({ client_name: "Elsewhere", redirect_uris: [uri] })).status, 400, `registering ${uri}`);
  }
  const client = (await register({ client_name: "Honest", redirect_uris: ["http://127.0.0.1/callback"] })).json().client_id;
  const asked = await ask(`${CP}/oauth/authorize?${new URLSearchParams({ response_type: "code", client_id: client, redirect_uri: "https://evil.example/", code_challenge: "x".repeat(43), code_challenge_method: "S256", state: "s" })}`);
  check(asked.status === 400 || (asked.status < 400 && !String(asked.headers.location).startsWith("https://evil.example")), `it answered ${asked.status} to ${asked.headers.location}`);
});
await step("a person taken off the team loses the client they allowed", async () => {
  await weft("members remove mc-octavia", { code: 0 });
  const said = await rpc({ jsonrpc: "2.0", id: 9, method: "ping" }, { token: person_token });
  check(said.status === 401 || said.status === 403, `a ping still answers ${said.status}`);
  lacks((await weft("members list", { code: 0 })).out, "mc-octavia");
});
await close();
done();
