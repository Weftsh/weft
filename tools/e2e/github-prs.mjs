// Pull requests and their comments, for the GitHub stand-in (github.mjs): what the control plane reads and writes to
// keep each pull request's comment about its preview (decision 0032), and its smoke test (decision 0084). It answers
// any token, as the control plane's WEFT_GITHUB_TOKEN. A pull request is opened by asking the stand-in itself:
//   curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=7'
// and every comment made is listed, newest last, at GET /_comments.

const pulls = []; // { repo, branch, number }
const comments = []; // { id, repo, number, body }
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

/** Answers the request if it is about pull requests or their comments, and says whether it did. */
export async function pullRequests(req, res, url) {
  const q = url.searchParams;
  const path = url.pathname;
  let m;
  if (path === "/_pulls" && req.method === "POST") {
    const pull = { repo: q.get("repo"), branch: q.get("branch"), number: Number(q.get("number")) };
    pulls.push(pull);
    return send(res, 201, pull), true;
  }
  if (path === "/_comments" && req.method === "GET") return send(res, 200, comments), true;
  if (req.method === "GET" && (m = path.match(/^\/repos\/([^/]+\/[^/]+)\/pulls$/))) {
    // `head` is `owner:branch`, as GitHub takes it.
    const branch = (q.get("head") ?? "").split(":").slice(1).join(":");
    const open = pulls.filter((p) => p.repo === m[1] && p.branch === branch);
    return send(res, 200, open.map((p) => ({ number: p.number }))), true;
  }
  if ((m = path.match(/^\/repos\/([^/]+\/[^/]+)\/issues\/(\d+)\/comments$/))) {
    const [repo, number] = [m[1], Number(m[2])];
    if (req.method === "GET") {
      return send(res, 200, comments.filter((c) => c.repo === repo && c.number === number)), true;
    }
    if (req.method === "POST") {
      const comment = { id: next++, repo, number, body: JSON.parse(await readBody(req)).body };
      comments.push(comment);
      return send(res, 201, comment), true;
    }
  }
  if (req.method === "PATCH" && (m = path.match(/^\/repos\/([^/]+\/[^/]+)\/issues\/comments\/(\d+)$/))) {
    const comment = comments.find((c) => c.repo === m[1] && c.id === Number(m[2]));
    if (!comment) return send(res, 404, { message: "Not Found" }), true;
    comment.body = JSON.parse(await readBody(req)).body;
    return send(res, 200, comment), true;
  }
  return false;
}
