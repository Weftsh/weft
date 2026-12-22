#!/usr/bin/env node
// A Cloudflare stand-in for the flows in docs/e2e.md: the four calls Weft makes to Cloudflare's API v4 when it
// publishes app names (decision 0050) and the values of DNS-01 challenges (decision 0101, TXT records holding one
// quoted value each): find a zone by name, list a zone's records (filtered by comment, type and name, in pages), make
// a record, remove one. It answers in Cloudflare's envelope, with its error codes. Every token
// sees the zones named in WEFT_E2E_CF_ZONES (comma-separated; `weft.localhost` by default); a token that starts
// with `bad-` is refused with 403, as Cloudflare refuses one it does not know. Each zone starts with a record of
// its owner's (`www`), which Weft must leave alone. GET /__records shows every record, one per line, for a
// person to read; it is not Cloudflare's. Never for production: point a control plane at it with
//   WEFT_CLOUDFLARE_TOKEN=stand-in WEFT_CLOUDFLARE_API_URL=http://127.0.0.1:4704/client/v4
// Usage: node tools/e2e/cloudflare.mjs [port]   (4704 by default; 0 picks one and prints it)

import http from "node:http";

const ZONES = (process.env.WEFT_E2E_CF_ZONES || "weft.localhost").split(",").map((name) => name.trim());
const zones = ZONES.map((name) => ({ id: `zone-${name.replaceAll(".", "-")}`, name }));
const records = zones.map((zone, n) => ({
  id: `owner-${n}`, zone: zone.id, type: "A", name: `www.${zone.name}`, content: "192.0.2.10", ttl: 300,
  proxied: true, comment: "the owner's own",
}));
let made = 0;

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};
const ok = (res, result, result_info) => send(res, 200, { success: true, errors: [], messages: [], result, result_info });
const fail = (res, status, code, message) =>
  send(res, status, { success: false, errors: [{ code, message }], messages: [], result: null });
const shown = ({ zone, ...record }) => record;

function body(req) {
  return new Promise((resolve) => {
    let text = "";
    req.on("data", (chunk) => (text += chunk));
    req.on("end", () => {
      try {
        resolve(JSON.parse(text));
      } catch {
        resolve({});
      }
    });
  });
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://stand-in");
  if (url.pathname === "/__records") {
    res.writeHead(200, { "content-type": "text/plain" });
    const line = (r) => `${r.type}\t${r.name}\t${r.content}\tttl=${r.ttl}\tproxied=${r.proxied}\t${r.comment}`;
    return res.end(records.map(line).join("\n") + "\n");
  }
  const token = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  if (!token || token.startsWith("bad-")) return fail(res, 403, 10000, "Authentication error");
  const q = url.searchParams;
  if (req.method === "GET" && url.pathname === "/client/v4/zones") {
    return ok(res, zones.filter((zone) => !q.get("name") || zone.name === q.get("name")));
  }
  const call = url.pathname.match(/^\/client\/v4\/zones\/([^/]+)\/dns_records(?:\/([^/]+))?$/);
  const zone = call && zones.find((z) => z.id === call[1]);
  if (!zone) return fail(res, 404, 7003, `Could not route to ${url.pathname}, perhaps your object identifier is invalid?`);
  const id = call[2];
  if (req.method === "GET" && !id) {
    const matching = records.filter(
      (r) =>
        r.zone === zone.id &&
        (!q.has("comment.startswith") || (r.comment ?? "").startsWith(q.get("comment.startswith"))) &&
        (!q.has("type") || r.type === q.get("type")) &&
        (!q.has("name.exact") || r.name === q.get("name.exact")),
    );
    const perPage = Math.max(5, Math.min(Number(q.get("per_page")) || 100, 5000));
    const page = Math.max(1, Number(q.get("page")) || 1);
    const listed = matching.slice((page - 1) * perPage, page * perPage).map(shown);
    const total_pages = Math.max(1, Math.ceil(matching.length / perPage));
    return ok(res, listed, { page, per_page: perPage, count: listed.length, total_count: matching.length, total_pages });
  }
  if (req.method === "POST" && !id) {
    const { type, name = "", content = "", ttl = 1, proxied = false, comment = "" } = await body(req);
    const fits =
      (type === "A" && /^\d+\.\d+\.\d+\.\d+$/.test(content)) ||
      (type === "AAAA" && content.includes(":")) ||
      (type === "TXT" && /^"[^"]{1,255}"$/.test(content));
    if (!fits || !(ttl === 1 || (ttl >= 60 && ttl <= 86400)) || !name.endsWith(`.${zone.name}`)) {
      return fail(res, 400, 9000, "DNS record is invalid");
    }
    if (records.some((r) => r.zone === zone.id && r.type === type && r.name === name && r.content === content)) {
      return fail(res, 400, 81058, "An identical record already exists.");
    }
    const record = { id: `rec-${++made}`, zone: zone.id, type, name, content, ttl, proxied, comment };
    records.push(record);
    return ok(res, shown(record));
  }
  if (req.method === "DELETE" && id) {
    const at = records.findIndex((r) => r.zone === zone.id && r.id === id);
    if (at < 0) return fail(res, 404, 81044, "Record does not exist.");
    records.splice(at, 1);
    return ok(res, { id });
  }
  return fail(res, 405, 10405, "Method not allowed");
});

server.listen(Number(process.argv[2] ?? 4704), "127.0.0.1", () => {
  console.log(`Cloudflare stand-in on http://127.0.0.1:${server.address().port}/client/v4 for ${ZONES.join(", ")}`);
});
