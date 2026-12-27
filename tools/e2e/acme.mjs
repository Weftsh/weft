#!/usr/bin/env node
// A stand-in ACME authority (RFC 8555) for the flows in docs/e2e.md (decision 0101): a router pointed at it gets its
// certificates as from Let's Encrypt, signed by the e2e stack's throwaway authority, for names a public authority
// would not issue for (`*.weft.localhost`), each proved as Let's Encrypt proves it: an HTTP-01 answer fetched from the
// router (`http://<router>/.well-known/acme-challenge/<token>`, with the name as the host), or a DNS-01 value asked of
// the control plane's own name server (TXT at `_acme-challenge.<name>`). Every request's JWS is checked against the
// account's key (ES256 or RS256), and its nonce used once. Never for production: point a router at it with
//   WEFT_ACME_DIRECTORY=https://localhost:14000/directory WEFT_ACME_ROOT=/tmp/weft-e2e/ca/ca.pem
// A router of `dns:80` is, for each name, the address the name server gives it, as for Let's Encrypt; a custom domain,
// which that one does not know, is where its CNAME at the stand-in for its owner's DNS leads (tools/e2e/dns.mjs, :5354).
// Each order it takes, each check it makes and each certificate it issues is a line on its output.
// Usage: node tools/e2e/acme.mjs <port> <tls key.pem> <tls cert.pem> <ca.pem> <ca.key> <router host:port> <dns host:port>

import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import dns from "node:dns/promises";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import os from "node:os";
import path from "node:path";

const [port, keyFile, certFile, caFile, caKeyFile, router, nameServer] = process.argv.slice(2);
if (!nameServer) {
  console.error(
    "usage: node tools/e2e/acme.mjs <port> <tls key.pem> <tls cert.pem> <ca.pem> <ca.key> <router host:port> <dns host:port>",
  );
  process.exit(2);
}
const base = `https://localhost:${port}`;
const [routerHost, routerPort] = router.split(":");
const resolver = new dns.Resolver({ timeout: 2000, tries: 1 });
resolver.setServers([nameServer]);
const owners = new dns.Resolver({ timeout: 2000, tries: 1 });
owners.setServers(["127.0.0.1:5354"]);

const b64url = (buffer) => Buffer.from(buffer).toString("base64url");
const nonces = new Set();
const accounts = new Map(); // id -> { jwk, contact }
const orders = new Map(); // id -> order
const authzs = new Map(); // id -> authorization
const challenges = new Map(); // id -> { authz, challenge }
let next = 1;
const id = () => String(next++);

function nonce() {
  const value = b64url(crypto.randomBytes(16));
  nonces.add(value);
  return value;
}

/// RFC 7638: the account key's thumbprint, which every key authorization ends with.
function thumbprint(jwk) {
  const members =
    jwk.kty === "EC"
      ? { crv: jwk.crv, kty: jwk.kty, x: jwk.x, y: jwk.y }
      : { e: jwk.e, kty: jwk.kty, n: jwk.n };
  return b64url(crypto.createHash("sha256").update(JSON.stringify(members)).digest());
}

class Problem extends Error {
  constructor(status, type, detail) {
    super(detail);
    this.status = status;
    this.type = `urn:ietf:params:acme:error:${type}`;
  }
}

/// The request's JWS, checked: its nonce unused, its URL this one, its signature the account's (or, for a new
/// account, the key it carries). Returns the payload (null for POST-as-GET) and the account.
function verify(body, url) {
  let jws;
  try {
    jws = JSON.parse(body);
  } catch {
    throw new Problem(400, "malformed", "not a JWS");
  }
  const header = JSON.parse(Buffer.from(jws.protected ?? "", "base64url").toString("utf8"));
  if (!nonces.delete(header.nonce)) throw new Problem(400, "badNonce", "that nonce is not one of ours, or was used");
  if (header.url !== url) throw new Problem(401, "unauthorized", `signed for ${header.url}, sent to ${url}`);
  let account = null;
  let jwk = header.jwk;
  if (header.kid) {
    const accountId = header.kid.split("/").pop();
    account = accounts.get(accountId);
    if (!account) throw new Problem(400, "accountDoesNotExist", header.kid);
    account.id = accountId;
    jwk = account.jwk;
  }
  if (!jwk) throw new Problem(400, "malformed", "neither jwk nor kid");
  const key = crypto.createPublicKey({ key: jwk, format: "jwk" });
  const data = Buffer.from(`${jws.protected}.${jws.payload}`);
  const signature = Buffer.from(jws.signature, "base64url");
  const ok =
    header.alg === "ES256"
      ? crypto.verify("sha256", data, { key, dsaEncoding: "ieee-p1363" }, signature)
      : header.alg === "RS256" && crypto.verify("sha256", data, key, signature);
  if (!ok) throw new Problem(400, "badSignatureAlgorithm", "the signature does not check out");
  const payload = jws.payload === "" ? null : JSON.parse(Buffer.from(jws.payload, "base64url").toString("utf8"));
  return { payload, account, jwk };
}

