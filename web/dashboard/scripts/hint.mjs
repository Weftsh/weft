// Tells the browser that all of what each page's HTML names is used as the page loads, so that it compiles it whole
// beside the page, while it still arrives, and not a function at a time as the page is drawn: 30 ms of a new tab's
// first draw (decision 0042, "Fast by construction"). A comment on the first line says so, which Chrome reads and others
// skip. The code a page fetches for later is left as it is. Run after `next build`, before the copies are made
// (compress.mjs).
//
// A browser keeps a script for a year under its name, which Next made from what was in it. So a script this changes gets
// a name of its own, or a browser that holds the old one would never see the hint, and whatever names it is rewritten.

import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const HINT = "//# allFunctionsCalledOnLoad\n";
/** What names a script: the pages, what the router fetches of them, and other scripts. */
const NAMES_SCRIPTS = /\.(html|txt|js|json)$/;

/** The scripts the pages under `out` name, but those only a browser without modules fetches. */
export function namedIn(out) {
  const pages = readdirSync(out, { recursive: true }).filter((name) => name.endsWith(".html"));
  const tags = pages.flatMap(
    (page) => readFileSync(join(out, page), "utf8").match(/<script\b[^>]*\bsrc="[^>]*>/g) ?? [],
  );
  return new Set(tags.filter((tag) => !/\bnoModule\b/i.test(tag)).map((tag) => /\bsrc="([^"]+)"/.exec(tag)[1]));
}

/** `text` with every script in `renamed`, old file name to new, under its new name. */
function rewritten(text, renamed) {
  let now = text;
  for (const [old, name] of renamed) now = now.replaceAll(old, name);
  return now;
}

/**
 * Puts the hint first in each of them, once, under a new name, and has everything under `out` name it so. A script that
 * names one of them changes with it, so it gets a new name too. Says how many carry the hint.
 */
export function hintAll(out) {
  const named = [...namedIn(out)].map((src) => join(out, src));
  if (named.length === 0) throw new Error(`no page in ${out} names a script: has Next changed how it writes them?`);
  const files = readdirSync(out, { recursive: true })
    .filter((name) => NAMES_SCRIPTS.test(name))
    .map((name) => join(out, name));
  const isChunk = (path) => path.endsWith(".js") && path.includes(join("_next", "static", "chunks"));
  const chunks = new Set([...files.filter(isChunk), ...named]);
  const texts = new Map(files.map((path) => [path, readFileSync(path, "utf8")]));

  // Those a changed one is named in, until no more are found; each is then named by what it holds in the end, which
  // needs the names of those it names first.
  const changed = new Set(named.filter((path) => !texts.get(path).startsWith(HINT)));
  const names = (path, other) => path !== other && texts.get(path).includes(basename(other));
  for (const found of changed)
    for (const path of chunks) if (!changed.has(path) && names(path, found)) changed.add(path);
  const renamed = new Map();
  const left = new Set(changed);
  while (left.size > 0) {
    const ready = [...left].filter((path) => ![...left].some((other) => names(path, other)));
    if (ready.length === 0) throw new Error(`scripts that name each other: ${[...left].join(", ")}`);
    for (const path of ready) {
      const hint = named.includes(path) && !texts.get(path).startsWith(HINT) ? HINT : "";
      const code = hint + rewritten(texts.get(path), renamed);
      const tag = createHash("sha256").update(code).digest("hex").slice(0, 8);
      const name = `${basename(path, ".js")}-${tag}.js`;
      writeFileSync(path, code);
      renameSync(path, join(dirname(path), name));
      renamed.set(basename(path), name);
      left.delete(path);
    }
  }
  for (const path of files) {
    if (changed.has(path)) continue;
    const now = rewritten(texts.get(path), renamed);
    if (now !== texts.get(path)) writeFileSync(path, now);
  }
  return named.length;
}

if (existsSync(process.argv[1] ?? "") && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log(`hinted ${hintAll(process.argv[2] ?? "out")} scripts that pages load with`);
}
