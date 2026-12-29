// The PRD's gates for weft.sh, on every page, as a phone on a slow network sees it (Lighthouse's mobile
// defaults: a mid-range phone, throttled 4G): performance and accessibility at least 95, the largest
// contentful paint under 1.5 s. `node tests/lighthouse.mjs` after `astro build`; `CHROME_PATH` picks Chrome.
//
// Each page is judged on the median of three runs, as Lighthouse advises: on a shared CI runner one run's
// performance score can swing by ten points with nothing changed (it scored a page 89 once and 100 on every
// other run). The third run is made only when the first two disagree, since two that agree decide the median.
// Each line names every run's LCP and Lighthouse's benchmark of this machine's CPU as the run began: the LCP is
// simulated from the CPU time observed, so a machine busy with something else reads slower (the home page, 840 ms
// here alone, read 1504 ms just after the Rust tests and the dashboard's features had run), and a miss says which.
// Each page comes in two pieces, its content a tenth of a second after its head (see serve.mjs): a page that
// paints its header before its content read 1653 ms on /pricing where it reads 760 ms painted whole.
//
// Chrome now and then stamps a page's largest paint 1 µs after its first when they are the same paint (one frame's
// presentation time, rounded two ways), and Lighthouse's simulation then takes the largest paint for a later one and
// counts every request that ended before it: /move-from-vercel read 1653 ms in exactly the 3 runs of 14 whose stamps
// were 1 µs apart, and 760 to 820 ms in the 11 whose stamps matched. Such a run's largest paint is its first, as
// simulated; its LCP is marked `*`.
//
// `WEFT_LIGHTHOUSE_PAGES` (comma-separated) judges only those of the pages below: the gate passes the pages a change
// can move, as a change to a guide alone moves only the page it is rendered at (`xtask/src/site.rs`).

import { launch } from "chrome-launcher";
import lighthouse from "lighthouse";
import { serve } from "./serve.mjs";

const EVERY = [
  "/",
  "/pricing",
  "/marketplace",
  "/move-from-vercel",
  "/starter",
  "/server-hygiene",
  "/docs",
  "/docs/quick-start",
  "/docs/guide",
  "/docs/self-hosting",
];
const asked = process.env.WEFT_LIGHTHOUSE_PAGES?.split(",").filter(Boolean);
const unknown = (asked ?? []).filter((path) => !EVERY.includes(path));
if (asked?.length === 0 || unknown.length > 0) {
  console.error(`WEFT_LIGHTHOUSE_PAGES names no page this gate judges: ${unknown.join(", ") || "none"}`);
  process.exit(1);
}
const PAGES = asked ?? EVERY;
const MIN_SCORE = 0.95;
const MAX_LCP_MS = 1500;
const PORT = 4411;
const RUNS = 3;

/** Whether one run meets every bar. */
const meets = (run) => run.performance >= MIN_SCORE && run.accessibility >= MIN_SCORE && run.lcp < MAX_LCP_MS;

const median = (values) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)];

/** Measures one page, says what it read, and adds to `failures` each bar it misses. */
async function judge(path) {
  const runs = [];
  while (runs.length < RUNS && !(runs.length === 2 && meets(runs[0]) === meets(runs[1]))) {
    const result = await lighthouse(`http://127.0.0.1:${PORT}${path}`, {
      port: chrome.port,
      output: "json",
      logLevel: "error",
      onlyCategories: ["performance", "accessibility"],
      disableFullPageScreenshot: true,
    });
    const { categories, audits } = result.lhr;
    const number = (id) => audits[id]?.numericValue ?? Infinity;
    const observed = audits.metrics?.details?.items?.[0] ?? {};
    const samePaint = observed.observedLargestContentfulPaintTs - observed.observedFirstContentfulPaintTs <= 1;
    runs.push({
      performance: categories.performance.score ?? 0,
      accessibility: categories.accessibility.score ?? 0,
      lcp: samePaint ? number("first-contentful-paint") : number("largest-contentful-paint"),
      samePaint: samePaint && number("largest-contentful-paint") !== number("first-contentful-paint"),
      tbt: number("total-blocking-time"),
      cls: number("cumulative-layout-shift"),
      cpu: result.lhr.environment?.benchmarkIndex ?? 0,
    });
  }
  const of = (key) => median(runs.map((r) => r[key]));
  const [performance, accessibility, lcp] = [of("performance"), of("accessibility"), of("lcp")];
  const each = (key, scale = 1) => runs.map((r) => Math.round(r[key] * scale)).join("/");
  const lcps = runs.map((r) => `${Math.round(r.lcp)}${r.samePaint ? "*" : ""}`).join("/");
  console.log(
    `${path.padEnd(18)} performance ${Math.round(performance * 100)} (${each("performance", 100)})  accessibility ${Math.round(accessibility * 100)}  LCP ${Math.round(lcp)} ms (${lcps})  TBT ${Math.round(of("tbt"))} ms  CLS ${of("cls").toFixed(3)}  CPU benchmark ${each("cpu")}`,
  );
  if (performance < MIN_SCORE) failures.push(`${path}: performance ${Math.round(performance * 100)} < 95`);
  if (accessibility < MIN_SCORE) failures.push(`${path}: accessibility ${Math.round(accessibility * 100)} < 95`);
  if (lcp >= MAX_LCP_MS) failures.push(`${path}: LCP ${Math.round(lcp)} ms, not under ${MAX_LCP_MS} ms`);
}

const server = await serve(PORT, { split: true });
const chrome = await launch({ chromeFlags: ["--headless=new", "--no-sandbox", "--disable-gpu"] });
const failures = [];
try {
  for (const path of PAGES) {
    // What cannot be measured is that page's failure: the others are judged and said all the same.
    await judge(path).catch((error) => failures.push(`${path}: could not be measured: ${error.message}`));
  }
} finally {
  await chrome.kill();
  server.close();
}
if (failures.length > 0) {
  console.error(`\n${failures.join("\n")}`);
  process.exit(1);
}
