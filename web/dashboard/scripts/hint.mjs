// Tells the browser that all of what each page's HTML names is used as the page loads, so that it compiles it whole
// beside the page, while it still arrives, and not a function at a time as the page is drawn: 30 ms of a new tab's
// first draw (decision 0042, "Fast by construction"). A comment on the first line says so, which Chrome reads and others
// skip. The code a page fetches for later is left as it is. Run after `next build`, before the copies are made
// (compress.mjs).

import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const HINT = "//# allFunctionsCalledOnLoad\n";

/** The scripts the pages under `out` name, but those only a browser without modules fetches. */
export function namedIn(out) {
  const pages = readdirSync(out, { recursive: true }).filter((name) => name.endsWith(".html"));
  const tags = pages.flatMap(
    (page) => readFileSync(join(out, page), "utf8").match(/<script\b[^>]*\bsrc="[^>]*>/g) ?? [],
  );
  return new Set(tags.filter((tag) => !/\bnoModule\b/i.test(tag)).map((tag) => /\bsrc="([^"]+)"/.exec(tag)[1]));
}

/** Puts the hint first in each of them, once. Says how many there are. */
export function hintAll(out) {
  const named = namedIn(out);
  if (named.size === 0) throw new Error(`no page in ${out} names a script: has Next changed how it writes them?`);
  for (const src of named) {
    const path = join(out, src);
    const code = readFileSync(path, "utf8");
    if (!code.startsWith(HINT)) writeFileSync(path, HINT + code);
  }
  return named.size;
}

if (existsSync(process.argv[1] ?? "") && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log(`hinted ${hintAll(process.argv[2] ?? "out")} scripts that pages load with`);
}
