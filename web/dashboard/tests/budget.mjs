// What a first visit to each page downloads in JavaScript, gzipped, held to a budget (decision 0042, "Fast by
// construction"). Lower the budget when a change makes the dashboard smaller; raising it is a decision, said why
// in the commit that does it. Run after `pnpm build`. Next's `noModule` polyfills are left out: only a browser without
// JavaScript modules fetches them, and the dashboard's browsers all have them.

import { readFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

const BUDGET_KB = 175;
const PAGES = [
  "out/index.html",
  "out/project/index.html",
  "out/servers/index.html",
  "out/networks/index.html",
  "out/marketplace/index.html",
  "out/team/index.html",
];

let failed = false;
for (const page of PAGES) {
  const html = readFileSync(page, "utf8");
  const tags = [...html.matchAll(/<script[^>]*\bsrc="([^"]+)"[^>]*>/g)].filter((m) => !/\bnoModule\b/i.test(m[0]));
  const scripts = new Set(tags.map((m) => m[1]));
  const bytes = [...scripts].reduce((sum, src) => sum + gzipSync(readFileSync(`out${src}`)).length, 0);
  const kb = Math.round(bytes / 1024);
  console.log(`${page}: ${kb} KB of JavaScript, gzipped, in ${scripts.size} files (budget ${BUDGET_KB} KB)`);
  if (kb > BUDGET_KB) failed = true;
}
if (failed) {
  console.error("over the budget: find what grew (`pnpm build` lists each route's size) before raising it");
  process.exit(1);
}
