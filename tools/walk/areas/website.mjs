// The marketing site as its own tests serve it, its tools asking this stack's control plane.
// Covers: web/site web/site/tests/serve.mjs bins/control-plane/src/http/tools
// Covers: crates/contracts/src/site_marketplace_catalog skills/weft/{SKILL.md,reference.md}
import fs from "node:fs";
import { spawn } from "node:child_process";
import { area, ask, check, CP, done, E, equal, includes, step, TREE, until, write, titled, together } from "../lib.mjs";
import { close, lookAtEach, person, settled, shot, sideways, words } from "../browser.mjs";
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
const ours = (met) => !/posthog|fonts\.g|cal\.com|ERR_NAME_NOT_RESOLVED|ERR_INTERNET|ERR_CONNECTION/i.test(met);
const own = (page) => page.met.filter(ours);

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
await step("the privacy page says what PostHog is told of a team, and what was sent before", async () => {
  const said = (await ask(`${AT}/privacy`, { short })).text;
  for (const line of ["under an ID that does not say who the team is", "They name your team by that same ID", "What we sent up to 25 December 2026"]) includes(said, line);
});
await step("the privacy page says what a server sends once its team switches it on, and what it does not", async () => {
  const said = (await ask(`${AT}/privacy`, { short })).text;
  for (const line of ["If you switch it on for one of your servers", "agent and router on that server, cleaned the same way", "are not among them"]) includes(said, line);
});
await step("the terms page says what the plan costs and when money comes back, and the support page where to write", async () => {
  const terms = (await ask(`${AT}/terms`, { short })).text;
  for (const line of ["$5 a month with 2 servers, and $3 a month for each server more", "In the first 14 days of a new account you can have your money back", 'href="mailto:support@weft.sh"']) includes(terms, line);
  const support = (await ask(`${AT}/support`, { short })).text;
  for (const line of ["Write to <a", 'href="mailto:support@weft.sh"', 'href="https://weft.sh/docs"', 'href="https://app.weft.sh/report"']) includes(support, line);
});
await step("every page looks right at 1280 and 375: no console error, no failed request, nothing scrolling sideways", async () => {
  const looks = [[1280, 900], [375, 800]].map(async ([width, height]) =>
    lookAtEach(await person({ width, height }), PAGES.map((at) => [at, `${AT}${at}`]), {
      counts: ours,
      look: (page, at) => shot(page, `site-${width}${at.replaceAll("/", "-").replace(/-$/, "-home")}`),
    }));
  const faults = (await Promise.all(looks)).flat();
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
  await page.locator("textarea").first().fill('{ "cleanUrls": true, "crons": [{ "path": "/a", "schedule": "daily" }] }');
  await page.locator("#vj-run").click();
  await see("#vj-fatal", "is not a cron schedule");
  await see("#vj-grade", "F");
  await shot(page, "site-refused-vercel-json");
  await page.goto(`${AT}/tools/vps-size?framework=next&productions=2&previews=1&monthly_bandwidth_gb=50&database=none`);
  await see("#stack-total", "$");
  await page.goto(`${AT}/tools/domain-check?domain=www.acme.io`);
  await see("#dc-dns", "CNAME");
  await page.goto(`${AT}/tools/domain-check?domain=www.shop.example`);
  await see("#dc-no-https", "www.shop.example can't be served over HTTPS.");
  await page.goto(`${AT}/tools/nextjs-dockerfile`);
  await see("#df-dockerfile", "FROM node:");
  await page.goto(`${AT}/tools/badge`);
  await page.locator('img[alt="Deployed with Weft"]').first().waitFor();
  equal(own(page), [], "errors in the browser");
  await page.context().close();
});
await step("the cron page reads a schedule as a deploy does, and refuses one in a deploy's words", async () => {
  const page = await person();
  await page.goto(`${AT}/tools/cron-healthcheck`);
  await settled(page);
  for (const [schedule, held, taken] of [
    ["53/1 * * * *", "53", true],
    ["0 9 * * MON-FRI", "MON is not a number", false],
    ["*/4294967296 * * * *", "4294967296 is too large", false],
    ["daily", "it has 1 field, and a schedule has five", false],
  ]) {
    await page.locator("#cron-expression").fill(schedule);
    const said = (await page.locator("#cron-words").innerText()).trim();
    write(`${schedule}: ${said}`);
    includes(said, held, schedule);
    equal(await page.locator("#cron-file-part").isVisible(), taken, `a platform.json for ${schedule}`);
  }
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
await step("each tool that asks the control plane keeps the answer to its newest question when an earlier one comes last", async () => {
  const press = (name) => (page) => page.getByRole("button", { name }).click();
  const domain = (name) => (page) => page.getByLabel("Domain", { exact: true }).fill(name).then(() => press("Check readiness")(page));
  const node = (major) => (page) => page.getByLabel("Node major").selectOption(major).then(() => press("Generate")(page));
  // The page, how it is asked twice, what only the first request holds, and what the page shows of the second one's answer.
  for (const [at, first, second, held, selector, holds] of [
    ["vps-size", (page) => page.getByLabel("Productions").fill("5"), (page) => page.getByLabel("Productions").fill("20"), '"productions":5', "#stack-title", "×20 "],
    ["vercel-calculator", (page) => page.getByLabel("Team seats").fill("5"), (page) => page.getByLabel("Team seats").fill("20"), '"team_seats":5', "#vercel-lines", "$400.00"],
    ["domain-check", domain("www.acme.io"), domain("www.shop.example"), "www.acme.io", "#dc-summary", "www.shop.example"],
    ["nextjs-dockerfile", node("20"), node("22"), '"node_major":20', "#df-dockerfile", "FROM node:22"],
    ["vercel-json-check", press("Redirects / crons"), press("Unsupported Edge / KV"), '"crons"', "#vj-unsupported", "kv"],
  ]) {
    const page = await person();
    await page.goto(`${AT}/tools/${at}`);
    const status = page.locator("main [role=status]");
    await page.waitForFunction(() => /^(Updated|Enter a domain)\.$/.test(document.querySelector("main [role=status]").textContent.trim()));
    const gate = Promise.withResolvers();
    await page.route("**/api/tools/*", async (route) => {
      if (route.request().postData().includes(held)) await gate.promise;
      await route.continue();
    });
    const asks = (early) => page.waitForRequest((request) => request.url().includes("/api/tools/") && request.postData().includes(held) === early);
    const late = page.waitForResponse((response) => response.request().postData()?.includes(held));
    for (const [ask, early] of [[first, true], [second, false]]) await Promise.all([asks(early), ask(page)]);
    await page.waitForFunction(() => document.querySelector("main [role=status]").textContent === "Updated.");
    const before = await page.locator("main").innerText();
    includes(await page.locator(selector).innerText(), holds, `${at}: ${selector}`);
    gate.resolve();
    await (await late).finished();
    // What the page does with an answer it has read, it has done by its next frame but one.
    await page.evaluate(() => new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn))));
    equal(await page.locator("main").innerText(), before, `${at}: the page after the late answer`);
    write(`${at}: ${selector} still holds ${holds}, under "${await status.innerText()}"`);
    await shot(page, `site-${at}-after-a-late-answer`);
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
await step("somebody who comes back in a new tab signs in with where they first came from, and a visitor from the EU is not remembered", async () => {
  for (const [timezoneId, first, later] of [["America/New_York", "x launch", "x launch"], ["Europe/Berlin", "x launch", "null null"]]) {
    const page = await person({ timezoneId });
    const carried = (tab) => tab.locator("a[data-signup]").evaluateAll((all) => [...new Set(all.map((a) => new URL(a.href).searchParams).map((said) => `${said.get("utm_source")} ${said.get("utm_campaign")}`))]);
    await page.goto(`${AT}/?utm_source=x&utm_campaign=launch`);
    equal(await carried(page), [first], `${timezoneId}: the links to sign-in on the page they came to`);
    const tab = await page.context().newPage();
    await tab.goto(`${AT}/pricing`);
    equal(await carried(tab), [later], `${timezoneId}: the same in a new tab`);
    equal(own(page), [], "errors in the browser");
    await page.context().close();
  }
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
