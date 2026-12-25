// Weft's GitHub App, as the GitHub stand-in (github.mjs) plays it for the dashboard's browser tests and the flows
// in docs/e2e.md (decision 0045): an install page, the App's own calls (signed JWTs, checked against its key when
// WEFT_GITHUB_APP_KEY names it), tokens for an installation's repositories with the permissions asked for (those
// that write pull requests are taken by github-prs.mjs, decision 0092), and git over HTTP from
// WEFT_E2E_GIT_ROOT, where a repository an installation marks private is read only with a token that covers it.
// Its settings, all optional: WEFT_GITHUB_APP_ID (1), WEFT_GITHUB_APP_KEY, WEFT_E2E_SETUP_URL (where the install
// page sends the browser), WEFT_E2E_ADMINS (`login:org,…`, who GitHub says is an admin of which organisation),
// WEFT_E2E_APP_EVENTS (push,pull_request: the events the App is subscribed to).

import { execFileSync, spawn } from "node:child_process";
import { createPublicKey, randomBytes, verify } from "node:crypto";
import { readFileSync } from "node:fs";

const APP_ID = process.env.WEFT_GITHUB_APP_ID ?? "1";
const KEY = process.env.WEFT_GITHUB_APP_KEY ? createPublicKey(readFileSync(process.env.WEFT_GITHUB_APP_KEY)) : null;
const SETUP_URL = process.env.WEFT_E2E_SETUP_URL ?? "http://127.0.0.1:4700/v1/github/installed";
const EVENTS = (process.env.WEFT_E2E_APP_EVENTS ?? "push,pull_request").split(",").filter(Boolean);
const GIT_ROOT = process.env.WEFT_E2E_GIT_ROOT ?? null;
const NAME = /^[A-Za-z0-9](?:[A-Za-z0-9._-]{0,99})$/;

/** Who is an admin of which organisations, by lowercased login. */
const admins = new Map();
for (const pair of (process.env.WEFT_E2E_ADMINS ?? "").split(",").filter(Boolean)) {
  const [login, org] = pair.split(":").map((s) => s.toLowerCase());
  admins.set(login, [...(admins.get(login) ?? []), org]);
}

/** Installation id → { account, type, repositories: [{ full_name, private, default_branch }] }. */
const installations = new Map();
/** Installation token → { installation, names: lowercased full names it covers, permissions: as asked }. */
const tokens = new Map();
/** Counted from when it started: a database that outlives it holds the installations it numbered before. */
let next = Date.now();

const escape = (text) => String(text).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const send = (res, status, body, type = "application/json") => {
  res.writeHead(status, { "content-type": type });
  res.end(typeof body === "string" ? body : JSON.stringify(body));
};

/** The organisations GitHub says `login` is an admin of, as `/user/memberships/orgs` answers. */
export const membershipsOf = (login) =>
  (admins.get(login.toLowerCase()) ?? []).map((org) => ({ state: "active", role: "admin", organization: { login: org } }));

const installPage = (slug) => `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width"><title>Install ${escape(slug)} (stand-in)</title></head>
<body><main><h1>Install ${escape(slug)}</h1><p>A stand-in for tests: name the account and its repositories.</p>
<form method="get" action="/apps/${escape(slug)}/installations/create">
<label for="account">Account</label> <input id="account" name="account" required>
<label for="repositories">Private repositories, by name, separated by spaces</label>
<input id="repositories" name="repositories" required>
<button type="submit">Install</button></form></main></body></html>`;

/** Installs the App on `account` (again: its repositories are replaced) and sends the browser to the Setup URL. */
function install(res, q) {
  const account = (q.get("account") ?? "").toLowerCase();
  const names = (q.get("repositories") ?? "").split(/\s+/).filter((n) => NAME.test(n));
  if (!NAME.test(account) || names.length === 0) return send(res, 400, { message: "name an account and repositories" });
  const known = [...installations].find(([, i]) => i.account === account);
  const id = known ? known[0] : next++;
  // An account someone is an admin of is an organisation; any other is a person's own.
  const isOrganisation = [...admins.values()].some((orgs) => orgs.includes(account));
  const type = isOrganisation ? "Organization" : "User";
  const repositories = names.map((n) => ({ full_name: `${account}/${n}`, private: true, default_branch: defaultBranch(account, n) }));
  installations.set(id, { account, type, repositories });
  const to = new URL(SETUP_URL);
  to.searchParams.set("installation_id", String(id));
  to.searchParams.set("setup_action", known ? "update" : "install");
  res.writeHead(302, { location: to.toString() });
  res.end();
}

