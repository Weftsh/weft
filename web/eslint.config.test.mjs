// The lint that keeps the page's frame from hiding what is too wide for it (eslint.config.mjs): on the text that
// made it necessary, and on what it must leave alone.

import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { ESLint } from "eslint";

const web = fileURLToPath(new URL(".", import.meta.url));
const eslint = new ESLint({ cwd: web });

/** What the lint says of `element`, drawn by a file of the dashboard. */
async function said(element) {
  const text = `export const Frame = ({ wide }: { wide: string }) => ${element};\n`;
  const [result] = await eslint.lintText(text, { filePath: join(web, "dashboard/src/session.tsx") });
  return (result?.messages ?? []).filter((m) => m.ruleId === "no-restricted-syntax").map((m) => m.message);
}

test("the frame of a page may not hide what is too wide for it", async () => {
  for (const element of [
    '<main className="mx-auto max-w-5xl overflow-x-clip px-4 py-8">{wide}</main>',
    '<main className="overflow-x-hidden">{wide}</main>',
    '<body className="min-h-dvh sm:overflow-x-hidden">{wide}</body>',
    '<html className="overflow-hidden">{wide}</html>',
    "<main className={`overflow-x-clip ${wide}`}>{wide}</main>",
    '<main className={wide ? "overflow-clip" : ""}>{wide}</main>',
  ]) {
    const [message, ...more] = await said(element);
    assert.match(message ?? "", /hides from the scenarios what is too wide.*make the content fit/i, element);
    assert.deepEqual(more, [], element);
  }
});

test("what scrolls or is cut off inside the page is left alone", async () => {
  for (const element of [
    '<main className="mx-auto max-w-5xl px-4 py-8">{wide}</main>',
    '<main className="overflow-x-auto">{wide}</main>',
    '<main><p className="overflow-hidden text-ellipsis">{wide}</p></main>',
    '<nav className="overflow-x-clip">{wide}</nav>',
  ]) {
    assert.deepEqual(await said(element), [], element);
  }
});
