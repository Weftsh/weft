// A person's browser: Chromium through Playwright, reaching *.weft.localhost through srv_a's router, with every console
// error, failed request and page error it met kept.
import { stripVTControlCharacters } from "node:util";
import { OUT, playwright, until, write } from "./lib.mjs";

let running;
/** The area's one browser. `apps`: where *.weft.localhost leads, srv_a's router unless said. */
export async function chromium(apps = "127.0.0.1") {
  if (running && !running.isConnected()) running = undefined;
  // The last keeps Chrome from hanging when a page is resized (docs/solutions/chrome-page-answers-nothing.md).
  const options = { args: [`--host-resolver-rules=MAP *.weft.localhost ${apps}`, "--no-proxy-server", "--no-sandbox", "--disable-main-frame-before-activation"] };
  // Playwright's own Chromium, or where it has none the browser CHROME_PATH names, as the web packages' tests take it.
  running ??= await playwright().chromium.launch(options).catch(() => playwright().chromium.launch({ ...options, executablePath: process.env.CHROME_PATH }));
  return running;
}
export const close = async () => running && (await running.close());
/** A browser of someone's own. `page.met` holds what went wrong in it. */
export async function person({ width = 1280, height = 900, timezoneId = "UTC" } = {}) {
  const browser = await chromium();
  const context = await browser.newContext({ viewport: { width, height }, reducedMotion: "reduce", colorScheme: "light", locale: "en-GB", timezoneId, ignoreHTTPSErrors: true });
  // What a page copies is kept by the page: every page of a browser with no window shares one clipboard, and they are
  // looked at side by side.
  await context.addInitScript(() => {
    Clipboard.prototype.writeText = async (text) => void (globalThis.walkCopied = text);
  });
  return tab(context);
}
/** A new tab of `context`, watched. */
async function tab(context) {
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  watch(page);
  return page;
}
export function watch(page) {
  page.met = [];
  page.saved = [];
  // What the page asked for and waits on: `networkidle` is said once for a page, not for what it asks for later, such as
  // the code of a dialog the first time it opens.
  page.waits = new Map();
  page.on("request", (r) => page.waits.set(r, Date.now()));
  for (const end of ["requestfinished", "requestfailed"]) page.on(end, (r) => page.waits.delete(r));
  page.on("download", (file) => page.saved.push(file.suggestedFilename()));
  page.on("console", (m) => m.type() === "error" && page.met.push(`console: ${m.text().slice(0, 300)} (${m.location()?.url ?? ""})`));
  page.on("pageerror", (e) => page.met.push(`page error: ${String(e).slice(0, 300)}`));
  page.on("response", (r) => r.status() >= 400 && page.met.push(`${r.status()} ${r.request().method()} ${r.url()}`));
  page.on("requestfailed", (r) => {
    const why = r.failure()?.errorText ?? "";
    // A page left while a request was on its way cancels it: that is no failure of the app's.
    if (!/ERR_ABORTED/.test(why)) page.met.push(`failed ${r.method()} ${r.url()} ${why}`);
  });
}
/** Types `login` into the GitHub stand-in's page and signs in. */
export async function github(page, login) {
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
}
/** Reads the preview `page` is at once its server has heard that they are let in: within seconds, and until then it says to reload. */
export async function letIn(page) {
  await until("the preview's server to hear who was let in", async () => {
    if (!/Someone just let in is let in as soon as .* reload in a moment/s.test(await words(page))) return true;
    page.met = page.met.filter((m) => !/\b403\b/.test(m));
    await page.reload();
    return false;
  }, { timeout: 15_000, every: 1000 });
}
/** Signs in to the dashboard as `login`, who does `before` ahead of saying yes to a team that asked them. */
export async function signIn(page, login, { at = "http://127.0.0.1:4700/", before } = {}) {
  await page.goto(at);
  await page.getByRole("link", { name: /Continue with GitHub/ }).first().click();
  await github(page, login);
  // Someone a team has asked is asked first which team they are to act for.
  const [out, joins] = [page.getByRole("button", { name: "Sign out" }).first(), page.getByRole("button", { name: /^Join .+'s team$/ }).first()];
  await out.or(joins).first().waitFor();
  if (await joins.isVisible()) {
    write(`(browser) ${login} reads: ${await words(page)}`);
    const was = page.viewportSize();
    for (const width of [1280, 375]) {
      await page.setViewportSize({ width, height: 800 });
      await shot(page, `asked-${login}-${width}`);
    }
    await page.setViewportSize(was);
    await before?.();
    await joins.click();
    await out.waitFor();
  }
  await settled(page);
  // The page asks who is there before anybody is, which is answered 401 as it should be.
  page.met = page.met.filter((m) => !/\b401\b/.test(m));
  write(`(browser) signed in as ${login} at ${new URL(page.url()).pathname}`);
}
/** Waits until the page has drawn what it asked for. */
export async function settled(page) {
  await page.waitForLoadState("networkidle").catch(() => {});
  await page.waitForFunction(() => !document.querySelector('[aria-busy="true"]'), null, { timeout: 15_000 }).catch(() => {});
  await page.evaluate(() => document.fonts?.ready);
  await page.waitForTimeout(150);
  await still(page);
}
/** Waits until what the page says has stood still a moment, its times ago left out, and nothing is on its way to it. */
export async function still(page) {
  // A request held open for what comes next (a build followed live) is waited on for a moment alone.
  const waiting = () => [...page.waits.values()].some((since) => Date.now() - since < 4000);
  let last;
  for (let i = 0; i < 50; i += 1) {
    const said = await page.evaluate(() => `${document.body.innerText.replace(/\d+|just now/g, "")} ${document.querySelectorAll("button, summary, input").length}`);
    if (said === last && !waiting() && !/^\s*Loading|…$/m.test(said)) return;
    last = said;
    await page.waitForTimeout(200);
  }
}
export const words = async (page) => (await page.locator("body").innerText()).replace(/\s+\n/g, "\n").replace(/[ \t]+/g, " ");
/** The status lines a person sees on `page`: what the UI SDK announces to a screen reader is one too, for as long as it is said. */
export const statusLines = (page) => page.getByRole("status").and(page.locator(":not([data-ui-sdk-announcer])"));
/** A picture of the whole page. One that does not come fails with the address and the width it was to be of. */
export async function shot(page, name, options = {}) {
  try {
    return await page.screenshot({ path: `${OUT}/shots/${name}.png`, fullPage: true, animations: "disabled", ...options });
  } catch (error) {
    throw new Error(`no picture of ${page.url()} at ${page.viewportSize()?.width}: ${briefly(error)}`, { cause: error });
  }
}
/** What went wrong, without the colours and the log a browser's error comes with. */
const briefly = (error) => stripVTControlCharacters(String(error?.message ?? error)).split("\n")[0];
/** How far the page scrolls sideways: nothing should. */
export const sideways = (page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
/**
 * Looks at each of `pages`, by name and address, in the browser of `page`, and answers what is wrong with each, with its
 * name and the width: it scrolls sideways, it met something that `counts`, `look` says so, or `look` failed. What fails at
 * one page is that page's fault: the others are looked at all the same, in a new tab, as the old one may give no more.
 */
export async function lookAtEach(page, pages, { look, counts = () => true }) {
  const { width } = page.viewportSize();
  const faults = [];
  for (const [name, at] of pages) {
    const say = (fault) => faults.push(`${name} at ${width}: ${fault}`);
    const looked = page;
    looked.met.length = 0;
    try {
      await looked.goto(at);
      await settled(looked);
      const over = await sideways(looked);
      if (over > 0) say(`scrolls ${over} px sideways`);
      await look(looked, name, say);
    } catch (error) {
      say(briefly(error));
      page = await tab(looked.context());
      // Not waited for: a tab that gives no picture may not close either.
      looked.close().catch(() => {});
    }
    for (const met of looked.met) if (counts(met, name)) say(met);
  }
  await page.context().close();
  return faults;
}
