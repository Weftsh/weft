// An agent over MCP: `weft mcp` on its own machine, with a token held to one project's previews. A client that signs in
// over HTTP is the `clients` area's.
// Covers: bins/cli/src/{mcp,agents} crates/contracts/src/{mcp,mcp_request,mcp_words,agents,catalog_agents}
// Covers: crates/application/src/agent_tokens crates/domain/src/agent_token
import { area, built, check, done, equal, includes, lacks, repo, step, weft, write } from "../lib.mjs";
import { Agent } from "../over-mcp.mjs";
import { activityOf } from "../reports.mjs";

area("mcp", "An agent over weft mcp");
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
  includes((await weft("activity", { code: 0, short: activityOf(/agent token walk-claude/, /./) })).out, "walk-claude");
});

done();
