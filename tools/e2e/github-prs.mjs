// Pull requests and their comments, for the GitHub stand-in (github.mjs): what the control plane reads and writes to
// keep each pull request's comment about its preview (decision 0032), and its smoke test (decision 0084). A token
// Weft's GitHub App was given (github-app.mjs) is taken for the repositories it covers and only if it writes pull
// requests, and writes as the App's bot; any other token is the control plane's WEFT_GITHUB_TOKEN and writes as
// `weft-operator` (decision 0092). Only a comment's author may edit it, as on GitHub. A pull request is opened by
// asking the stand-in itself:
//   curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=7'
// and every comment made is listed with its author, newest last, at GET /_comments.

import { installationToken } from "./github-app.mjs";

const BOT = `${process.env.WEFT_GITHUB_APP_SLUG ?? "weft"}[bot]`;

const pulls = []; // { repo, branch, number }
const comments = []; // { id, repo, number, body, user: { login } }
let next = 1;

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};

const readBody = (req) =>
  new Promise((resolve) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => resolve(body));
  });

/**
 * Who the request writes as on `repo`, or why GitHub would refuse it: an installation token must cover `repo` and
 * write pull requests (`need` "write") or read them (`need` "read").
 */
function writer(req, repo, need) {
  const held = installationToken(req);
  if (held) {
    const granted = held.permissions.pull_requests;
    const may = granted === "write" || (need === "read" && granted === "read");
    if (!held.names.includes(repo.toLowerCase()) || !may) {
      return { status: 403, message: "Resource not accessible by integration" };
    }
    return { login: BOT };
  }
  if (req.headers.authorization) return { login: "weft-operator" };
  return need === "read" ? { login: null } : { status: 401, message: "Requires authentication" };
}

/** Answers the request if it is about pull requests or their comments, and says whether it did. */
export async function pullRequests(req, res, url) {
  const q = url.searchParams;
  const path = url.pathname;
  let m;
  const refused = (who) => who.status && (send(res, who.status, { message: who.message }), true);
  if (path === "/_pulls" && req.method === "POST") {
    const pull = { repo: q.get("repo"), branch: q.get("branch"), number: Number(q.get("number")) };
    pulls.push(pull);
    return send(res, 201, pull), true;
  }
  if (path === "/_comments" && req.method === "GET") return send(res, 200, comments), true;
  if (req.method === "GET" && (m = path.match(/^\/repos\/([^/]+\/[^/]+)\/pulls$/))) {
    if (refused(writer(req, m[1], "read"))) return true;
    // `head` is `owner:branch`, as GitHub takes it.
    const branch = (q.get("head") ?? "").split(":").slice(1).join(":");
    const open = pulls.filter((p) => p.repo === m[1] && p.branch === branch);
    return send(res, 200, open.map((p) => ({ number: p.number }))), true;
  }
  if ((m = path.match(/^\/repos\/([^/]+\/[^/]+)\/issues\/(\d+)\/comments$/))) {
    const [repo, number] = [m[1], Number(m[2])];
    const who = writer(req, repo, req.method === "GET" ? "read" : "write");
    if (refused(who)) return true;
    if (req.method === "GET") {
      return send(res, 200, comments.filter((c) => c.repo === repo && c.number === number)), true;
    }
    if (req.method === "POST") {
      const body = JSON.parse(await readBody(req)).body;
      const comment = { id: next++, repo, number, body, user: { login: who.login } };
      comments.push(comment);
      return send(res, 201, comment), true;
    }
  }
  if (req.method === "PATCH" && (m = path.match(/^\/repos\/([^/]+\/[^/]+)\/issues\/comments\/(\d+)$/))) {
    const who = writer(req, m[1], "write");
    if (refused(who)) return true;
    const comment = comments.find((c) => c.repo === m[1] && c.id === Number(m[2]));
    if (!comment) return send(res, 404, { message: "Not Found" }), true;
    if (comment.user.login !== who.login) return send(res, 403, { message: "Must have admin rights" }), true;
    comment.body = JSON.parse(await readBody(req)).body;
    return send(res, 200, comment), true;
  }
  return false;
}
