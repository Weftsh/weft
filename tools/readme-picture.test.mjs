// The README's picture is taken from a stack whose apps and previews are both at made-up domains. On any other the
// script says how to start one before it makes anything there, and leaves the picture as it was.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import test from "node:test";

const START = "WEFT_PLATFORM_DOMAIN=apps.example.com WEFT_PREVIEWS_DOMAIN=preview.example.com bash tools/factory/stack.sh up";
const AGAIN = `Next: bash tools/factory/stack.sh down, and then ${START}`;

/** The script on a stack whose apps and previews are at `apps` and `previews`, or on none: how it ended and what it asked for. */
async function taken({ apps, previews } = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "weft-readme-picture-"));
  const picture = path.join(dir, "docs/images/dashboard-project.png");
  fs.mkdirSync(path.dirname(picture), { recursive: true });
  fs.writeFileSync(picture, "as it was");
  fs.writeFileSync(path.join(dir, "token"), "t".repeat(32));
  if (previews) fs.writeFileSync(path.join(dir, "cp.log"), `listening soon\npreviews at ${previews}, a domain of their own; until\n`);
  const asked = [];
  const stack = http.createServer((request, answer) => {
    asked.push(`${request.method} ${request.url}`);
    answer.statusCode = request.url === "/v1/me" ? 200 : 500;
    answer.end(JSON.stringify({ apps_domain: apps }));
  });
  await once(stack.listen(0, "127.0.0.1"), "listening");
  const at = `http://127.0.0.1:${stack.address().port}`;
  if (!apps) await new Promise((closed) => stack.close(closed));
  const script = spawn(process.execPath, [path.join(import.meta.dirname, "readme-picture.mjs")], {
    env: { ...process.env, WALK_CP: at, WALK_TREE: dir, WEFT_E2E: dir },
  });
  let said = "";
  for (const from of [script.stdout, script.stderr]) from.on("data", (some) => (said += some));
  const [code] = await once(script, "close");
  if (apps) await new Promise((closed) => stack.close(closed));
  assert.equal(fs.readFileSync(picture, "utf8"), "as it was");
  fs.rmSync(dir, { recursive: true, force: true });
  return { code, said, asked };
}

test("a stack with only the apps' domain set is refused before anything is made there, with the command for both", async () => {
  const { code, said, asked } = await taken({ apps: "apps.example.com", previews: "previews.elsewhere.example" });
  assert.deepEqual([code, asked], [2, ["GET /v1/me"]], said);
  assert.ok(said.includes("previews.elsewhere.example") && said.includes(AGAIN), said);
});

test("a stack with only the previews' domain set is refused in the same way", async () => {
  const { code, said, asked } = await taken({ apps: "weft.localhost", previews: "preview.example.com" });
  assert.deepEqual([code, asked], [2, ["GET /v1/me"]], said);
  assert.ok(said.includes(AGAIN), said);
});

test("a stack at other domains whose log does not say where previews are is told of the apps' domain alone", async () => {
  const { code, said, asked } = await taken({ apps: "weft.localhost" });
  assert.deepEqual([code, asked], [2, ["GET /v1/me"]], said);
  assert.ok(said.includes(`apps are at weft.localhost. ${AGAIN}`), said);
});

test("where no stack answers it says how to start one, and none is to be stopped first", async () => {
  const { code, said } = await taken();
  assert.equal(code, 2, said);
  assert.ok(said.includes(`Next: ${START}`) && !said.includes("stack.sh down"), said);
});

test("a stack with both domains is gone on with, also where its log does not say where previews are", async () => {
  for (const previews of ["preview.example.com", undefined]) {
    const { code, said, asked } = await taken({ apps: "apps.example.com", previews });
    assert.deepEqual([code, asked], [2, ["GET /v1/me", "GET /v1/members"]], said);
    assert.ok(said.includes("GET /v1/members: 500") && !said.includes("Next:"), said);
  }
});
