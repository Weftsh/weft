// What a signed-in member waits for in the dashboard, over a throttled link (decision 0042, "Fast by
// construction"): the projects page opened, a project opened from it, another tab, and back to the projects; then the
// servers page opened by its address, reloaded, and opened in a new tab. All of it twice, the second time on pages
// seen before. Each is timed from the click (or the address typed) to what the person came for being on screen, and
// the dashboard is given a second to be idle between steps, as a person reading would.
// `node web/dashboard/scripts/flow-timing.mjs [base] [login] [slow]` against a control plane signed in through
// the e2e stack's GitHub stand-in, with `login` a member and at least one project and one server.

import { signedIn } from "./signed-in.mjs";

const base = process.argv[2] ?? "http://127.0.0.1:4700";
const login = process.argv[3] ?? "octocat";
const link = process.argv[4] === "slow" ? { mbps: 1.6, latency: 150 } : { mbps: 9, latency: 60 };

const { browser, page } = await signedIn(base, login);

/** Holds a tab to the link: the browser throttles each on its own. */
async function throttle(tab) {
  const cdp = await tab.context().newCDPSession(tab);
  await cdp.send("Network.enable");
  await cdp.send("Network.emulateNetworkConditions", {
    offline: false,
    latency: link.latency,
    downloadThroughput: (link.mbps * 1e6) / 8,
    uploadThroughput: (link.mbps * 1e6) / 16,
  });
}
await throttle(page);

/**
 * Waits, checking every frame, until `tab` has on screen what was asked for: a list by its label, or a heading by
 * its text with its section's answer drawn (nothing in it still `aria-busy`).
 */
function onScreen(tab, { list, heading }) {
  return tab.waitForFunction(
    ({ list, heading }) => {
      if (list) return document.querySelector(`ul[aria-label="${list}"]`) !== null;
      const found = [...document.querySelectorAll("h1, h2, h3")].find((h) => h.textContent?.trim() === heading);
      const section = found?.closest("section") ?? found?.parentElement;
      return section !== undefined && section !== null && section.querySelector('[aria-busy="true"]') === null;
    },
    { list, heading },
    { polling: "raf" },
  );
}

async function timed(what, act, shown, tab = page) {
  await tab.waitForTimeout(1000);
  const started = performance.now();
  await act();
  await onScreen(tab, shown);
  console.log(`${what}: ${Math.round(performance.now() - started)} ms`);
}

console.log(`signed in as ${login}, over ${link.mbps} Mbps with ${link.latency} ms round trips`);
const projects = { list: "Projects" };
const servers = { list: "Servers" };
for (let round = 1; round <= 2; round += 1) {
  await timed("projects page, opened", () => page.goto(`${base}/`, { waitUntil: "commit" }), projects);
  const first = page.getByRole("list", { name: "Projects" }).getByRole("link").first();
  await timed("a project, from the list", () => first.click({ noWaitAfter: true }), { heading: "Deployments" });
  const variables = page.getByRole("link", { name: "Variables", exact: true });
  await timed("its variables tab", () => variables.click({ noWaitAfter: true }), { heading: "Variables" });
  const back = page.getByRole("link", { name: "← Projects" });
  await timed("back to the projects", () => back.click({ noWaitAfter: true }), projects);
  const byAddress = (tab) => () => tab.goto(`${base}/servers/`, { waitUntil: "commit" });
  await timed("servers page, opened", byAddress(page), servers);
  await timed("servers page, reloaded", () => page.reload({ waitUntil: "commit" }), servers);
  const beside = await page.context().newPage();
  await throttle(beside);
  await timed("servers page, in a new tab", byAddress(beside), servers, beside);
  await beside.close();
}
await browser.close();
