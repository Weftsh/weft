#!/usr/bin/env node
// A cloud stand-in for the dashboard's browser tests and the flows in docs/e2e.md: the four calls Weft makes to
// Hetzner Cloud's API (create a server, list Weft's servers by label, delete one, and the price list, which has
// cx22 at €4.51 a month with tax in every location), each account's servers kept in memory under its token. A token that starts with `bad` is refused, as Hetzner refuses one it does not know, and
// a location Hetzner does not have is refused in its words. The servers it "makes" never boot, so they never call
// in: they stay provisioning. Never for production: point a control plane at it with
//   WEFT_HETZNER_API_URL=http://127.0.0.1:4702
// Usage: node tools/e2e/cloud.mjs [port]   (4702 by default; 0 picks one and prints it)

import http from "node:http";

const LOCATIONS = new Set(["fsn1", "nbg1", "hel1", "ash", "hil", "sin"]);

/** token → id → server */
const accounts = new Map();
let next = 1;

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};
const refuse = (res, status, code, message) => send(res, status, { error: { code, message } });

const readBody = (req) =>
  new Promise((resolve) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => resolve(body));
  });

/** As Hetzner shows a server: what Weft reads of it. */
const shown = (s) => ({
  id: s.id,
  name: s.name,
  status: "initializing",
  labels: s.labels,
  public_net: { ipv4: { ip: s.ip } },
  datacenter: { location: { name: s.location } },
});

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://stand-in");
  const token = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  if (!token || token.startsWith("bad")) return refuse(res, 401, "unauthorized", "unable to authenticate");
  if (!accounts.has(token)) accounts.set(token, new Map());
  const servers = accounts.get(token);

  if (req.method === "GET" && url.pathname === "/v1/pricing") {
    const prices = [...LOCATIONS].map((location) => ({
      location,
      price_monthly: { net: "3.7900000000", gross: "4.5101000000000000" },
    }));
    return send(res, 200, { pricing: { currency: "EUR", server_types: [{ name: "cx22", prices }] } });
  }
  if (req.method === "GET" && url.pathname === "/v1/servers") {
    const label = url.searchParams.get("label_selector") ?? "";
    const listed = [...servers.values()].filter((s) => !label || label in s.labels);
    return send(res, 200, { servers: listed.map(shown), meta: { pagination: { page: 1, per_page: 50 } } });
  }
  if (req.method === "POST" && url.pathname === "/v1/servers") {
    let body;
    try {
      body = JSON.parse(await readBody(req));
    } catch {
      return refuse(res, 400, "json_error", "invalid JSON");
    }
    if (!LOCATIONS.has(body.location)) return refuse(res, 422, "invalid_input", `location '${body.location}' not found`);
    const id = next++;
    const made = { id, name: String(body.name), labels: body.labels ?? {}, location: body.location, ip: `203.0.113.${id % 250}` };
    servers.set(id, made);
    return send(res, 201, { server: shown(made), action: { id, command: "create_server", status: "running" } });
  }
  const one = url.pathname.match(/^\/v1\/servers\/(\d+)$/);
  if (req.method === "DELETE" && one) {
    if (!servers.delete(Number(one[1]))) return refuse(res, 404, "not_found", "server not found");
    return send(res, 200, { action: { id: next++, command: "delete_server", status: "running" } });
  }
  return refuse(res, 404, "not_found", "not found");
});

server.listen(Number(process.argv[2] ?? 4702), "127.0.0.1", () => {
  console.log(`Hetzner stand-in on http://127.0.0.1:${server.address().port}`);
});
