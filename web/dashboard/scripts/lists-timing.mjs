// How long the lists of projects and servers take while servers call in (decision 0042, "Fast by construction"): each is
// asked for every three seconds, for three minutes unless told otherwise, so that the seconds in which every production
// is checked, once a minute, are among them. Says the lowest, the median and the highest in milliseconds with what their
// `Server-Timing` says, each that took longer than its aim, and each server of `login`'s team that did not read online:
// another team's are not in the list, and take a run of their own.
// `node web/dashboard/scripts/lists-timing.mjs [base] [login] [seconds]`, as `api-timing.mjs` beside it.

import { durations } from "./server-timing.mjs";
import { signedIn } from "./signed-in.mjs";

const EVERY_MS = 3_000;
const AIM_MS = 400;
const base = (process.argv[2] ?? "http://127.0.0.1:4700").replace(/\/$/, "");
const login = process.argv[3] ?? "octocat";
const until = Date.now() + Number(process.argv[4] ?? 180) * 1000;

const { browser, page } = await signedIn(base, login);
const cookie = (await page.context().cookies(base)).map((kept) => `${kept.name}=${kept.value}`).join("; ");
await browser.close();
// Opens the connection the rest are made on.
await (await fetch(`${base}/healthz`)).arrayBuffer();

const took = { "/v1/projects": [], "/v1/servers": [] };
const away = new Set();
while (Date.now() < until) {
  const next = Date.now() + EVERY_MS;
  for (const [path, all] of Object.entries(took)) {
    const started = performance.now();
    const answer = await fetch(base + path, { headers: { cookie } });
    const listed = await answer.json();
    const ms = performance.now() - started;
    if (!answer.ok) throw new Error(`${path} answered ${answer.status}`);
    const { db, total } = durations(answer.headers.get("server-timing"));
    all.push({ ms, db, total });
    const at = new Date().toISOString();
    if (ms > AIM_MS) console.log(`${at} ${path} took ${Math.round(ms)} ms: total ${total}, db ${db}`);
    if (path !== "/v1/servers") continue;
    for (const { id, status } of listed.filter((one) => one.status !== "online")) {
      away.add(id);
      console.log(`${at} ${id} reads ${status}`);
    }
  }
  await new Promise((done) => setTimeout(done, Math.max(0, next - Date.now())));
}

for (const [path, all] of Object.entries(took)) {
  const said = ["ms", "total", "db"].map((what) => {
    const sorted = all.map((one) => one[what]).sort((a, b) => a - b);
    const [lowest, median, highest] = [0, Math.floor(sorted.length / 2), sorted.length - 1].map((i) => sorted[i]);
    return `${what} ${Math.round(lowest)}, ${Math.round(median)}, ${Math.round(highest)}`;
  });
  const over = all.filter((one) => one.ms > AIM_MS).length;
  console.log(`${path}: ${all.length} times, lowest, median and highest ${said.join("; ")}; ${over} over ${AIM_MS} ms`);
}
console.log(`servers of ${login}'s team that did not read online at some moment: ${away.size}`);
