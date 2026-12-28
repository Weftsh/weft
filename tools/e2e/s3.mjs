#!/usr/bin/env node
// An S3 stand-in for the dashboard's browser tests and for a bucket on the test stack: the four calls Weft makes to a
// bucket (put, get and delete an object, by path: http://127.0.0.1:<port>/<bucket>/<key>, and list them, a thousand a
// page: http://127.0.0.1:<port>/<bucket>?list-type=2), objects kept in memory. Any other call on the bucket itself is
// answered with 501. It knows one bucket, `acme-weft`, and two access keys: `AKIAWEFT`, which may do everything, and
// `AKIANODELETE`, whose policy refuses deletes, as a bucket policy without s3:DeleteObject would. Any other key is
// refused as S3 refuses a key it does not know, and any other bucket as one that does not exist. Like moto, it checks
// no signature: the S3 adapter's own tests do (crates/adapters/s3). Never for production: point a control plane at it
// with WEFT_STORAGE_PRIVATE_ENDPOINTS=1 and the endpoint http://127.0.0.1:<port>.
// Usage: node tools/e2e/s3.mjs [port]   (4714 by default; 0 picks one and prints it)
// The adapter's contract against it, after a change here. All pass but the three on signed URLs, which need a
// signature checked:
//   WEFT_BUCKET_ENDPOINT=http://127.0.0.1:4714 WEFT_BUCKET_REGION=us-east-1 WEFT_BUCKET_NAME=acme-weft \
//     WEFT_BUCKET_KEY=AKIAWEFT WEFT_BUCKET_SECRET=any WEFT_BUCKET_PREFIX=contract \
//     cargo nextest run -p weft-adapter-s3 --features bucket --no-fail-fast bucket_tests

import http from "node:http";

const BUCKETS = new Set(["acme-weft"]);
const KEYS = { AKIAWEFT: new Set(["PUT", "GET", "DELETE"]), AKIANODELETE: new Set(["PUT", "GET"]) };

/** "bucket/key" → { body, written } */
const objects = new Map();

const xml = (res, status, code, message) => {
  res.writeHead(status, { "content-type": "application/xml" });
  res.end(`<?xml version="1.0" encoding="UTF-8"?><Error><Code>${code}</Code><Message>${message}</Message></Error>`);
};

const escaped = (text) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

/** ListObjectsV2: the keys under `prefix` in order, `max-keys` a page, from after the key `continuation-token` names. */
const list = (res, bucket, query) => {
  const [prefix, after] = [query.get("prefix") ?? "", query.get("continuation-token") ?? ""];
  const most = Math.min(Number(query.get("max-keys") ?? 1000), 1000);
  const keys = [...objects.keys()].filter((name) => name.startsWith(`${bucket}/`)).map((name) => name.slice(bucket.length + 1));
  const left = keys.filter((key) => key.startsWith(prefix) && key > after).sort();
  const page = left.slice(0, most);
  const next = left.length > page.length ? page.at(-1) : undefined;
  const contents = page.map((key) => {
    const { body, written } = objects.get(`${bucket}/${key}`);
    return `<Contents><Key>${escaped(key)}</Key><LastModified>${written}</LastModified><Size>${body.length}</Size></Contents>`;
  });
  res.writeHead(200, { "content-type": "application/xml" });
  res.end(
    `<?xml version="1.0" encoding="UTF-8"?><ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">` +
      `<Name>${bucket}</Name><Prefix>${escaped(prefix)}</Prefix><KeyCount>${page.length}</KeyCount><MaxKeys>${most}</MaxKeys>` +
      `<IsTruncated>${next !== undefined}</IsTruncated>${contents.join("")}` +
      `${next === undefined ? "" : `<NextContinuationToken>${escaped(next)}</NextContinuationToken>`}</ListBucketResult>`,
  );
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
  const object = decodeURIComponent(rest.join("/"));
  const name = `${bucket}/${object}`;
  if (!allowed.has(req.method)) return xml(res, 403, "AccessDenied", "Access Denied");
  if (!object) {
    if (req.method === "GET" && url.searchParams.get("list-type") === "2") return list(res, bucket, url.searchParams);
    return xml(res, 501, "NotImplemented", `${req.method} on the bucket itself is not something this stand-in does, but for a listing with list-type=2`);
  }
  if (req.method === "PUT") {
    const chunks = [];
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => {
      const body = Buffer.concat(chunks);
      objects.set(name, { body, written: new Date().toISOString() });
      res.writeHead(200, { etag: `"${body.length}"` });
      res.end();
    });
    return undefined;
  }
  if (req.method === "GET") {
    const body = objects.get(name)?.body;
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
