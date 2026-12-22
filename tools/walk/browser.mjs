// A person's browser: Chromium through Playwright, reaching *.weft.localhost through srv_a's router, with every console
// error, failed request and page error it met kept.
import { OUT, playwright, until, write } from "./lib.mjs";

let running;
/** The area's one browser. `apps`: where *.weft.localhost leads, srv_a's router unless said. */
export async function chromium(apps = "127.0.0.1") {
  if (running && !running.isConnected()) running = undefined;
  const options = { args: [`--host-resolver-rules=MAP *.weft.localhost ${apps}`, "--no-proxy-server", "--no-sandbox"] };
  // Playwright's own Chromium, or where it has none the browser CHROME_PATH names, as the web packages' tests take it.
  running ??= await playwright().chromium.launch(options).catch(() => playwright().chromium.launch({ ...options, executablePath: process.env.CHROME_PATH }));
  return running;
}
export const close = async () => running && (await running.close());
/** A browser of someone's own. `page.met` holds what went wrong in it. */
export async function person({ width = 1280, height = 900 } = {}) {
  const browser = await chromium();
  const context = await browser.newContext({ viewport: { width, height }, reducedMotion: "reduce", colorScheme: "light", locale: "en-GB", timezoneId: "UTC", ignoreHTTPSErrors: true });
  // What a page copies is kept by the page: every page of a browser with no window shares one clipboard, and they are
  // looked at side by side.
  await context.addInitScript(() => {
    Clipboard.prototype.writeText = async (text) => void (globalThis.walkCopied = text);
  });
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  watch(page);
  return page;
}
export function watch(page) {
  page.met = [];
  page.saved = [];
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
/** Signs in to the dashboard as `login`. */
export async function signIn(page, login, at = "http://127.0.0.1:4700/") {
  await page.goto(at);
  await page.getByRole("link", { name: /Continue with GitHub/ }).first().click();
  await github(page, login);
  await page.getByRole("button", { name: "Sign out" }).first().waitFor();
  await settled(page);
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
/** Waits until what the page says has stood still a moment, its times ago left out, and nothing is on its way. */
export async function still(page) {
  let last;
  for (let i = 0; i < 40; i += 1) {
    const said = await page.evaluate(() => `${document.body.innerText.replace(/\d+|just now/g, "")} ${document.querySelectorAll("button, summary, input").length}`);
    if (said === last && !/^\s*Loading|…$/m.test(said)) return;
    last = said;
    await page.waitForTimeout(200);
    await page.waitForLoadState("networkidle").catch(() => {});
  }
}
export const words = async (page) => (await page.locator("body").innerText()).replace(/\s+\n/g, "\n").replace(/[ \t]+/g, " ");
export const shot = (page, name, options = {}) => page.screenshot({ path: `${OUT}/shots/${name}.png`, fullPage: true, animations: "disabled", ...options });
/** How far the page scrolls sideways: nothing should. */
export const sideways = (page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
