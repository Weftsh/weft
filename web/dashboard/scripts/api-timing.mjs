// How long the API takes over each call a dashboard page makes when it opens (#398): every page and every tab of one
// is opened once in a browser, to see what it asks for; then each of those calls is made four times, one after
// another, and the lowest and highest are printed, in milliseconds. `/healthz`, which reads nothing, is the floor.
// `node web/dashboard/scripts/api-timing.mjs [base] [login]` against a control plane signed in through the e2e stack's
// GitHub stand-in, with `login` a member and at least one project. `WEFT_E2E_DATABASE_DELAY_MS=70 tools/e2e/up.sh`
// starts one whose database is as far away as production's.

import * as links from "../src/links.ts";
import { durations } from "./server-timing.mjs";
import { signedIn } from "./signed-in.mjs";

const TIMES = 4;
const base = (process.argv[2] ?? "http://127.0.0.1:4700").replace(/\/$/, "");
const login = process.argv[3] ?? "octocat";

const { browser, page } = await signedIn(base, login);
const project = await page.getByRole("list", { name: "Projects" }).getByRole("link").first().getAttribute("href");
const name = new URL(project, base).searchParams.get("name");
const pages = [
  "/",
  links.SERVERS_HREF,
  links.NETWORKS_HREF,
  links.MARKETPLACE_HREF,
  ...links.TABS.map((tab) => links.projectHref(name, tab.id)),
  ...links.TEAM_TABS.map((tab) => links.teamHref(tab.id)),
];

// Each call by its path, with the first query it was asked with: a log's or a metric's changes with the time.
const calls = new Map([["/healthz", "/healthz"]]);
page.on("request", (request) => {
  const url = new URL(request.url());
  if (request.method() !== "GET" || url.origin !== new URL(base).origin || !url.pathname.startsWith("/v1/")) return;
  if (!calls.has(url.pathname)) calls.set(url.pathname, url.pathname + url.search);
});
for (const path of pages) await page.goto(base + path, { waitUntil: "networkidle" });
const cookie = (await page.context().cookies(base)).map((kept) => `${kept.name}=${kept.value}`).join("; ");
await browser.close();

// Opens the connection the rest are made on, so that no call is timed with it.
await (await fetch(`${base}/healthz`)).arrayBuffer();

const range = (all) => `${Math.round(Math.min(...all))}–${Math.round(Math.max(...all))}`;
const rows = [["call", "lowest", "highest", "Server-Timing"]];
for (const [path, asked] of calls) {
  const took = [];
  const said = {};
  let refused = "";
  for (let time = 0; time < TIMES; time += 1) {
    const started = performance.now();
    const answer = await fetch(base + asked, { headers: { cookie } });
    await answer.arrayBuffer();
    took.push(performance.now() - started);
    if (!answer.ok) refused = ` (answered ${answer.status})`;
    for (const [what, ms] of Object.entries(durations(answer.headers.get("server-timing"))))
      (said[what] ??= []).push(ms);
  }
  const parts = Object.entries(said).map(([what, all]) => `${what} ${range(all)}`);
  rows.push([path + refused, Math.min(...took).toFixed(1), Math.max(...took).toFixed(1), parts.join(", ") || "none"]);
}

console.log(`signed in as ${login}: ${calls.size - 1} calls of ${pages.length} pages, ${TIMES} times each, in ms`);
const wide = rows[0].map((_, column) => Math.max(...rows.map((row) => row[column].length)));
for (const [call, lowest, highest, parts] of rows) {
  console.log(`${call.padEnd(wide[0])}  ${lowest.padStart(wide[1])}  ${highest.padStart(wide[2])}  ${parts}`);
}
