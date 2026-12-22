// Somewhere on the internet that webhooks are sent to: an HTTPS server at an address Weft takes for a public one (run.sh),
// named `told.walk.example` (own-view.sh), which keeps what it was sent and answers each path as it was told to.
import crypto from "node:crypto";
import https from "node:https";
import { certificate } from "./team.mjs";

export const TOLD = "https://told.walk.example:9443";
/** `answers`: by path, what is done with each request: `(request, response, how many came before)`. */
export async function receiver(answers) {
  const came = [];
  const server = https.createServer(await certificate("told.walk.example"), (q, r) => {
    const chunks = [];
    q.on("data", (d) => chunks.push(d));
    q.on("end", () => {
      const before = came.filter((c) => c.path === q.url).length;
      came.push({ path: q.url, method: q.method, headers: q.headers, body: Buffer.concat(chunks).toString("utf8"), at: Date.now() });
      (answers[q.url] ?? ((_, back) => back.writeHead(204).end()))(q, r, before);
    });
  });
  await new Promise((yes) => server.listen(9443, "95.217.0.15", yes));
  return { to: (path) => came.filter((c) => c.path === path), stop: () => (server.close(), server.closeAllConnections()) };
}
/** Whether `one` was signed with `secret`, as Standard Webhooks has a receiver check it. */
export function signedWith(one, secret) {
  const key = Buffer.from(secret.replace(/^whsec_/, ""), "base64");
  const words = `${one.headers["webhook-id"]}.${one.headers["webhook-timestamp"]}.${one.body}`;
  const wanted = `v1,${crypto.createHmac("sha256", key).update(words).digest("base64")}`;
  return String(one.headers["webhook-signature"]).split(" ").includes(wanted);
}
