// What a step writes down is the same whatever runs beside it: node --test tools/walk/*.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";

/** The transcript of one step that runs `body`, in a process of its own: an area ends its process. */
function transcript(body) {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-transcript-"));
  try {
    execFileSync(process.execPath, ["--no-warnings", "--input-type=module", "-e", `
      import { area, done, quietly, step, together, write } from ${JSON.stringify(new URL("./transcript.mjs", import.meta.url).href)};
      const turn = () => new Promise((yes) => setImmediate(yes));
      area("one", "One");
      await step("a step", async () => { ${body} });
      done();`], { env: { ...process.env, WALK_OUT: out, WEFT_E2E: out }, stdio: "pipe" });
    return fs.readFileSync(path.join(out, "raw/one.txt"), "utf8").split("\n").slice(3, -2);
  } finally {
    fs.rmSync(out, { recursive: true, force: true });
  }
}

test("writes down what is done beside something quiet", () => {
  const body = `
    let end = false;
    const asking = (async () => { while (!end) await quietly(async () => { write("asked again"); await turn(); }); })();
    write("a deploy");
    await turn();
    write("its answer");
    end = true;
    await asking;
    write("after");`;
  assert.deepEqual(transcript(body), ["a deploy", "its answer", "after"]);
});

test("writes nothing of what is quiet, however deep, nor of several quiet at once", () => {
  const body = `
    await quietly(async () => { await quietly(turn); await turn(); write("quiet still"); });
    await together([async () => write("first"), () => quietly(async () => write("second")), async () => write("third")]);`;
  assert.deepEqual(transcript(body), ["first", "third"]);
});
