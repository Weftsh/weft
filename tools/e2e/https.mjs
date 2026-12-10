#!/usr/bin/env node
// HTTPS in front of the e2e stack's control plane, as a self-hoster's proxy is: https://localhost:4443 passed on to
// 127.0.0.1:4700, with the certificate up.sh makes for the mail stand-in (localhost and 127.0.0.1, from the stack's own
// authority in $E/ca). For the flows in docs/e2e.md that need the control plane on HTTPS, such as its cookies kept to
// their host (decision 0173): start the stack with WEFT_PUBLIC_URL=https://localhost:4443. Never for production.
// Usage: node tools/e2e/https.mjs [key file] [certificate file]

import fs from "node:fs";
import http from "node:http";
import https from "node:https";

const E = process.env.WEFT_E2E || "/tmp/weft-e2e";
const [key = `${E}/ca/smtp.key`, cert = `${E}/ca/smtp.pem`] = process.argv.slice(2);

https
  .createServer({ key: fs.readFileSync(key), cert: fs.readFileSync(cert) }, (request, response) => {
    const upstream = http.request(
      { host: "127.0.0.1", port: 4700, method: request.method, path: request.url, headers: request.headers },
      (answer) => {
        response.writeHead(answer.statusCode, answer.rawHeaders);
        answer.pipe(response);
      },
    );
    upstream.on("error", (error) => {
      response.writeHead(502);
      response.end(`the control plane did not answer: ${error.message}\n`);
    });
    request.pipe(upstream);
  })
  .listen(4443, "127.0.0.1", () => console.log("the control plane on https://localhost:4443"));
