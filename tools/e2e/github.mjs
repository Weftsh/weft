#!/usr/bin/env node
// A GitHub stand-in for the dashboard's browser tests and the flows in docs/e2e.md: GitHub's OAuth web flow and
// the API calls signing in makes (`/user`, `/user/orgs`, `/user/teams`, `/user/memberships/orgs`), and Weft's
// GitHub App with git over HTTP (github-app.mjs, which says how to set it up), and pull requests' comments
// (github-prs.mjs). Its sign-in page takes whatever login is typed; a login that ends in `-new` is an account made an hour
// ago, every other one was made in 2011 (for WEFT_SIGN_UP_MIN_ACCOUNT_DAYS, decision 0088). A code asked for with a PKCE
// challenge works only with its verifier, and `prompt=select_account` has the page say "Choose an account". Never for production: point
// a control plane at it with
//   WEFT_GITHUB_URL=http://127.0.0.1:4701 WEFT_GITHUB_API_URL=http://127.0.0.1:4701
//   WEFT_GITHUB_CLIENT_ID=stand-in WEFT_GITHUB_CLIENT_SECRET=stand-in
// Usage: node tools/e2e/github.mjs [port]   (4701 by default; 0 picks one and prints it)

import { createHash } from "node:crypto";
import http from "node:http";

import { app, membershipsOf } from "./github-app.mjs";
import { pullRequests } from "./github-prs.mjs";

const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;

/** When GitHub says the account was made: an hour ago for a login that ends in `-new`. */
const madeAt = (login) =>
  login.toLowerCase().endsWith("-new") ? new Date(Date.now() - 3_600_000).toISOString() : "2011-01-25T18:44:36Z";

const escape = (text) =>
  String(text).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** A stable number for a login, as GitHub gives each account one. */
const idOf = (login) =>
  [...login.toLowerCase()].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 2_000_000_000, 7);

const page = (state, redirect, challenge, picker) => `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width"><title>Sign in to GitHub (stand-in)</title></head>
<body><main><h1>${picker ? "Choose an account" : "Sign in to GitHub"}</h1><p>A stand-in for tests: any login is accepted.</p>
<form method="get" action="/login/oauth/approve">
<label for="login">GitHub login</label> <input id="login" name="login" autocomplete="username" required>
<input type="hidden" name="state" value="${escape(state)}">
<input type="hidden" name="redirect_uri" value="${escape(redirect)}">
<input type="hidden" name="code_challenge" value="${escape(challenge)}">
<button type="submit">Sign in</button></form></main></body></html>`;

const send = (res, status, body, type = "application/json") => {
  res.writeHead(status, { "content-type": type });
  res.end(typeof body === "string" ? body : JSON.stringify(body));
};

/** The login a token the stand-in issued belongs to. */
const loginOf = (req) => {
  const token = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  const login = token.startsWith("gho_") ? token.slice(4) : "";
  return LOGIN.test(login) ? login : null;
};

const readBody = (req) =>
  new Promise((resolve) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => resolve(body));
  });

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://stand-in");
  const q = url.searchParams;
  if (req.method === "GET" && url.pathname === "/login/oauth/authorize") {
    const [state, redirect, challenge] = ["state", "redirect_uri", "code_challenge"].map((name) => q.get(name) ?? "");
    const picker = q.get("prompt") === "select_account";
    return send(res, 200, page(state, redirect, challenge, picker), "text/html; charset=utf-8");
  }
  if (req.method === "GET" && url.pathname === "/login/oauth/approve") {
    const login = q.get("login") ?? "";
    const back = q.get("redirect_uri") ?? "";
    if (!LOGIN.test(login) || !/^https?:\/\//.test(back)) return send(res, 400, { error: "bad_request" });
    const to = new URL(back);
    const challenge = q.get("code_challenge");
    to.searchParams.set("code", challenge ? `code_${login}.${challenge}` : `code_${login}`);
    to.searchParams.set("state", q.get("state") ?? "");
    res.writeHead(302, { location: to.toString() });
    return res.end();
  }
  if (req.method === "POST" && url.pathname === "/login/oauth/access_token") {
    const form = new URLSearchParams(await readBody(req));
    const [login, challenge] = (form.get("code") ?? "").replace(/^code_/, "").split(".");
    const proven = createHash("sha256").update(form.get("code_verifier") ?? "").digest("base64url");
    if (!LOGIN.test(login) || (challenge && challenge !== proven)) return send(res, 200, { error: "bad_verification_code" });
    return send(res, 200, { access_token: `gho_${login}`, token_type: "bearer", scope: "read:org" });
  }
  if (req.method === "GET" && url.pathname.startsWith("/user")) {
    const login = loginOf(req);
    if (!login) return send(res, 401, { message: "Bad credentials" });
    if (url.pathname === "/user") return send(res, 200, { id: idOf(login), login, name: null, created_at: madeAt(login) });
    if (url.pathname === "/user/memberships/orgs") return send(res, 200, membershipsOf(login));
    if (url.pathname === "/user/orgs") return send(res, 200, membershipsOf(login).map((m) => m.organization));
    if (url.pathname === "/user/teams") return send(res, 200, []);
  }
  if (await app(req, res, url)) return;
  if (await pullRequests(req, res, url)) return;
  return send(res, 404, { message: "Not Found" });
});

server.listen(Number(process.argv[2] ?? 4701), "127.0.0.1", () => {
  console.log(`GitHub stand-in on http://127.0.0.1:${server.address().port}`);
});
