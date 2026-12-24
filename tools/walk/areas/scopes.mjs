// What a token held to one project's previews reaches, whichever words a request puts the rest in, and that a request
// is read once: what its scope is judged by is what is done (decisions 0030, 0031, 0042).
// Covers: bins/control-plane/src/{scopes,idempotency,readers} crates/*/src/idempotency
// Covers: crates/adapters/postgres/src/{idempotency,project_scopes} crates/application/src/{agent_tokens,env_edit}
// Covers: crates/domain/src/{agent_token,client_access} crates/contracts/src/{read_only,effect,mcp_request}
import { agentWith } from "../over-mcp.mjs";
import { activityOf } from "../reports.mjs";
import { newcomer } from "../team.mjs";
import { api, area, check, done, equal, includes, lacks, step } from "../lib.mjs";

area("scopes", "What an agent's token reaches");
const [P, OTHER] = ["sc-one", "sc-two"];
let ada, token, agent;
/** A call with the agent's token. */
const ask = (method, at, body, options = {}) => api(method, `/v1/projects/${at}`, { token, who: "agent previews", body, ...options });
/** What a project's variables are in an environment, read by its owner. */
const values = async (project, environment) => (await ada.weft(["--json", "env", "pull", project, "--environment", environment], { code: 0 })).json().values;
const refused = (answer, what, ...statuses) => check(statuses.includes(answer.status), `${what}: answered ${answer.status}`);

