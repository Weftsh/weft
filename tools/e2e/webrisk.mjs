#!/usr/bin/env node
// A stand-in for Google's Web Risk API, for the flows in docs/e2e.md and the dashboard's browser tests (decision
// 0089): `GET /v1/uris:search?threatTypes=...&uri=...` answered in Web Risk's shape, `{}` for an address it lists for
// none of the threats asked, with any key in `x-goog-api-key` but one that starts `bad-` (refused 403, as Google
// refuses a key it does not know). Nothing is listed until a test lists it, as a listing would appear:
//   POST /_stand-in/listings  {"uri": "https://shop-<scope>.weft.localhost/", "threatTypes": ["SOCIAL_ENGINEERING"]}
// (an empty list takes the listing away), and GET /_stand-in/asked for every address asked about, in order. Never for
// production: point a control plane at it with
//   WEFT_WEB_RISK_API=http://127.0.0.1:4707 WEFT_WEB_RISK_KEY=e2e-web-risk
// Usage: node tools/e2e/webrisk.mjs [port]   (4707 by default; port 0 picks one and prints it)

import http from "node:http";

const THREATS = new Set(["MALWARE", "SOCIAL_ENGINEERING", "UNWANTED_SOFTWARE", "SOCIAL_ENGINEERING_EXTENDED_COVERAGE"]);
const listings = new Map();
const asked = [];

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};

const refusal = (res, status, message, kind) => send(res, status, { error: { code: status, message, status: kind } });

function search(req, res, url) {
  const key = req.headers["x-goog-api-key"] ?? "";
  if (!key || key.startsWith("bad-")) return refusal(res, 403, "API key not valid.", "PERMISSION_DENIED");
  const uri = url.searchParams.get("uri") ?? "";
  const wanted = url.searchParams.getAll("threatTypes");
  if (!uri || wanted.length === 0 || wanted.some((t) => !THREATS.has(t))) {
    return refusal(res, 400, "Request contains an invalid argument.", "INVALID_ARGUMENT");
  }
  asked.push(uri);
  const listed = (listings.get(uri) ?? []).filter((t) => wanted.includes(t));
  if (listed.length === 0) return send(res, 200, {});
  const expireTime = new Date(Date.now() + 5 * 60 * 1000).toISOString();
  return send(res, 200, { threat: { threatTypes: listed, expireTime } });
}

function list(req, res) {
  let text = "";
  req.on("data", (chunk) => (text += chunk));
  req.on("end", () => {
    let body;
    try {
      body = JSON.parse(text);
    } catch {
      return refusal(res, 400, "not JSON", "INVALID_ARGUMENT");
    }
    const threats = Array.isArray(body.threatTypes) ? body.threatTypes : [];
    if (typeof body.uri !== "string" || threats.some((t) => !THREATS.has(t))) {
      return refusal(res, 400, "give a uri and threatTypes Web Risk knows", "INVALID_ARGUMENT");
    }
    if (threats.length === 0) listings.delete(body.uri);
    else listings.set(body.uri, threats);
    return send(res, 200, { uri: body.uri, threatTypes: threats });
  });
}

const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://stand-in");
  if (req.method === "GET" && url.pathname === "/v1/uris:search") return search(req, res, url);
  if (req.method === "POST" && url.pathname === "/_stand-in/listings") return list(req, res);
  if (req.method === "GET" && url.pathname === "/_stand-in/asked") return send(res, 200, { asked });
  return refusal(res, 404, "Not found", "NOT_FOUND");
});

server.listen(Number(process.argv[2] ?? 4707), "127.0.0.1", () => {
  console.log(`Web Risk stand-in on http://127.0.0.1:${server.address().port}`);
});