const orderView = (order) => ({
  status: order.status,
  expires: new Date(Date.now() + 3600_000).toISOString(),
  identifiers: order.identifiers,
  authorizations: order.authzs.map((a) => `${base}/authz/${a}`),
  finalize: `${base}/finalize/${order.id}`,
  ...(order.certificate ? { certificate: `${base}/cert/${order.id}` } : {}),
});

const authzView = (authz) => ({
  status: authz.status,
  expires: new Date(Date.now() + 3600_000).toISOString(),
  identifier: authz.identifier,
  ...(authz.wildcard ? { wildcard: true } : {}),
  challenges: authz.challenges.map((c) => ({ type: c.type, url: `${base}/challenge/${c.id}`, token: c.token, status: c.status })),
});

/// Where a visitor to `name` is led: by the name server, or by the CNAME its owner made.
async function addressOf(name) {
  const known = (at) => resolver.resolve4(at).catch(() => []);
  const [address] = await known(name);
  if (address) return address;
  const [alias] = await owners.resolveCname(name).catch(() => []);
  return alias && (await known(alias))[0];
}

/// Fetches the router's HTTP-01 answer for `token`, as the authority does over port 80.
async function fetchAnswer(name, token) {
  const host = routerHost === "dns" ? await addressOf(name) : routerHost;
  if (!host) return null;
  return new Promise((resolve) => {
    const request = http.get(
      { host, port: routerPort, path: `/.well-known/acme-challenge/${token}`, headers: { host: name }, timeout: 5000 },
      (response) => {
        let text = "";
        response.on("data", (chunk) => (text += chunk));
        response.on("end", () => resolve(response.statusCode === 200 ? text.trim() : null));
      },
    );
    request.on("error", () => resolve(null));
    request.on("timeout", () => request.destroy());
  });
}

async function check(authz, challenge, jwk) {
  const keyAuthorization = `${challenge.token}.${thumbprint(jwk)}`;
  const name = authz.identifier.value;
  let found;
  if (challenge.type === "http-01") {
    found = (await fetchAnswer(name, challenge.token)) === keyAuthorization;
    console.log(`http-01 for ${name}: ${found ? "answered" : "not answered"} by the router`);
  } else {
    const expected = b64url(crypto.createHash("sha256").update(keyAuthorization).digest());
    const at = `_acme-challenge.${name}`;
    const values = await resolver.resolveTxt(at).then((records) => records.map((r) => r.join("")), () => []);
    found = values.includes(expected);
    console.log(`dns-01 for ${authz.wildcard ? "*." : ""}${name}: ${found ? "found" : "not found"} at ${at} (${values.length} value(s) there)`);
  }
  challenge.status = found ? "valid" : "invalid";
  authz.status = challenge.status;
  for (const order of orders.values()) {
    if (!order.authzs.includes(authz.id) || order.status !== "pending") continue;
    const all = order.authzs.map((a) => authzs.get(a).status);
    if (all.includes("invalid")) order.status = "invalid";
    else if (all.every((s) => s === "valid")) order.status = "ready";
  }
}

