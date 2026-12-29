// A program that speaks MCP to the control plane itself (/v1/mcp), as Claude Code or Cursor does: it registers, sends a
// person's browser to be let in, trades the code it is given back for a token, and calls the tools with it.
import crypto from "node:crypto";
import { api, ask, CP, equal, makes, titled, write } from "./lib.mjs";

const BACK = "http://127.0.0.1:13123/callback";
export const HELLO = { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "walk", version: "1" } } };

/** A message to /v1/mcp, or `at`: with `token`, or as nobody. */
export const message = (body, { token = null, who = token ? "an MCP client" : "nobody", at = "/v1/mcp", headers = {}, ...rest } = {}) =>
  api("POST", at, { token, who, body, headers: { accept: "application/json, text/event-stream", ...headers }, ...rest });
/** What a client says of itself, to be known by. */
export const register = (body, base = CP) => api("POST", "/oauth/register", { token: null, who: "an MCP client", body, base });

export class Client {
  constructor(token, who) {
    Object.assign(this, { token, who, next: 2 });
  }
  say = (body, options = {}) => message(body, { token: this.token, who: this.who, ...options });
  /** A tool called: its answer as an agent is handed it, in parts, and the first of them read. */
  async call(name, args = {}, options = {}) {
    if (name === "create_project") makes(args.name, this.token, options.base);
    const answer = await this.say({ jsonrpc: "2.0", id: this.next++, method: "tools/call", params: { name, arguments: args } }, options);
    if (answer.status !== 200) return { status: answer.status, error: true, parts: [], text: answer.text };
    const said = answer.json();
    const parts = said.result?.content?.map((c) => c.text) ?? [JSON.stringify(said.error)];
    return { status: 200, error: Boolean(said.result?.isError || said.error), parts, text: parts[0], json: () => JSON.parse(parts[0]) };
  }
  tools = async (options = {}) => (await this.say({ jsonrpc: "2.0", id: this.next++, method: "tools/list" }, { ...options, short: (text) => `${JSON.parse(text).result.tools.length} tools` })).json().result.tools;
}
/** What a client sends a browser to /oauth/authorize with, and the verifier it keeps. */
export async function asking(name, { control = CP, home, ...more } = {}) {
  const registered = await register({ client_name: name, redirect_uris: [home ?? "http://127.0.0.1/callback"] }, control);
  equal(registered.status, 201, "registering");
  const verifier = crypto.randomBytes(32).toString("base64url");
  const query = { response_type: "code", client_id: registered.json().client_id, redirect_uri: home ?? BACK, code_challenge: crypto.createHash("sha256").update(verifier).digest("base64url"), code_challenge_method: "S256", state: "walk-state", resource: `${control}/v1/mcp`, ...more };
  return { query, verifier, control, page: `${control}/oauth/authorize?${new URLSearchParams(query)}` };
}
/** The code a client was sent back with, traded for a token; `fields` in place of its own. */
export const exchange = ({ query, verifier, control }, code, fields = {}) =>
  ask(`${control}/oauth/token`, {
    method: "POST", who: "an MCP client", headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ grant_type: "authorization_code", client_id: query.client_id, redirect_uri: query.redirect_uri, resource: query.resource, code, code_verifier: verifier, ...fields }).toString(),
  });
/**
 * A client calling itself `name` that `person` let in, from their browser with no window; how it was answered beside.
 * `access` is what they let it do, `projects` the ids they tick, `home` a page on the web that its code goes to.
 */
export async function letIn(person, name, { decision = "allow", access = "full", projects = [], ...more } = {}) {
  const asked = await asking(name, more);
  await person.through(asked.page, { short: titled });
  const pressed = await person.open(`${asked.control}/oauth/authorize`, { method: "POST", follow: false, body: new URLSearchParams([...Object.entries({ ...asked.query, decision, access }), ...projects.map((id) => ["project", id])]).toString(), headers: { "content-type": "application/x-www-form-urlencoded" } });
  // To let one do everything they can, GitHub says who pressed it first (decision 0161).
  const back = new URL((decision === "allow" && access === "full" ? await person.confirms(pressed) : pressed.headers.location) ?? "about:blank");
  write(`${person.login}'s browser is sent back to ${back.origin}${back.pathname} with ${[...back.searchParams.keys()].join(", ")}`);
  if (back.protocol !== "about:") equal(back.searchParams.get("iss"), asked.control, "who the client is told answered it");
  if (!back.searchParams.has("code")) return { back };
  const given = await exchange(asked, back.searchParams.get("code"));
  equal(given.status, 200, `the exchange (${given.text.slice(0, 200)})`);
  const { access_token, ...rest } = given.json();
  return Object.assign(new Client(access_token, `${name}, let in by ${person.login}`), { given: rest, back });
}
