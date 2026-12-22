import assert from "node:assert/strict";
import { test } from "node:test";

import type { Running } from "@weft/sdk";

import { jobsLine, runningLines } from "./running-lines.ts";
import { runningSummary } from "./running-words.ts";

const nextjs: Running = {
  site: { kind: "server", command: "npm start", framework: "nextjs" },
  workers: [{ name: "emails", command: "python3 emails.py" }],
  crons: [{ path: "/api/nightly", schedule: "0 3 * * *" }],
};

test("says at a glance what serves the site and how many of everything else it runs", () => {
  assert.equal(runningSummary(nextjs), "Runs Next.js's server, 1 worker and 1 cron job");
  assert.equal(runningSummary({ site: { kind: "files", directory: "out" } }), "Serves static files");
  const output: Running = { site: { kind: "output" }, functions: ["fn", "api/hello"] };
  assert.equal(runningSummary(output), "Runs a build output and 2 functions");
  assert.equal(runningSummary({ site: { kind: "server", command: "node server.js" } }), "Runs a web process");
  assert.equal(runningSummary({ site: { kind: "image", dockerfile: "Dockerfile" } }), "Runs a Dockerfile's image");
  const cron = { path: "/api/nightly", schedule: "0 3 * * *" };
  assert.equal(runningSummary({ site: { kind: "files" }, crons: [cron] }), "Serves static files, with 1 cron job");
});

test("says each thing it runs in full, with its command, path and schedule, a schedule held on one line", () => {
  assert.deepEqual(runningLines(nextjs), [
    "Next.js's server, `npm start`",
    "The worker emails, `python3 emails.py`",
    "A cron job calling `/api/nightly` at `0\u00a03\u00a0*\u00a0*\u00a0*`",
  ]);
  const command = { command: "node digest.js", schedule: "0 8 * * *" };
  assert.deepEqual(runningLines({ site: { kind: "files" }, crons: [command] }), [
    "The router, serving the build's files",
    "A cron job running `node digest.js` at `0\u00a08\u00a0*\u00a0*\u00a0*`",
  ]);
  assert.deepEqual(runningLines({ site: { kind: "files" } }), ["The router, serving the build's files"]);
  assert.deepEqual(runningLines({ site: { kind: "server", command: "node server.js", framework: "node" } }), [
    "A web process, `node server.js`",
  ]);
});

test("says which Node and package manager it runs on, npm when the repository names none", () => {
  const pnpm: Running = { ...nextjs, toolchain: { node: "22.11.0", manager: { tool: "pnpm", version: "9.15.0" } } };
  assert.deepEqual(runningLines(pnpm).slice(0, 2), [
    "Next.js's server, `npm start`",
    "On Node 22.11.0 with pnpm 9.15.0",
  ]);
  const npm: Running = { site: { kind: "files", directory: "dist" }, toolchain: { node: "20.18.1" } };
  assert.deepEqual(runningLines(npm), ["The router, serving the files in `dist`", "On Node 20.18.1 with npm"]);
  const berry: Running = {
    site: { kind: "output" },
    toolchain: { node: "22.11.0", manager: { tool: "yarn-berry", version: "4.5.3" } },
  };
  assert.equal(runningLines(berry)[1], "On Node 22.11.0 with Yarn 4.5.3");
  const bun: Running = { site: { kind: "output" }, toolchain: { node: "22.11.0", bun: "1.3.4" } };
  assert.equal(runningLines(bun)[1], "On Node 22.11.0 with npm and Bun 1.3.4");
});

test("names five functions and counts the rest", () => {
  const functions = ["a", "b", "c", "d", "e", "f", "g"];
  const lines = runningLines({ site: { kind: "output" }, functions });
  assert.deepEqual(lines.slice(1), [
    "The function `a`",
    "The function `b`",
    "The function `c`",
    "The function `d`",
    "The function `e`",
    "2 more functions",
  ]);
});

test("adds the background jobs the app queues, by path, each once", () => {
  assert.equal(runningSummary(nextjs, true), "Runs Next.js's server, 1 worker, 1 cron job and background jobs");
  assert.equal(
    jobsLine(["/api/email", "/api/resize", "/api/email"]),
    "Background jobs the app queues, to `/api/email` and `/api/resize`",
  );
  const many = ["/a", "/b", "/c", "/d", "/e", "/f"];
  assert.equal(jobsLine(many), "Background jobs the app queues, to `/a`, `/b`, `/c`, `/d`, `/e` and 1 more");
});

test("says of a deployment of workers what it runs, and never that it serves a site", () => {
  const workers = [{ name: "emails", command: "node mail.js" }];
  const procfile: Running = { site: { kind: "files" }, workers, no_site: true };
  assert.equal(runningSummary(procfile), "Runs 1 worker");
  assert.deepEqual(runningLines(procfile), ["Nothing that answers visitors", "The worker emails, `node mail.js`"]);
  const image: Running = { site: { kind: "image", dockerfile: "Dockerfile" }, workers, no_site: true };
  assert.equal(runningSummary(image), "Runs a Dockerfile's image and 1 worker, answering no visitors");
  assert.equal(runningLines(image)[0], "The image `Dockerfile` builds, which answers no visitors");
  assert.equal(runningSummary({ ...image, no_site: false }), "Runs a Dockerfile's image and 1 worker");
  assert.equal(runningSummary({ site: { kind: "files" }, no_site: true }), "Answers no visitors");
});
