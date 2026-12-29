// The hosted control plane is reached at two names, app.weft.sh and mcp.weft.sh, the second for MCP alone. Caddy, in
// front of both, is not on this machine: what its file says of mcp.weft.sh is done here by a few lines of our own.
import fs from "node:fs";
import http from "node:http";
import { TREE, write } from "./lib.mjs";

export const NARROW = "http://localhost:4786";
/** Listens at `NARROW`, and passes on to the control plane at `hosted` what mcp.weft.sh does. */
export function narrow(hosted) {
  const site = /^https:\/\/mcp\.weft\.sh \{[\s\S]*?^\}/m.exec(fs.readFileSync(`${TREE}/.github/deploy/Caddyfile`, "utf8"))[0];
  const passes = /@mcp path (.+)/.exec(site)[1].split(" ");
  const [, words, status] = /handle \{\s*respond "([^"]*)" (\d+)/.exec(site);
  write(`mcp.weft.sh passes on ${passes.join(", ")}, and answers the rest ${status}: ${words}`);
  const taken = (at) => passes.some((p) => (p.endsWith("*") ? at.startsWith(p.slice(0, -1)) : at === p));
  const server = http.createServer((q, r) => {
    if (!taken(new URL(q.url, NARROW).pathname)) return r.writeHead(Number(status)).end(words);
    const on = http.request(`${hosted}${q.url}`, { method: q.method, headers: { ...q.headers, "x-forwarded-for": q.socket.remoteAddress } }, (back) => (r.writeHead(back.statusCode, back.headers), back.pipe(r)));
    on.on("error", () => r.destroy());
    return q.pipe(on);
  });
  return new Promise((yes) => server.listen(4786, "127.0.0.1", () => yes(server)));
}
