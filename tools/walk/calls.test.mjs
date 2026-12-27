// A transcript read back as the calls in it (tools/walk.sh calls).
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { calls } from "./calls.mjs";

const TRANSCRIPT = `# An area

== a visitor posts, and the app answers
> POST http://shop-<scope>.weft.localhost/items?a=1
>   (to 127.0.0.1:8080, from 127.0.0.9)
>   (as ann)
>   content-type: application/json
>
> {"n":1}
< 201
<   content-type: application/json
  {
   "n": 1
  }

  after an empty line
> GET http://127.0.0.1:4700/healthz
< 200
-> ok       a visitor posts, and the app answers

== a command
$ weft env set shop GREETING
$   (as ann)
$   (WEFT_API_URL=http://127.0.0.1:4790)
$   (given "hello \\"you\\"" on its input)
  $ a line it printed
  = 0 is not its exit
  = 5
mcp> deploy {"name":"shop"}
mcp< an error
  no
(browser) signed in as ann at /
$ git push
  = 0
`;
test("a request is read back with where it goes, who sends it, its headers, body and answer", () => {
  const [post, get] = calls("shop", TRANSCRIPT);
  assert.deepEqual(post, {
    area: "shop", step: "a visitor posts, and the app answers", call: "http", method: "POST", url: "http://shop-<scope>.weft.localhost/items?a=1",
    to: "127.0.0.1:8080", from: "127.0.0.9", as: "ann", headers: { "content-type": "application/json" }, body: '{"n":1}', status: 201,
    answered: { "content-type": "application/json" }, text: '{\n "n": 1\n}\n\nafter an empty line',
  });
  assert.equal(get.url, "http://127.0.0.1:4700/healthz");
  assert.equal(get.text, undefined);
});
test("a command is read back as it was typed, with who ran it, its input and its exit code", () => {
  const [, , set, deploy, push] = calls("shop", TRANSCRIPT);
  assert.deepEqual(set, {
    area: "shop", step: "a command", call: "weft", command: "weft env set shop GREETING", as: "ann", env: { WEFT_API_URL: "http://127.0.0.1:4790" },
    input: 'hello "you"', exit: 5, text: "$ a line it printed\n= 0 is not its exit",
  });
  assert.deepEqual([deploy.call, deploy.tool, deploy.arguments, deploy.error, deploy.text], ["mcp", "deploy", { name: "shop" }, true, "no"]);
  assert.deepEqual([push.call, push.command, push.exit], ["command", "git push", 0]);
});
test("a command that its limit ended is read back with the signal, and what it printed alone", () => {
  const [hung] = calls("shop", "== a step\n$ weft logs shop --follow\n  a line\n  = SIGKILL (its limit of 4.5 s ended it)\n");
  assert.deepEqual([hung.exit, hung.text], ["SIGKILL", "a line"]);
});
test("a call made before the first step stands under the area's own name", () => {
  const [made, stepped] = calls("shop", "# An area\n$ weft whoami\n  ann\n  = 0\n\n== a step\n$ weft whoami\n  ann\n  = 0\n");
  assert.deepEqual([made.step, stepped.step], ["An area", "a step"]);
});
/** What `program` with `args` answers, and prints on either output. */
const ran = (program, ...args) => { const { status, stdout, stderr } = spawnSync("node", [program, ...args], { encoding: "utf8" }); return [status, stdout + stderr]; };
test("started through a link, or from a folder with a space in its name, it prints the calls as it does without", (t) => {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-calls-"));
  t.after(() => fs.rmSync(at, { recursive: true, force: true }));
  fs.symlinkSync(import.meta.dirname, path.join(at, "link"));
  fs.mkdirSync(path.join(at, "a b"));
  fs.copyFileSync(path.join(import.meta.dirname, "calls.mjs"), path.join(at, "a b/calls.mjs"));
  fs.writeFileSync(path.join(at, "shop.txt"), TRANSCRIPT);
  const lines = calls("shop", TRANSCRIPT).map((call) => `${JSON.stringify(call)}\n`).join("");
  for (const folder of ["link", "a b"]) assert.deepEqual(ran(path.join(at, folder, "calls.mjs"), at), [0, lines], folder);
});
test("imported by another program, it neither runs nor throws, whatever that one was started with", () => {
  const code = `import(${JSON.stringify(new URL("./calls.mjs", import.meta.url).href)}).then((it) => console.log(typeof it.calls))`;
  for (const args of [[], ["/nonexist"], [os.tmpdir()]]) assert.deepEqual(ran("-e", code, ...args), [0, "function\n"], args.join());
});
