// The lints that keep the page's frame from hiding what is too wide for it, and a long word from being told not to
// wrap (eslint.config.mjs): on the text that made each necessary, and on what they must leave alone.

import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { ESLint } from "eslint";

const web = fileURLToPath(new URL(".", import.meta.url));
const eslint = new ESLint({ cwd: web });

/** What the lint says of `element`, drawn by `file`, one of the dashboard's if none is named. */
async function said(element, file = "dashboard/src/session.tsx") {
  const text = `export const Frame = ({ wide }: { wide: string }) => ${element};\n`;
  const [result] = await eslint.lintText(text, { filePath: join(web, file) });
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

test("nothing switches the page's own wrapping off again", async () => {
  for (const [element, file] of [
    ['<p className="break-words text-muted-foreground">{wide}</p>', "dashboard/src/webhooks.tsx"],
    ['<li className="break-words">{wide}</li>', "dashboard/src/import-vercel.tsx"],
    ['<div className="grid min-w-0 grid-cols-1 gap-1 break-words">{wide}</div>', "dashboard/src/deployments.tsx"],
    ["<p className={`sm:break-words ${wide}`}>{wide}</p>", "dashboard/src/plan.tsx"],
    ['<p className="break-words">{wide}</p>', "ui/src/notice.tsx"],
  ]) {
    const [message, ...more] = await said(element, file);
    assert.match(message ?? "", /overflow-wrap: anywhere.*wrap-break-word/i, element);
    assert.deepEqual(more, [], element);
  }
});

test("a narrow column may keep its ordinary words whole", async () => {
  for (const element of [
    '<table className="wrap-break-word">{wide}</table>',
    '<p className="break-all">{wide}</p>',
    '<p className="wrap-anywhere">{wide}</p>',
  ]) {
    assert.deepEqual(await said(element), [], element);
  }
});