/// Signs `csr` (DER) with the e2e authority, with the names it asks for, for 90 days.
function sign(csr) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "weft-acme-"));
  try {
    const pem = `-----BEGIN CERTIFICATE REQUEST-----\n${csr.toString("base64").match(/.{1,64}/g).join("\n")}\n-----END CERTIFICATE REQUEST-----\n`;
    fs.writeFileSync(path.join(dir, "csr.pem"), pem);
    fs.writeFileSync(path.join(dir, "ext"), "basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n");
    execFileSync("openssl", [
      "x509", "-req", "-in", path.join(dir, "csr.pem"), "-CA", caFile, "-CAkey", caKeyFile, "-CAcreateserial",
      "-CAserial", path.join(dir, "serial"), "-days", "90", "-copy_extensions", "copy", "-extfile", path.join(dir, "ext"),
      "-out", path.join(dir, "cert.pem"),
    ], { stdio: ["ignore", "ignore", "pipe"] });
    return fs.readFileSync(path.join(dir, "cert.pem"), "utf8") + fs.readFileSync(caFile, "utf8");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

async function handle(method, route, body, url) {
  if (route === "/directory") {
    return [200, { newNonce: `${base}/new-nonce`, newAccount: `${base}/new-account`, newOrder: `${base}/new-order`,
      revokeCert: `${base}/revoke-cert`, keyChange: `${base}/key-change`, meta: { termsOfService: `${base}/terms` } }];
  }
  if (route === "/new-nonce") return [method === "HEAD" ? 200 : 204, null];
  if (method !== "POST") throw new Problem(405, "malformed", "only POST");
  const { payload, account, jwk } = verify(body, url);
  if (route === "/new-account") {
    const existing = [...accounts.entries()].find(([, a]) => thumbprint(a.jwk) === thumbprint(jwk));
    const accountId = existing ? existing[0] : id();
    if (!existing) accounts.set(accountId, { jwk, contact: payload?.contact ?? [] });
    console.log(`account ${accountId} ${existing ? "found" : "made"}`);
    return [existing ? 200 : 201, { status: "valid", contact: accounts.get(accountId).contact, orders: `${base}/orders/${accountId}` },
      { location: `${base}/account/${accountId}` }];
  }
  if (!account) throw new Problem(401, "unauthorized", "sign with the account's kid");
  const [, kind, which] = route.split("/");
  if (kind === "new-order") {
    const order = { id: id(), status: "pending", identifiers: payload.identifiers, authzs: [], account: account.id };
    for (const identifier of payload.identifiers) {
      const wildcard = identifier.value.startsWith("*.");
      const authz = { id: id(), status: "pending", identifier: { type: "dns", value: identifier.value.replace(/^\*\./, "") }, wildcard };
      authz.challenges = (wildcard ? ["dns-01"] : ["http-01", "dns-01"]).map((type) => {
        const challenge = { id: id(), type, token: b64url(crypto.randomBytes(24)), status: "pending" };
        challenges.set(challenge.id, { authz, challenge });
        return challenge;
      });
      authzs.set(authz.id, authz);
      order.authzs.push(authz.id);
    }
    orders.set(order.id, order);
    console.log(`order ${order.id} for ${payload.identifiers.map((i) => i.value).join(", ")}`);
    return [201, orderView(order), { location: `${base}/order/${order.id}` }];
  }
  if (kind === "authz" && authzs.has(which)) return [200, authzView(authzs.get(which))];
  if (kind === "challenge" && challenges.has(which)) {
    const { authz, challenge } = challenges.get(which);
    if (challenge.status === "pending" && payload !== null) await check(authz, challenge, account.jwk);
    return [200, { type: challenge.type, url: `${base}/challenge/${challenge.id}`, token: challenge.token, status: challenge.status }];
  }
  const order = orders.get(which);
  if (!order || order.account !== account.id) throw new Problem(404, "malformed", `no ${route}`);
  if (kind === "order") return [200, orderView(order)];
  if (kind === "finalize") {
    if (order.status !== "ready") throw new Problem(403, "orderNotReady", `the order is ${order.status}`);
    order.certificate = sign(Buffer.from(payload.csr, "base64url"));
    order.status = "valid";
    console.log(`issued ${order.identifiers.map((i) => i.value).join(", ")} (order ${order.id})`);
    return [200, orderView(order), { location: `${base}/order/${order.id}` }];
  }
  if (kind === "cert" && order.certificate) return [200, order.certificate, { "content-type": "application/pem-certificate-chain" }];
  throw new Problem(404, "malformed", `no ${route}`);
}

https
  .createServer({ key: fs.readFileSync(keyFile), cert: fs.readFileSync(certFile) }, (request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", async () => {
      const route = new URL(request.url, base).pathname;
      const headers = { "replay-nonce": nonce(), "cache-control": "no-store", link: `<${base}/directory>;rel="index"` };
      try {
        const [status, answer, extra = {}] = await handle(request.method, route, body, `${base}${route}`);
        const text = answer === null ? "" : typeof answer === "string" ? answer : JSON.stringify(answer);
        response.writeHead(status, { "content-type": "application/json", ...headers, ...extra });
        response.end(text);
      } catch (error) {
        const problem = error instanceof Problem ? error : new Problem(500, "serverInternal", String(error));
        console.log(`refused ${request.method} ${route}: ${problem.message}`);
        response.writeHead(problem.status, { "content-type": "application/problem+json", ...headers });
        response.end(JSON.stringify({ type: problem.type, detail: problem.message, status: problem.status }));
      }
    });
  })
  .listen(Number(port), "127.0.0.1", () => console.log(`ACME stand-in on ${base}/directory`));
