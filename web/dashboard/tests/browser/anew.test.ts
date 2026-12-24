// Run by tests/shards.mjs once its first shard has ended: it runs a scenario in a browser, on ports of its own. Were the
// control plane not started anew before each scenario (../anew.mjs), the second scenario would say so, and not only the
// one that happens to trip over what the first left.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

/** It leaves a server and a project. */
const SCENARIO = "A member makes a project from a repository, and it deploys at once";
/** Far above the shards that run beside this (../shards.mjs). */
const SHARD = "9";

test("a scenario fails when the control plane was not started anew before it", async (t) => {
  // It takes the place of tests/anew.mjs: it says each time that the control plane is new, and starts none.
  const idle = createServer((_, response) => response.end()).listen(0, "127.0.0.1");
  await new Promise<void>((resolve) => idle.once("listening", resolve));
  const output = mkdtempSync(join(tmpdir(), "weft-not-anew-"));
  t.after(() => {
    idle.close();
    rmSync(output, { recursive: true, force: true });
  });
  const twice = ["--grep", SCENARIO, "--repeat-each=2", "--reporter=json", `--output=${output}`];
  const run = spawn("node_modules/.bin/playwright", ["test", ...twice], {
    env: {
      ...process.env,
      WEFT_TEST_SHARD: SHARD,
      WEFT_TEST_ANEW: `http://127.0.0.1:${(idle.address() as AddressInfo).port}/`,
    },
    stdio: ["ignore", "pipe", "inherit"],
  });
  let printed = "";
  run.stdout.setEncoding("utf8").on("data", (text: string) => (printed += text));
  await new Promise((resolve) => run.on("close", resolve));

  const report = JSON.parse(printed) as { suites: Suite[] };
  const results = report.suites.flatMap(resultsOf);
  assert.deepEqual(
    results.map(({ status }) => status),
    ["passed", "failed"],
  );
  assert.match(results[1]?.error?.message ?? "", /was not started anew[^]*1 project[^]*1 server[^]*tests\/anew\.mjs/);
});

interface Suite {
  readonly suites?: Suite[];
  readonly specs: { tests: { results: { status: string; error?: { message: string } }[] }[] }[];
}

const resultsOf = (suite: Suite): Suite["specs"][number]["tests"][number]["results"] => [
  ...suite.specs.flatMap((spec) => spec.tests.flatMap((one) => one.results)),
  ...(suite.suites ?? []).flatMap(resultsOf),
];