/** The branch a repository in WEFT_E2E_GIT_ROOT checks out (its HEAD), as GitHub names the default; `main` without one. */
function defaultBranch(account, name) {
  if (!GIT_ROOT) return "main";
  try {
    const args = ["--git-dir", `${GIT_ROOT}/${account}/${name}.git`, "symbolic-ref", "--short", "HEAD"];
    return execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim() || "main";
  } catch {
    return "main";
  }
}

/** Whether a request carries a JWT the App signed, unexpired, naming its id. */
function signedByTheApp(req) {
  const jwt = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  const [head, body, signature] = jwt.split(".");
  if (!head || !body || !signature) return false;
  const claims = JSON.parse(Buffer.from(body, "base64url").toString() || "{}");
  if (String(claims.iss) !== APP_ID || !(claims.exp > Date.now() / 1000)) return false;
  return !KEY || verify("RSA-SHA256", Buffer.from(`${head}.${body}`), KEY, Buffer.from(signature, "base64url"));
}

const readBody = (req) =>
  new Promise((resolve) => {
    const chunks = [];
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => resolve(Buffer.concat(chunks)));
  });

/** `POST /app/installations/{id}/access_tokens`: a token for the named repositories of the installation. */
async function issue(req, res, id) {
  const installation = installations.get(id);
  if (!installation) return send(res, 404, { message: "Not Found" });
  const asked = JSON.parse((await readBody(req)).toString() || "{}");
  const covered = (name) => installation.repositories.find((r) => r.full_name === `${installation.account}/${name}`.toLowerCase());
  const repositories = (asked.repositories ?? installation.repositories.map((r) => r.full_name.split("/")[1])).map(covered);
  if (repositories.some((r) => !r)) return send(res, 422, { message: "There is at least one repository that does not exist or is not accessible to the parent installation." });
  const token = `ghs_${randomBytes(18).toString("hex")}`;
  tokens.set(token, { installation: id, names: repositories.map((r) => r.full_name), permissions: asked.permissions ?? {} });
  const expires_at = new Date(Date.now() + 3_600_000).toISOString().replace(/\.\d+Z$/, "Z");
  return send(res, 201, { token, expires_at, permissions: asked.permissions ?? {}, repositories });
}

/** The installation token a request carries, if the stand-in issued it. */
const tokenOf = (req) => tokens.get((req.headers.authorization ?? "").replace(/^(Bearer|token) /, ""));
export const installationToken = tokenOf;

