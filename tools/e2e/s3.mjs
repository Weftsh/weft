#!/usr/bin/env node
// An S3 stand-in for the dashboard's browser tests: the three calls the control plane makes to check a bucket
// (put, get and delete an object, by path: http://127.0.0.1:<port>/<bucket>/<key>), objects kept in memory. It
// knows one bucket, `acme-weft`, and two access keys: `AKIAWEFT`, which may do everything, and `AKIANODELETE`,
// whose policy refuses deletes, as a bucket policy without s3:DeleteObject would. Any other key is refused as S3
// refuses a key it does not know, and any other bucket as one that does not exist. Like moto, it checks no
// signature: the S3 adapter's own tests do (crates/adapters/s3). Never for production: point a control plane at it
// with WEFT_STORAGE_PRIVATE_ENDPOINTS=1 and the endpoint http://127.0.0.1:<port>.
// Usage: node tools/e2e/s3.mjs [port]   (4714 by default; 0 picks one and prints it)

import http from "node:http";

const BUCKETS = new Set(["acme-weft"]);
const KEYS = { AKIAWEFT: new Set(["PUT", "GET", "DELETE"]), AKIANODELETE: new Set(["PUT", "GET"]) };

/** "bucket/key" → body */
const objects = new Map();

const xml = (res, status, code, message) => {
  res.writeHead(status, { "content-type": "application/xml" });
  res.end(`<?xml version="1.0" encoding="UTF-8"?><Error><Code>${code}</Code><Message>${message}</Message></Error>`);
};

/** The access key a URL-signed request names (`X-Amz-Credential=<key>/<date>/<region>/s3/aws4_request`). */
const accessKey = (url) => (url.searchParams.get("X-Amz-Credential") ?? "").split("/")[0];

const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://stand-in");
  const key = accessKey(url);
  if (!key) return xml(res, 403, "AccessDenied", "Request is not signed");
  const allowed = KEYS[key];
  if (!allowed) return xml(res, 403, "InvalidAccessKeyId", "The AWS Access Key Id you provided does not exist in our records.");
  const [bucket, ...rest] = url.pathname.slice(1).split("/");
  if (!BUCKETS.has(bucket)) return xml(res, 404, "NoSuchBucket", "The specified bucket does not exist");
  const name = `${bucket}/${decodeURIComponent(rest.join("/"))}`;
  if (!allowed.has(req.method)) return xml(res, 403, "AccessDenied", "Access Denied");
  if (req.method === "PUT") {
    const chunks = [];
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => {
      objects.set(name, Buffer.concat(chunks));
      res.writeHead(200, { etag: `"${objects.get(name).length}"` });
      res.end();
    });
    return undefined;
  }
  if (req.method === "GET") {
    const body = objects.get(name);
    if (!body) return xml(res, 404, "NoSuchKey", "The specified key does not exist.");
    res.writeHead(200, { "content-length": body.length });
    return res.end(body);
  }
  if (req.method === "DELETE") {
    objects.delete(name);
    res.writeHead(204);
    return res.end();
  }
  return xml(res, 501, "NotImplemented", `${req.method} is not something this stand-in does`);
});

const port = Number(process.argv[2] ?? 4714);
server.listen(port, "127.0.0.1", () => {
  if (port === 0) console.log(server.address().port);
});
