// An agent's program speaking MCP to `weft mcp` on its own machine, what it calls and is answered written down.
import { spawn } from "node:child_process";
import { CP, SCRATCH, shownBody, W, write } from "./lib.mjs";

/** `weft mcp` as an agent's program runs it, spoken to a line of JSON at a time. */
export class Agent {
  constructor(token) {
    this.child = spawn(W, ["mcp"], { cwd: SCRATCH, env: { ...process.env, WEFT_API_URL: CP, WEFT_TOKEN: token, WEFT_CONFIG_DIR: `${SCRATCH}/no-config` } });
    this.waiting = new Map();
    this.next = 1;
    let rest = "";
    this.child.stdout.on("data", (d) => {
      const lines = (rest + d).split("\n");
      rest = lines.pop();
      for (const line of lines.filter(Boolean)) {
        const said = JSON.parse(line);
        this.waiting.get(said.id)?.(said);
      }
    });
  }
  ask(method, params) {
    const id = this.next++;
    return new Promise((yes, no) => {
      const timer = setTimeout(() => no(new Error(`${method}: no answer in 40 s`)), 40_000);
      this.waiting.set(id, (said) => (clearTimeout(timer), yes(said)));
      this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  }
  tell = (method) => this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method })}\n`);
  /** A tool called, what it answered written down. */
  async call(name, args = {}) {
    const said = await this.ask("tools/call", { name, arguments: args });
    // What it answered is the first part; a second says that others wrote some of it (decision 0213).
    const parts = said.result?.content?.map((c) => c.text) ?? [JSON.stringify(said.error)];
    const text = parts.join("\n");
    write(`mcp> ${name} ${JSON.stringify(args)}\nmcp< ${said.result?.isError ? "an error" : "answered"}\n${shownBody(text, 8000)}`);
    return { error: Boolean(said.result?.isError || said.error), text, parts, json: () => JSON.parse(parts[0]) };
  }
  stop = () => this.child.kill();
}
/** An agent signed in with `token`, past its hello. */
export async function agentWith(token) {
  const agent = new Agent(token);
  await agent.ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "walk", version: "1" } });
  agent.tell("notifications/initialized");
  return agent;
}
