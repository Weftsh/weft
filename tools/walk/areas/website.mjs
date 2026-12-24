// The marketing site as its own tests serve it, its tools asking this stack's control plane.
// Covers: web/site web/site/tests/serve.mjs bins/control-plane/src/http/tools
// Covers: crates/contracts/src/site_marketplace_catalog skills/weft/{SKILL.md,reference.md}
import fs from "node:fs";
import { spawn } from "node:child_process";
import { area, ask, check, CP, done, E, equal, includes, step, TREE, until, write, titled, together } from "../lib.mjs";
import { close, person, settled, shot, sideways, words } from "../browser.mjs";
import { every } from "../press.mjs";

area("website", "weft.sh, the marketing site", { told: true });
const PORT = 4789;
const AT = `http://127.0.0.1:${PORT}`;
const served = spawn("node", ["--no-warnings", "--experimental-strip-types", "tests/serve.mjs"], { cwd: `${TREE}/web/site`, env: { ...process.env, PORT: String(PORT), WEFT_TOOLS_ORIGIN: CP }, stdio: "ignore" });
fs.writeFileSync(`${E}/walk/pids/website`, String(served.pid));
process.on("exit", () => served.kill());
/** Every page the site was built with. */
const PAGES = fs
  .readdirSync(`${TREE}/web/site/dist`, { recursive: true })
  .filter((name) => name.endsWith("index.html"))
  .map((name) => `/${name.replace(/\/?index\.html$/, "")}`)
  .sort();
/** Analytics goes to PostHog, which nothing here reaches; what the site itself asked for must all have worked. */
const own = (page) => page.met.filter((m) => !/posthog|fonts\.g|cal\.com|ERR_NAME_NOT_RESOLVED|ERR_INTERNET|ERR_CONNECTION/i.test(m));

