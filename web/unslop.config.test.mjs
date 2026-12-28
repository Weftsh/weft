// What a build writes is not read as the packages' own code (unslop.config.json). A test run that was killed left a
// built site in `site/.astro/`, and the lint then failed on a file nobody had touched: "site/src/tools/compose-to-weft/
// examples.ts:5 medium base/no-duplicate-code 26 lines repeat site/.astro/with-key-YvhPAg/_astro/compose-to-weft….js".

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const web = fileURLToPath(new URL(".", import.meta.url));

/** The same 40 lines wherever they stand: a script, and what a build made of it. */
const CODE = `export const services = [\n${Array.from({ length: 40 }, (_, n) => `  "service number ${n} of the example",\n`).join("")}];\n`;

/** The repeated code Unslop finds with this folder's settings when `copy` holds what `site/src/examples.ts` does. */
function repeated(copy) {
  const root = mkdtempSync(join(tmpdir(), "weft-unslop-"));
  try {
    cpSync(join(web, "unslop.config.json"), join(root, "unslop.config.json"));
    for (const file of ["site/src/examples.ts", copy]) {
      mkdirSync(dirname(join(root, file)), { recursive: true });
      writeFileSync(join(root, file), CODE);
    }
    const { stdout, stderr } = spawnSync(join(web, "node_modules/.bin/unslop"), ["check", root], { encoding: "utf8" });
    assert.match(stdout, /unslop check (passed|failed)/, `Unslop did not check: ${stdout}${stderr}`);
    return stdout.split("\n").filter((line) => line.includes("base/no-duplicate-code"));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("a site that a build left behind is not read as code", () => {
  assert.deepEqual(repeated("site/.astro/with-key-YvhPAg/_astro/examples.js"), []);
});

test("the dashboard's built pages are not read as code", () => {
  assert.deepEqual(repeated("dashboard/out/_next/examples.js"), []);
});

test("code that stands twice in the packages is still found", () => {
  assert.equal(repeated("site/src/again.ts").length, 1);
});
