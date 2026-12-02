// The PRD's gates for weft.sh, on every page, as a phone on a slow network sees it (Lighthouse's mobile
// defaults: a mid-range phone, throttled 4G): performance and accessibility at least 95, the largest
// contentful paint under 1.5 s. `node tests/lighthouse.mjs` after `astro build`; `CHROME_PATH` picks Chrome.

import { launch } from "chrome-launcher";
import lighthouse from "lighthouse";
import { serve } from "./serve.mjs";

const PAGES = ["/", "/pricing", "/move-from-vercel"];
const MIN_SCORE = 0.95;
const MAX_LCP_MS = 1500;
const PORT = 4411;

const server = await serve(PORT);
const chrome = await launch({ chromeFlags: ["--headless=new", "--no-sandbox", "--disable-gpu"] });
const failures = [];
try {
  for (const path of PAGES) {
    const result = await lighthouse(`http://127.0.0.1:${PORT}${path}`, {
      port: chrome.port,
      output: "json",
      logLevel: "error",
      onlyCategories: ["performance", "accessibility"],
    });
    const { categories, audits } = result.lhr;
    const performance = categories.performance.score ?? 0;
    const accessibility = categories.accessibility.score ?? 0;
    const lcp = audits["largest-contentful-paint"].numericValue ?? Infinity;
    console.log(
      `${path.padEnd(18)} performance ${Math.round(performance * 100)}  accessibility ${Math.round(accessibility * 100)}  LCP ${Math.round(lcp)} ms`,
    );
    if (performance < MIN_SCORE) failures.push(`${path}: performance ${Math.round(performance * 100)} < 95`);
    if (accessibility < MIN_SCORE) failures.push(`${path}: accessibility ${Math.round(accessibility * 100)} < 95`);
    if (lcp >= MAX_LCP_MS) failures.push(`${path}: LCP ${Math.round(lcp)} ms, not under ${MAX_LCP_MS} ms`);
  }
} finally {
  await chrome.kill();
  server.close();
}
if (failures.length > 0) {
  console.error(`\n${failures.join("\n")}`);
  process.exit(1);
}
