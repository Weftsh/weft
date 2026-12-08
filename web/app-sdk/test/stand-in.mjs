// A stand-in for the control plane's routes this package calls and for a bucket's signed URLs, on a port of its
// own: it records every request, answers as the API does (decision 0058's `SignedBlob`, `BlobList`; decision
// 0057's job), and redeems the URLs it signs for one method on one path.

import { createServer } from "node:http";

export const KEY = "wak1.team_1.shop.production.c2lnbmVk";

/**
 * Starts the stand-in; `refuse` makes the API answer that status and refusal to every call.
 * @param {{ refuse?: { status: number; code: string; message: string } }} [options]
 */
export async function standIn(options = {}) {
  /** @type {Array<{ method: string; path: string; query: Record<string, string>; headers: import("node:http").IncomingHttpHeaders; body: string }>} */
  const requests = [];
  /** @type {Map<string, Buffer>} */
  const files = new Map();
  const server = createServer((req, res) => {
    const chunks = /** @type {Buffer[]} */ ([]);
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => {
      const url = new URL(req.url ?? "/", "http://stand-in");
      const body = Buffer.concat(chunks);
      const query = Object.fromEntries(url.searchParams);
      requests.push({
        method: req.method ?? "",
        path: url.pathname,
        query,
        headers: req.headers,
        body: body.toString(),
      });
      /** @param {number} status @param {unknown} value */
      const json = (status, value) => {
        res.writeHead(status, { "content-type": "application/json" });
        res.end(JSON.stringify(value));
      };
      if (url.pathname.startsWith("/bucket/")) {
        const key = decodeURIComponent(url.pathname.slice("/bucket/".length));
        if (query.signed !== `${req.method}:${key}`) {
          res.writeHead(403, { "content-type": "application/xml" });
          return res.end("<Error><Code>SignatureDoesNotMatch</Code><StringToSign>secret</StringToSign></Error>");
        }
        if (req.method === "PUT") {
          files.set(key, body);
          return res.end();
        }
        const file = files.get(key);
        if (!file) {
          res.writeHead(404, { "content-type": "application/xml" });
          return res.end("<Error><Code>NoSuchKey</Code></Error>");
        }
        return res.end(file);
      }
      if (options.refuse) return json(options.refuse.status, options.refuse);
      const project = decodeURIComponent(url.pathname.split("/")[3] ?? "");
      /** @param {string} method @param {string} path */
      const signed = (method, path) => ({
        project,
        path,
        method,
        url: `${base}/bucket/${encodeURIComponent(path)}?signed=${encodeURIComponent(`${method}:${path}`)}`,
        expires_at: 1,
      });
      const route = `${req.method} ${url.pathname.replace(`/${encodeURIComponent(project)}/`, "/{name}/")}`;
      if (route === "POST /v1/projects/{name}/blobs") return json(200, signed("PUT", JSON.parse(body.toString()).path));
      if (route === "GET /v1/projects/{name}/blobs/url") return json(200, signed("GET", query.path ?? ""));
      if (route === "GET /v1/projects/{name}/blobs") {
        const prefix = query.prefix ?? "";
        const blobs = [...files]
          .filter(([path]) => path.startsWith(prefix))
          .map(([path, file]) => ({ path, size: file.length }));
        return json(200, { project, prefix, blobs, more: false });
      }
      if (route === "DELETE /v1/projects/{name}/blobs") {
        files.delete(query.path ?? "");
        return json(200, { project, path: query.path });
      }
      if (route === "POST /v1/projects/{name}/jobs") {
        const job = JSON.parse(body.toString());
        return json(200, {
          id: "bgj_1",
          path: job.path,
          state: "waiting",
          size: 0,
          attempts: 0,
          max_attempts: 5,
          created_at: 1,
        });
      }
      json(404, { code: "not_found", message: `no route ${route}` });
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(undefined)));
  const address = server.address();
  const base = `http://127.0.0.1:${typeof address === "object" && address ? address.port : 0}`;
  return {
    base,
    requests,
    files,
    /** The requests made to the API, not the bucket. */
    api: () => requests.filter((r) => !r.path.startsWith("/bucket/")),
    /** The requests made to the bucket. */
    bucket: () => requests.filter((r) => r.path.startsWith("/bucket/")),
    close: () => new Promise((resolve) => server.close(() => resolve(undefined))),
  };
}