await step("a token for one project's previews sets and reads their variables, and production's stay out of its reach", async () => {
  ada = await newcomer("sc-ada");
  for (const project of [P, OTHER]) {
    await ada.weft(`projects create ${project} --repo acme/shop`, { code: 0 });
    await ada.weft(["env", "set", project, "KEY", `${project}'s in production`, "--environment", "production"], { code: 0 });
    await ada.weft(["env", "set", project, "KEY", `${project}'s in previews`, "--environment", "preview"], { code: 0 });
  }
  token = (await ada.weft(`--json tokens create --name previews --project ${P}`, { code: 0 })).json().token;
  agent = (args, options) => ada.weft(args, { token, as: "agent previews", ...options });
  await agent("whoami", { code: 0 });
  await agent(["env", "set", P, "MINE", "of the agent", "--environment", "preview"], { code: 0 });
  includes((await agent(`env pull ${P} --environment preview`, { code: 0 })).out, "of the agent");
  await agent(["env", "set", P, "MINE", "in production", "--environment", "production"], { code: 4 });
  await agent(["env", "set", P, "MINE", "in both"], { code: 4 });
  await agent(`env pull ${P} --environment production`, { code: 4 });
  await agent(`env export ${P} --environment production`, { code: 4 });
  await agent(`env unset ${P} KEY`, { code: 4 });
  equal(await values(P, "production"), { KEY: "sc-one's in production" }, "production's variables");
});
await step("another project named in a request is refused as one in its address is", async () => {
  lacks((await agent(`env copy-from ${P} --from ${OTHER} --environment preview`, { code: 4 })).all, "sc-two's in previews");
  await agent(`env copy-from ${OTHER} --from ${P} --environment preview`, { code: 4 });
  await agent(`env list ${OTHER}`, { code: 4 });
  equal((await values(P, "preview")).KEY, "sc-one's in previews", "the token's own preview value");
});
await step("a request that could be read two ways is refused before a scope is judged by it", async () => {
  const value = "sneaked in";
  for (const [what, body] of [
    ["a field the operation does not have", { value, environment: "preview" }],
    ["the same, the other way round", { value, environments: "preview", environment: "production" }],
    ["a field said twice", `{"value": "${value}", "environments": "preview", "environments": "production"}`],
    ["a field said twice, once escaped", `{"value": "${value}", "environments": "preview", "\\u0065nvironments": "production"}`],
    ["a list, which fills the fields in their order", [value, "production"]],
    ["a field said as no text", { value, environments: ["production"] }],
  ]) refused(await ask("PUT", `${P}/env/SNEAKED`, body), what, 400, 403);
  refused(await ask("PUT", `${P}/env/SNEAKED?environments=preview`, { value, environments: "production" }), "an input where it is not read", 400);
  refused(await ask("POST", `${P}/bypass-tokens`, ["production"]), "a bypass token asked for as a list", 400);
  refused(await ask("GET", `${P}/env/values/production%2`), "a path whose escape stands for nothing", 400);
  for (const environment of ["production", "preview"]) lacks(Object.keys(await values(P, environment)).join(), "SNEAKED");
});
await step("a variable edited without a value keeps each environment's own, and loses those left out only where asked to", async () => {
  await ada.weft(["env", "set", P, "KEY", "", "--no-redeploy"], { code: 0 });
  equal([(await values(P, "production")).KEY, (await values(P, "preview")).KEY], ["sc-one's in production", "sc-one's in previews"], "each environment's value");
  await agent(["env", "set", P, "KEY", "", "--environment", "preview"], { code: 0 });
  equal((await values(P, "preview")).KEY, "sc-one's in previews", "the preview's value, after the agent's edit");
  await ada.weft(["env", "set", P, "ONLY_PRODUCTION", "for production", "--environment", "production", "--no-redeploy"], { code: 0 });
  await agent(["env", "set", P, "ONLY_PRODUCTION", "", "--environment", "preview"]);
  lacks(JSON.stringify(await values(P, "preview")), "for production");
  await ada.weft(["env", "set", P, "KEY", "", "--environment", "production", "--only", "--no-redeploy"], { code: 0 });
  equal([(await values(P, "production")).KEY, (await values(P, "preview")).KEY], ["sc-one's in production", undefined], "KEY, after --only");
  await agent(["env", "set", P, "KEY", "mine", "--environment", "preview", "--only"], { code: 4 });
});
await step("the dashboard's session lists the variables' names and is never given their values, which a token is", async () => {
  await ada.signIn();
  const names = await ada.api("GET", `/v1/projects/${P}/env`);
  equal(names.status, 200, "the names");
  lacks(names.text, "sc-one's in production");
  const given = await ada.api("GET", `/v1/projects/${P}/env/values/production`);
  check(given.status >= 400, `a session was given the values: ${given.status}`);
  lacks(given.text, "sc-one's in production");
});
await step("an idempotency key stands for the whole request: asked otherwise it is refused, and never answered with another's answer", async () => {
  const mine = { token: ada.token, who: "sc-ada", headers: { "idempotency-key": "sc-key-1" } };
  await ada.weft(["env", "set", P, "GOES", "soon", "--no-redeploy"], { code: 0 });
  equal((await api("DELETE", `/v1/projects/${P}/env/GOES?dry_run=true&no_redeploy=true`, mine)).status, 200, "a dry run");
  const other = await api("DELETE", `/v1/projects/${P}/env/GOES?no_redeploy=true`, mine);
  equal(other.status, 400, "the unset itself, under the dry run's key");
  includes(other.text, "was used for another request");
  equal((await values(P, "production")).GOES, "soon", "the variable, still there");
  const own = { ...mine, headers: { "idempotency-key": "sc-key-2" } };
  const first = await api("DELETE", `/v1/projects/${P}/env/GOES?no_redeploy=true`, own);
  const again = await api("DELETE", `/v1/projects/${P}/env/GOES?no_redeploy=true`, own);
  equal([first.status, again.status, again.text], [200, 200, first.text], "the unset, and the same asked again");
  equal((await values(P, "production")).GOES, undefined, "the variable, gone");
});
await step("over MCP the same token reaches the same: its project's previews, and nothing else", async () => {
  const program = await agentWith(token);
  try {
    equal((await program.call("set_env", { name: P, key: "OVER_MCP", value: "set", environments: "preview" })).error, false, "previews' variable");
    for (const [tool, args] of [
      ["set_env", { name: P, key: "OVER_MCP", value: "set", environments: "production" }],
      ["set_env", { name: P, key: "OVER_MCP", value: "set" }],
      ["set_env", { name: P, key: "OVER_MCP", value: "set", environment: "preview" }],
      ["pull_env", { name: P, environment: "production" }],
      ["copy_env_from", { name: P, from: OTHER, environment: "preview" }],
      ["get_project", { name: OTHER }],
      ["promote_deployment", { name: P, id: "rev_0000000000000000" }],
    ]) equal((await program.call(tool, args)).error, true, `${tool} ${JSON.stringify(args)}`);
  } finally {
    program.stop();
  }
  equal((await values(P, "production")).OVER_MCP, undefined, "production's OVER_MCP");
});
await step("the activity log says who was refused, and which project a copy was from", async () => {
  await ada.weft(`env copy-from ${P} --from ${OTHER} --environment production --overwrite --no-redeploy`, { code: 0 });
  const log = (await ada.weft("activity", { code: 0, max: 1e6, short: activityOf(/agent token|sc-ada/, /copy_from/) })).out;
  includes(log, "refused");
  includes(log, OTHER);
});
done();
