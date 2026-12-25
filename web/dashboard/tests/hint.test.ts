// Which scripts of the build are compiled whole as they arrive (scripts/hint.mjs): those a page's HTML names. A browser
// keeps a script for a year under its name, so one with other bytes has another name.

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test, type TestContext } from "node:test";

import { HINT, hintAll } from "../scripts/hint.mjs";

const CHUNKS = "_next/static/chunks";
const script = (name: string, more = "") => `<script src="/${CHUNKS}/${name}.js"${more}></script>`;

/** A build of these files, and what it holds after: each file by its name. */
function build(t: TestContext, files: Record<string, string>) {
  const out = mkdtempSync(join(tmpdir(), "weft-hint-"));
  t.after(() => rmSync(out, { recursive: true }));
  for (const folder of [CHUNKS, "servers"]) mkdirSync(join(out, folder), { recursive: true });
  for (const [name, text] of Object.entries(files)) writeFileSync(join(out, name), text);
  const all = () => {
    const names = readdirSync(out, { recursive: true, withFileTypes: true }).filter((one) => one.isFile());
    return names.map((one) => join(one.parentPath, one.name).slice(out.length + 1)).sort();
  };
  const text = (name: string) => readFileSync(join(out, name), "utf8");
  /** The one script whose name now begins with this. */
  const chunk = (name: string) => {
    const found = all().filter((path) => path.startsWith(`${CHUNKS}/${name}`));
    assert.equal(found.length, 1, `${name}: ${found.join(", ")}`);
    return { name: found[0]!.slice(CHUNKS.length + 1), code: text(found[0]!) };
  };
  return { out, all, text, chunk };
}

const BUILD = {
  "index.html": `${script("both", ' async=""')}<script>inline("${CHUNKS}/both.js")</script>${script("old", ' noModule=""')}`,
  "servers/index.html": `${script("both")}${script("servers")}`,
  "servers/index.txt": `I[1,["/${CHUNKS}/both.js","/${CHUNKS}/servers.js"]]`,
  [`${CHUNKS}/both.js`]: "code()",
  [`${CHUNKS}/servers.js`]: "code()",
  [`${CHUNKS}/old.js`]: "code()",
  [`${CHUNKS}/later.js`]: "code()",
};

test("what a page's HTML names carries the hint on its first line, once, and nothing else does", (t) => {
  const { out, all, chunk } = build(t, BUILD);
  assert.equal(hintAll(out), 2);
  assert.deepEqual([chunk("both").code, chunk("servers").code], [`${HINT}code()`, `${HINT}code()`]);
  assert.deepEqual(
    [chunk("old"), chunk("later")].map((one) => [one.name, one.code]),
    [
      ["old.js", "code()"],
      ["later.js", "code()"],
    ],
  );
  const once = all();
  assert.equal(hintAll(out), 2);
  assert.deepEqual([all(), chunk("both").code], [once, `${HINT}code()`], "run again, it changes nothing");
});

test("a script that got the hint has a name no browser holds it under without, and all that named it names that", (t) => {
  const { out, text, chunk } = build(t, BUILD);
  hintAll(out);
  const [both, servers] = [chunk("both").name, chunk("servers").name];
  assert.match(both, /^both-[0-9a-f]{8}\.js$/);
  assert.match(servers, /^servers-[0-9a-f]{8}\.js$/);
  assert.ok(text("index.html").includes(`src="/${CHUNKS}/${both}"`));
  assert.ok(text("index.html").includes(`inline("${CHUNKS}/${both}")`));
  assert.equal(text("servers/index.txt"), `I[1,["/${CHUNKS}/${both}","/${CHUNKS}/${servers}"]]`);
});

test("a script fetched later that names a hinted one is changed by it, and gets a new name too, as does what names that", (t) => {
  const { out, chunk } = build(t, {
    ...BUILD,
    [`${CHUNKS}/later.js`]: `load("static/chunks/servers.js")`,
    [`${CHUNKS}/both.js`]: `load("static/chunks/later.js")`,
  });
  hintAll(out);
  const later = chunk("later");
  assert.match(later.name, /^later-[0-9a-f]{8}\.js$/);
  assert.equal(later.code, `load("static/chunks/${chunk("servers").name}")`);
  assert.equal(chunk("both").code, `${HINT}load("static/chunks/${later.name}")`);
});

test("a build whose pages name no script is refused, not left without the hint", (t) => {
  const { out } = build(t, { "index.html": "<p>nothing</p>" });
  assert.throws(() => hintAll(out), /names a script/);
});
