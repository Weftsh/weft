// What tests/anew.mjs promises the scenarios, with a small program in the control plane's place.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test, type TestContext } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

/** Counts what it is told, in memory, and answers with its process id and the count: `/end` ends it. */
const PROGRAM = `
  const { existsSync } = require("node:fs");
  const [port, broken] = process.argv.slice(2);
  if (existsSync(broken + ".ends")) { console.error("no database here"); process.exit(3); }
  if (existsSync(broken + ".hangs")) { console.error("waiting for a lock"); setInterval(() => {}, 1000); }
  else {
    let held = 0;
    require("node:http").createServer((request, response) => {
      if (request.url === "/end") { console.error("out of memory"); process.exit(4); }
      if (request.method === "POST") held += 1;
      response.end(JSON.stringify({ pid: process.pid, held }));
    }).listen(Number(port), "127.0.0.1");
  }
`;

// Two ports for each keeper, below those of tests/browser/unanswered.test.ts and of the shards (playwright.config.ts). None
// is picked free and let go: whoever took it before the keeper did would fail a test for nothing.
let ports = 4640;

async function until(what: string, holds: () => Promise<boolean> | boolean): Promise<void> {
  const late = Date.now() + 10_000;
  while (!(await holds())) {
    if (Date.now() > late) throw new Error(`not within 10 seconds: ${what}`);
    await sleep(20);
  }
}

/** Starts a keeper, whose program has `seconds` to answer: few only where a test waits for them to pass. */
function keeps(t: TestContext, seconds = 10) {
  const dir = mkdtempSync(join(tmpdir(), "weft-anew-"));
  const program = join(dir, "program.cjs");
  const broken = join(dir, "broken");
  writeFileSync(program, PROGRAM);
  const [port, own] = [ports++, ports++];
  const url = `http://127.0.0.1:${own}/`;
  const start = () => {
    const keeper = spawn(
      process.execPath,
      ["tests/anew.mjs", String(port), url, String(seconds), process.execPath, program, String(own), broken],
      { stdio: ["pipe", "ignore", "pipe"] },
    );
    t.after(() => keeper.kill());
    return keeper;
  };
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return { port, own, url, broken, start };
}

async function kept(t: TestContext, seconds?: number) {
  const { port, own, url, broken, start } = keeps(t, seconds);
  const keeper = start();
  keeper.stderr.resume();
  const ask = async (method: "GET" | "POST") => {
    const response = await fetch(`http://127.0.0.1:${port}/`, { method });
    return { status: response.status, text: await response.text() };
  };
  const tell = async (method: "GET" | "POST") =>
    (await (await fetch(url, { method })).json()) as { pid: number; held: number };
  await until("the keeper answers", () =>
    ask("GET").then(
      () => true,
      () => false,
    ),
  );
  return { keeper, own, url, ask, tell, breaks: (how: "ends" | "hangs") => writeFileSync(`${broken}.${how}`, "") };
}

test("each time it is asked, the program is a new one that holds nothing", async (t) => {
  const { ask, tell } = await kept(t);
  const first = await tell("POST");
  assert.equal(first.held, 1);
  assert.deepEqual(await ask("POST"), { status: 200, text: "" });
  const second = await tell("GET");
  assert.equal(second.held, 0);
  assert.notEqual(second.pid, first.pid);
});

test("a program that does not come up again is said at once, with what it printed", async (t) => {
  const { ask, breaks } = await kept(t);
  breaks("ends");
  const { status, text } = await ask("POST");
  assert.equal(status, 500);
  assert.match(text, /ended by itself \(exit code 3\)[^]*no database here/);
});

test("a program that comes up and never answers is said when its time is up, with what it printed", async (t) => {
  const { ask, breaks } = await kept(t, 3);
  breaks("hangs");
  const { status, text } = await ask("POST");
  assert.equal(status, 500);
  assert.match(text, /did not answer at \S+ within 3 seconds[^]*waiting for a lock/);
});

test("a program that ended by itself is said, until it is started anew", async (t) => {
  const { url, ask } = await kept(t);
  await fetch(`${url}end`).catch(() => undefined);
  await until("the keeper knows", async () => (await ask("GET")).status === 500);
  assert.match((await ask("GET")).text, /ended by itself \(exit code 4\)[^]*out of memory/);
  assert.equal((await ask("POST")).status, 200);
  assert.equal((await ask("GET")).status, 200);
});

for (const [how, end] of [
  ["it is told to end", (keeper: Awaited<ReturnType<typeof kept>>["keeper"]) => keeper.kill("SIGTERM")],
  ["whoever started it is gone", (keeper: Awaited<ReturnType<typeof kept>>["keeper"]) => keeper.stdin.end()],
] as const) {
  test(`nothing is left once ${how}`, async (t) => {
    const { keeper, tell } = await kept(t);
    await tell("GET");
    end(keeper);
    if (keeper.exitCode === null) await once(keeper, "exit");
    await until("the program is gone", () =>
      tell("GET").then(
        () => false,
        () => true,
      ),
    );
  });
}

/** Another program that has `port`, and answers there, until the test ends. */
async function takes(t: TestContext, port: number): Promise<void> {
  const other = createServer((_, response) => response.end()).listen(port, "127.0.0.1");
  t.after(() => other.close());
  await once(other, "listening");
}

/** What a keeper that gives up said, and its exit code. */
async function gaveUp(keeper: ReturnType<ReturnType<typeof keeps>["start"]>) {
  let said = "";
  keeper.stderr.setEncoding("utf8").on("data", (text: string) => (said += text));
  const [code] = (await once(keeper, "close", { signal: AbortSignal.timeout(20_000) })) as [number | null];
  return { code, said };
}

test("a program is not taken for another that has its address already", async (t) => {
  const { own, start } = keeps(t);
  await takes(t, own);
  const { code, said } = await gaveUp(start());
  assert.equal(code, 1);
  assert.match(said, /127\.0\.0\.1:\d+\/ is already used/);
});

test("nor when the other took it while the program was being started anew", async (t) => {
  const { url, own, ask } = await kept(t);
  await fetch(`${url}end`).catch(() => undefined);
  await until("the keeper knows", async () => (await ask("GET")).status === 500);
  await takes(t, own);
  const { status, text } = await ask("POST");
  assert.equal(status, 500);
  assert.match(text, /is already used/);
});

test("nothing is left when the keeper's own port is taken", async (t) => {
  const { port, url, start } = keeps(t);
  await takes(t, port);
  const { code, said } = await gaveUp(start());
  assert.equal(code, 1);
  assert.match(said, /EADDRINUSE/);
  await until("the program is gone", () =>
    fetch(url).then(
      () => false,
      () => true,
    ),
  );
});
