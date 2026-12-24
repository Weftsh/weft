// What tests/anew.mjs promises the scenarios, with a small program in the control plane's place.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import type { AddressInfo } from "node:net";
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

async function freePort(): Promise<number> {
  const server = createServer().listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address() as AddressInfo;
  server.close();
  await once(server, "close");
  return port;
}

async function until(what: string, holds: () => Promise<boolean> | boolean): Promise<void> {
  const late = Date.now() + 10_000;
  while (!(await holds())) {
    if (Date.now() > late) throw new Error(`not within 10 seconds: ${what}`);
    await sleep(20);
  }
}

async function kept(t: TestContext) {
  const dir = mkdtempSync(join(tmpdir(), "weft-anew-"));
  const program = join(dir, "program.cjs");
  const broken = join(dir, "broken");
  writeFileSync(program, PROGRAM);
  const [port, own] = [await freePort(), await freePort()];
  const url = `http://127.0.0.1:${own}/`;
  const keeper = spawn(
    process.execPath,
    ["tests/anew.mjs", String(port), url, "1", process.execPath, program, String(own), broken],
    { stdio: ["pipe", "ignore", "ignore"] },
  );
  t.after(() => {
    keeper.kill();
    rmSync(dir, { recursive: true, force: true });
  });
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
  return { keeper, url, ask, tell, breaks: (how: "ends" | "hangs") => writeFileSync(`${broken}.${how}`, "") };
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
  const { ask, breaks } = await kept(t);
  breaks("hangs");
  const { status, text } = await ask("POST");
  assert.equal(status, 500);
  assert.match(text, /did not answer at \S+ within 1 seconds[^]*waiting for a lock/);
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
  ["whoever started it is gone", (keeper: Awaited<ReturnType<typeof kept>>["keeper"]) => keeper.stdin?.end()],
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