/** Answers the App's requests; false for anything else. */
export async function app(req, res, url) {
  const q = url.searchParams;
  const path = url.pathname;
  let m;
  if (req.method === "GET" && (m = path.match(/^\/apps\/([^/]+)\/installations\/new$/))) {
    return send(res, 200, installPage(decodeURIComponent(m[1])), "text/html; charset=utf-8"), true;
  }
  if (req.method === "GET" && /^\/apps\/[^/]+\/installations\/create$/.test(path)) return install(res, q), true;
  // Uninstalled by its owner, and the delivery that says so is lost: `POST /_uninstall?account=acme`.
  if (path === "/_uninstall" && req.method === "POST") {
    for (const [id, i] of installations) if (i.account === (q.get("account") ?? "").toLowerCase()) installations.delete(id);
    return send(res, 200, {}), true;
  }
  if (path === "/app" && req.method === "GET") {
    if (!signedByTheApp(req)) return send(res, 401, { message: "A JSON web token could not be decoded" }), true;
    return send(res, 200, { id: Number(APP_ID), events: EVENTS }), true;
  }
  if ((m = path.match(/^\/app\/installations\/(\d+)(\/access_tokens)?$/))) {
    if (!signedByTheApp(req)) return send(res, 401, { message: "A JSON web token could not be decoded" }), true;
    const id = Number(m[1]);
    if (m[2] && req.method === "POST") return await issue(req, res, id), true;
    const installation = installations.get(id);
    if (!installation) return send(res, 404, { message: "Not Found" }), true;
    return send(res, 200, { id, account: { login: installation.account, type: installation.type } }), true;
  }
  if (path === "/installation/repositories" && req.method === "GET") {
    const held = tokenOf(req);
    if (!held) return send(res, 401, { message: "Bad credentials" }), true;
    const all = installations.get(held.installation)?.repositories ?? [];
    const [size, page] = [Number(q.get("per_page") ?? 30), Number(q.get("page") ?? 1)];
    return send(res, 200, { total_count: all.length, repositories: all.slice((page - 1) * size, page * size) }), true;
  }
  if (path === "/installation/token" && req.method === "DELETE") {
    const token = (req.headers.authorization ?? "").replace(/^(Bearer|token) /, "");
    tokens.delete(token);
    return res.writeHead(204).end(), true;
  }
  if (GIT_ROOT && (m = path.match(/^\/([^/]+)\/([^/]+)\.git(\/.*)$/))) return git(req, res, url, m), true;
  return false;
}

/** Whether a git request may read `full`: a public repository, or a private one with a token covering it. */
function mayRead(req, full) {
  const isPrivate = [...installations.values()].some((i) => i.repositories.some((r) => r.full_name === full && r.private));
  if (!isPrivate) return true;
  const basic = (req.headers.authorization ?? "").replace(/^Basic /, "");
  const [user, token] = Buffer.from(basic, "base64").toString().split(":");
  const held = tokens.get(token);
  // A token that writes pull requests (decision 0092) reads no code: only one asked for contents does.
  return user === "x-access-token" && Boolean(held?.permissions?.contents) && held.names.includes(full);
}

/** `git http-backend` over WEFT_E2E_GIT_ROOT, as GitHub serves a repository. */
async function git(req, res, url, [, owner, name, rest]) {
  const full = `${owner}/${name}`.toLowerCase();
  // GitHub answers a private repository it will not show as if it were not there.
  if (!NAME.test(owner) || !NAME.test(name) || !mayRead(req, full)) return send(res, 404, { message: "Not Found" });
  const body = await readBody(req);
  const child = spawn("git", ["http-backend"], {
    env: {
      ...process.env,
      GIT_PROJECT_ROOT: GIT_ROOT,
      GIT_HTTP_EXPORT_ALL: "1",
      GIT_CONFIG_COUNT: "1",
      GIT_CONFIG_KEY_0: "uploadpack.allowReachableSHA1InWant",
      GIT_CONFIG_VALUE_0: "true",
      REQUEST_METHOD: req.method,
      PATH_INFO: `/${owner}/${name}.git${rest}`,
      QUERY_STRING: url.search.slice(1),
      CONTENT_TYPE: req.headers["content-type"] ?? "",
      CONTENT_LENGTH: String(body.length),
      HTTP_GIT_PROTOCOL: req.headers["git-protocol"] ?? "",
      REMOTE_ADDR: "127.0.0.1",
    },
  });
  // A git that ended before it read the body, as it may on a busy machine, answers for itself: the write it left
  // unread is not this stand-in's end.
  child.stdin.on("error", () => {});
  child.stdin.end(body);
  const out = [];
  child.stdout.on("data", (chunk) => out.push(chunk));
  child.on("close", () => {
    const all = Buffer.concat(out);
    const split = all.indexOf("\r\n\r\n") >= 0 ? [all.indexOf("\r\n\r\n"), 4] : [all.indexOf("\n\n"), 2];
    const headers = {};
    let status = 200;
    for (const line of all.subarray(0, split[0]).toString().split(/\r?\n/)) {
      const [key, ...value] = line.split(":");
      if (key.toLowerCase() === "status") status = Number.parseInt(value.join(":"), 10);
      else if (key) headers[key] = value.join(":").trim();
    }
    res.writeHead(status, headers);
    res.end(all.subarray(split[0] + split[1]));
  });
}