/** What came, in short: a page by its title, anything else by its first line. */
const short = (text, answer) => (/html/.test(answer.headers["content-type"]) ? titled(text) : /^(text|application\/(xml|json))/.test(answer.headers["content-type"]) ? text.split("\n")[0].slice(0, 200) : answer.headers["content-type"]);
await step("every page answers, and what programs read is there", async () => {
  await until("the site to answer", async () => (await ask(`${AT}/`)).status === 200, { timeout: 15_000, every: 100 });
  check(served.exitCode === null, `the site did not start: something else holds port ${PORT}`);
  for (const at of PAGES) equal((await ask(`${AT}${at}`, { short })).status, 200, at);
  const llms = await ask(`${AT}/llms.txt`, { short });
  includes(llms.text, "/api/tools/vercel-savings");
  for (const at of ["/badge.svg", "/robots.txt", "/sitemap-index.xml", "/og.png"]) equal((await ask(`${AT}${at}`, { short })).status, 200, at);
  const referral = await ask(`${AT}/r/abc123`);
  equal([referral.status, referral.headers.location], [302, "/?ref=abc123"], "a referral link");
});
await step("every page looks right at 1280 and 375: no console error, no failed request, nothing scrolling sideways", async () => {
  const faults = [];
  await Promise.all([[1280, 900], [375, 800]].map(async ([width, height]) => {
    const page = await person({ width, height });
    for (const at of PAGES) {
      page.met.length = 0;
      await page.goto(`${AT}${at}`);
      await settled(page);
      const over = await sideways(page);
      if (over > 0) faults.push(`${at} at ${width} scrolls ${over} px sideways`);
      for (const m of own(page)) faults.push(`${at} at ${width}: ${m}`);
      await shot(page, `site-${width}${at.replaceAll("/", "-").replace(/-$/, "-home")}`);
    }
    await page.context().close();
  }));
  equal(faults, [], "faults");
}, { timeout: 120_000 });
await step("the tools work in the browser: savings, a vercel.json, a server's size, a domain, a Dockerfile, the badge", async () => {
  const page = await person();
  const see = async (selector, held) => {
    await page.locator(selector).first().waitFor({ timeout: 15_000 });
    const text = (await page.locator(selector).first().innerText()).trim();
    write(`${selector}: ${text.replace(/\s+/g, " ").slice(0, 400)}`);
    includes(text, held, selector);
  };
  await page.goto(`${AT}/tools/vercel-calculator?team_seats=3&monthly_bandwidth_gb=200`);
  await see("#calc-savings", "$");
  await see("#weft-total", "$");
  await page.goto(`${AT}/tools/vercel-json-check`);
  await settled(page);
  await page.locator("textarea").first().fill('{ "cleanUrls": true, "functions": { "api/*.js": { "maxDuration": 10 } }, "regions": ["fra1"] }');
  if (!(await page.locator("#vj-card").isVisible())) await page.locator("form button, button.btn-primary").first().click();
  await see("#vj-grade", /\S/);
  await shot(page, "site-checked-vercel-json");
  await page.goto(`${AT}/tools/vps-size?framework=next&productions=2&previews=1&monthly_bandwidth_gb=50&database=none`);
  await see("#stack-total", "$");
  await page.goto(`${AT}/tools/domain-check?domain=www.acme.io`);
  await see("#dc-dns", "CNAME");
  await page.goto(`${AT}/tools/nextjs-dockerfile`);
  await see("#df-dockerfile", "FROM node:");
  await page.goto(`${AT}/tools/badge`);
  await page.locator('img[alt="Deployed with Weft"]').first().waitFor();
  equal(own(page), [], "errors in the browser");
  await page.context().close();
});
await step("the marketplace page is one list, a line for each service under what it is for, each leading to its own page and nothing else there to press, on a desktop and a phone", async () => {
  for (const [width, height] of [[1280, 900], [375, 800]]) {
    const page = await person({ width, height });
    await page.goto(`${AT}/marketplace`);
    const needs = await page.locator("[data-marketplace-need]").evaluateAll((all) => all.map((need) => [need.querySelector("h2").innerText, [...need.querySelectorAll("[data-marketplace-app]")].filter((app) => app.checkVisibility()).map((app) => app.id)]));
    for (const [need, apps] of needs) write(`${width}: ${need}: ${apps.join(" ")}`);
    const apps = needs.flatMap(([, ids]) => ids);
    check(apps.length > 10 && apps.includes("neon") && new Set(apps).size === apps.length, `the list names ${apps.length} services: ${apps}`);
    const pressed = await page.locator("[data-marketplace-need]").locator("a, button, summary").evaluateAll((all) => all.map((one) => one.getAttribute("href") ?? one.innerText));
    equal(pressed, apps.map((app) => `/marketplace/${app}`), "what there is to press in the list, and where it leads");
    equal(apps.filter((app) => !PAGES.includes(`/marketplace/${app}`)), [], "services with no page of their own");
    includes(await words(page), "None can be installed yet");
    await page.goto(`${AT}/marketplace#neon`);
    check(await page.locator("#neon").evaluate((app) => { const { top } = app.getBoundingClientRect(); return top >= 0 && top < innerHeight; }), "a link to one service does not lead to it");
    equal(await sideways(page), 0, `pixels it scrolls sideways at ${width}`);
    await shot(page, `site-${width}-marketplace`);
    equal(own(page), [], "errors in the browser");
    await page.context().close();
  }
});
await step("every button of the tools' pages, by mouse and by keyboard: what it asks, shows, copies and saves", async () => {
  const opened = async () => ({ page: await person(), writes: [] });
  const tools = PAGES.filter((at) => /^\/tools\/./.test(at));
  const all = [];
  for (let i = 0; i < tools.length; i += 3) all.push(...(await together(tools.slice(i, i + 3).map((at) => () => every(at, `${AT}${at}`, opened, (b) => !/menu/i.test(b.name))))));
  for (const { said } of all) write(said.join("\n"));
  equal(all.flatMap((a) => a.broken), [], "errors a page threw");
}, { timeout: 200_000 });
await step("a link someone was sent opens a tool with what it names, however the link was made", async () => {
  const page = await person();
  for (const at of ["/tools/domain-check?domain=www.acme.io", "/tools/domain-check#domain=www.acme.io", "/tools/vps-size?framework=next&productions=3", "/tools/vercel-calculator?team_seats=4"]) {
    await page.goto(`${AT}${at}`);
    await settled(page);
    const held = await page.evaluate(() => [...document.querySelectorAll("main form input, main form select")].filter((el) => el.checkVisibility()).map((el) => `${el.name || el.id}=${el.value}`));
    write(`${at} fills in ${held.join(" ")}\n  ${(await page.locator("[id$=-status]").first().innerText().catch(() => "")).trim()}`);
  }
  await page.context().close();
});
await step("every link between the site's own pages leads somewhere", async () => {
  const found = new Set();
  for (const at of PAGES) {
    const html = (await ask(`${AT}${at}`, { short })).text;
    for (const [, href] of html.matchAll(/href="(\/[^"#?]*)/g)) found.add(href);
  }
  const broken = [];
  // `/sign-in` and `/report` are the control plane's in production (PUBLIC_SIGN_IN_URL, PUBLIC_REPORT_URL as deployed).
  for (const href of [...found].filter((h) => !["/sign-in", "/report"].includes(h)).sort()) {
    const status = (await ask(`${AT}${href}`, { short })).status;
    if (status >= 400) broken.push(`${href} ${status}`);
  }
  check(found.size > 5, "hardly any links found");
  equal(broken, [], "broken links");
});
await close();
done();
