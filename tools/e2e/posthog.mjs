#!/usr/bin/env node
// A stand-in for PostHog's capture API and PostHog Logs, for the flows in docs/e2e.md (decisions 0028 and 0172), each
// thing it takes written as one line of JSON to a file, in the order taken:
// - `POST /batch/` with `{ api_key, batch: [...] }`, as the control plane sends product analytics: a line an event,
//   answered `{"status":1}` as PostHog answers.
// - `POST /i/v1/logs`, OTLP's JSON with the key as `Authorization: Bearer`, as it sends its own log lines: a line a log
//   record, `{ log, resource }`, with the attributes of what it comes from in `resource`.
// Another key is refused (401). Never for production: point a control plane at it with
//   WEFT_POSTHOG_HOST=http://127.0.0.1:4712 WEFT_POSTHOG_KEY=phc_e2e
// Usage: node tools/e2e/posthog.mjs <port> <events file> [key, phc_e2e by default]

import fs from "node:fs";
import http from "node:http";

const [port, file, key = "phc_e2e"] = process.argv.slice(2);
if (!port || !file) {
  console.error("usage: node tools/e2e/posthog.mjs <port> <events file> [key]");
  process.exit(2);
}

const answer = (response, status, body) => {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
};

// What to write of a body, or nothing where its key is another or it is not what the path takes.
const taken = {
  "/batch/": (request, sent) => (sent.api_key === key && Array.isArray(sent.batch) ? sent.batch : undefined),
  "/i/v1/logs": (request, sent) =>
    request.headers.authorization === `Bearer ${key}` && Array.isArray(sent.resourceLogs)
      ? sent.resourceLogs.flatMap(({ resource, scopeLogs = [] }) =>
          scopeLogs.flatMap(({ logRecords = [] }) =>
            logRecords.map((log) => ({ log, resource: resource?.attributes ?? [] })),
          ),
        )
      : undefined,
};

http
  .createServer((request, response) => {
    const take = Object.hasOwn(taken, request.url) ? taken[request.url] : undefined;
    if (request.method !== "POST" || !take) {
      answer(response, 404, { type: "not_found" });
      return;
    }
    const chunks = [];
    request.on("data", (chunk) => chunks.push(chunk));
    request.on("end", () => {
      let sent;
      try {
        sent = JSON.parse(Buffer.concat(chunks).toString("utf8"));
      } catch {
        answer(response, 400, { type: "validation_error", detail: "not JSON" });
        return;
      }
      const lines = take(request, sent);
      if (!lines) {
        answer(response, 401, { type: "authentication_error" });
        return;
      }
      fs.appendFileSync(file, lines.map((line) => `${JSON.stringify(line)}\n`).join(""));
      answer(response, 200, request.url === "/batch/" ? { status: 1 } : {});
    });
  })
  .listen(Number(port), "127.0.0.1", () => console.error(`posthog stand-in on http://127.0.0.1:${port}`));
