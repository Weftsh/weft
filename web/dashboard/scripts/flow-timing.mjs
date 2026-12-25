// What a signed-in member waits for in the dashboard, over a throttled link (decision 0042, "Fast by
// construction"): the projects page opened, a project opened from it, another tab, and back to the projects; then the
// servers page opened by its address, reloaded, and opened in a new tab. All of it twice, the second time on pages
// seen before. Each is timed from the click (or the address typed) to what the person came for being on screen, and
// the dashboard is given a second to be idle between steps, as a person reading would. For the servers page it also says
// what the page itself takes, whatever the link: how much of that came after the last byte of its HTML, and of the scripts
// that HTML names, and when after its HTML its title was drawn. The first time it is a page never seen, and then one seen.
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

/** Has every page opened in `tab` note the first frame that has its title, and the first that has the servers. The page's
 * own marks: what asks from outside begins to look once the page is there, and found those of a reload 10 ms late. */
const notesFrames = (tab) =>
  tab.addInitScript(() => {
    const look = () => {
      if (document.querySelector("h1")?.checkVisibility()) window.titleDrawn ??= performance.now();
      if (document.querySelector('ul[aria-label="Servers"]')) window.serversDrawn = performance.now();
      else requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  });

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
      return section && section.querySelector('[aria-busy="true"]') === null;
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
  console.log(`${what}: ${Math.round(performance.now() - started)} ms${shown.title ? await ofThePage(tab) : ""}`);
}

/** What of the servers page, opened by its address, was the page's own doing. */
async function ofThePage(tab) {
  const { html, scripts, title, at } = await tab.evaluate(() => {
    const [page] = performance.getEntriesByType("navigation");
    // Those the browser met in the HTML: what the page fetches for later comes after it is drawn.
    const named = performance.getEntriesByType("resource").filter((one) => one.name.endsWith(".js"));
    const met = named.filter((one) => one.startTime < page.domInteractive).map((one) => one.responseEnd);
    const { titleDrawn: title, serversDrawn: at } = window;
    return { html: page.responseEnd, scripts: Math.max(page.responseEnd, ...met), title, at };
  });
  const after = (since, then) => `${Math.max(0, Math.round(then - since))} ms`;
  return `, ${after(html, at)} of it after the page's HTML and ${after(scripts, at)} after its scripts; its title ${after(html, title)} after the HTML`;
}

await notesFrames(page);

console.log(`signed in as ${login}, over ${link.mbps} Mbps with ${link.latency} ms round trips`);
const projects = { list: "Projects" };
const servers = { list: "Servers", title: true };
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
  await notesFrames(beside);
  await timed("servers page, in a new tab", byAddress(beside), servers, beside);
  await beside.close();
}
await browser.close();
