#!/usr/bin/env node
// A stand-in for PostHog's capture API, for the flows in docs/e2e.md (decisions 0028 and 0172): `POST /batch/` with
// `{ api_key, batch: [...] }`, as the control plane sends product analytics, each event it takes written as one line
// of JSON to a file, in the order taken, and answered `{"status":1}` as PostHog answers. A batch with another key is
// refused (401). Never for production: point a control plane at it with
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

http
  .createServer((request, response) => {
    if (request.method !== "POST" || request.url !== "/batch/") {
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
      if (sent.api_key !== key || !Array.isArray(sent.batch)) {
        answer(response, 401, { type: "authentication_error" });
        return;
      }
      fs.appendFileSync(file, sent.batch.map((event) => `${JSON.stringify(event)}\n`).join(""));
      answer(response, 200, { status: 1 });
    });
  })
  .listen(Number(port), "127.0.0.1", () => console.error(`posthog stand-in on http://127.0.0.1:${port}`));
