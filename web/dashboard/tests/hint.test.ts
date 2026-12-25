// Which scripts of the build are compiled whole as they arrive (scripts/hint.mjs): those a page's HTML names.

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { HINT, hintAll } from "../scripts/hint.mjs";

test("what a page's HTML names carries the hint on its first line, once, and nothing else does", (t) => {
  const out = mkdtempSync(join(tmpdir(), "weft-hint-"));
  t.after(() => rmSync(out, { recursive: true }));
  mkdirSync(join(out, "servers"));
  for (const name of ["both", "servers-only", "old-browsers", "later"])
    writeFileSync(join(out, `${name}.js`), "code()");
  const both = '<script src="/both.js" async=""></script><script>inline()</script>';
  writeFileSync(join(out, "index.html"), `${both}<script src="/old-browsers.js" noModule=""></script>`);
  writeFileSync(join(out, "servers", "index.html"), `${both}<script async="" src="/servers-only.js"></script>`);
  const code = (name: string) => readFileSync(join(out, `${name}.js`), "utf8");
  for (const run of ["first", "again"]) {
    assert.equal(hintAll(out), 2, run);
    assert.deepEqual([code("both"), code("servers-only")], [`${HINT}code()`, `${HINT}code()`], run);
    assert.deepEqual([code("old-browsers"), code("later")], ["code()", "code()"], run);
  }
});

test("a build whose pages name no script is refused, not left without the hint", (t) => {
  const out = mkdtempSync(join(tmpdir(), "weft-hint-"));
  t.after(() => rmSync(out, { recursive: true }));
  writeFileSync(join(out, "index.html"), "<p>nothing</p>");
  assert.throws(() => hintAll(out), /names a script/);
});
