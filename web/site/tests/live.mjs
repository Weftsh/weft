// Opens what is deployed as a first visitor does, photographs it, and says what is broken: every page of the live
// sitemap, an address with no page, and the dashboard's first page, on a desktop (1280) and on a phone (375).
//
//   pnpm run live                                             # https://weft.sh and https://app.weft.sh
//   pnpm run live http://127.0.0.1:4410                       # a build served here (`pnpm run serve`), no dashboard
//   pnpm run live http://127.0.0.1:4410 http://127.0.0.1:4790 --out /tmp/pictures
//   pnpm run live --limit 20                                  # seconds one look may take, 60 when not said
//   pnpm run live --load 5 --picture 5                        # and those a page has to load, and Chrome for a picture
//
// It writes a picture of each page and one sheet of them per width to `--out` (`live/`), and exits 1 naming each page
// that is not as it should be. It clicks nothing: nobody signs in, no form is sent but what a tool's page works out as it
// opens, and nothing is counted, neither a visit nor a tool's use.
// A look that does not end is made once more, and said so: a page that does not finish loading, or that Chrome gives no
// picture of. The second time it is a fault, as anything else is the first time.
// .github/workflows/live.yml runs it after every deploy.

import { mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import {
  chromesOwnPage,
  headerLines,
  inStandIns,
  runTogether,
  sidewaysScroll,
  stretchedButtons,
  uaStyledButtons,
} from "@weft/guardrails";
import { chromium, errors } from "@playwright/test";

import { whatChromeDoes } from "../../dashboard/tests/unanswered.ts";

const { values, positionals } = parseArgs({
  options: {
    out: { type: "string", default: "live" },
    limit: { type: "string", default: "60" },
    load: { type: "string", default: "20" },
    picture: { type: "string", default: "30" },
  },
  allowPositionals: true,
});
const SITE = new URL(positionals[0] ?? "https://weft.sh").origin;
const APP = positionals[1] ?? (positionals[0] ? undefined : "https://app.weft.sh");
const OUT = resolve(values.out);

function seconds(option) {
  const said = Number(values[option]);
  if (!(said > 0)) throw new Error(`--${option} is a number of seconds, not ${values[option]}`);
  return said;
}

/** How long one look may take, in seconds, over all it does: a page may never give what a look waits for. */
const LIMIT = seconds("limit");
/** And how long of that a page has to load, and Chrome to give a picture of it. */
const LOAD = seconds("load");
const PICTURE = seconds("picture");

const DESKTOP = 1280;
const WIDTHS = { [DESKTOP]: { height: 800, scale: 1 }, 375: { height: 812, scale: 2 } };

/** An address no page will ever have. */
const NOWHERE = "/no-such-page-of-weft";

/**
 * Nobody's visit is counted for our looking. The name does not resolve in the browser started below, so not even what
 * a page sends as it closes gets out, which a route of Playwright's lets by; nor does it go to a proxy.
 */
const ANALYTICS_HOSTS = "*.posthog.com";
const ANALYTICS = /^https:\/\/([\w-]+\.)*posthog\.com\//;

/**
 * A tool's page asks its API as it opens, and the control plane counts who asks. The look asks too, so a tool that is
 * down is seen, but by a name of its own, which is answered and not counted (`ToolSource::LiveLook`, decision 0211).
 */
const asTheLook = (route) =>
  route.continue({ headers: { ...route.request().headers(), "x-weft-tool-source": "live-look" } });

/**
 * What the dashboard asks before it knows who is there: 401 is the right answer to somebody signed out. `cargo xtask
 * check` holds it to what `preloadFor` (web/dashboard/src/preload.ts) reads for `/`.
 */
const SIGNED_OUT = ["/v1/me", "/v1/projects", "/v1/servers"];

/** The tallest picture, in the picture's own pixels: past this Chrome repeats what it drew. The guide is far taller. */
const TALLEST = 16_000;

/** How many pages are open at once: a visitor's worth of requests, not a load. */
const TABS = 4;

/** The page a picture is of, in a file's name: `pricing-1280.png`. */
const named = (look) => `${look.name}-${look.width}.png`;

/** Everything to look at: `status` is what the address should answer. */
async function looks(context) {
  const locations = async (path) => {
    const ask = () => context.request.get(SITE + path);
    const answer = await ask().catch(() => {
      console.log(`${SITE}${path} gave no answer, asked once more`);
      return ask();
    });
    if (!answer.ok()) throw new Error(`${SITE}${path} answered ${answer.status()}: no list of pages to look at`);
    // Read by path: a build served here lists its pages at https://weft.sh.
    return [...(await answer.text()).matchAll(/<loc>([^<]+)<\/loc>/g)].map(([, at]) => new URL(at).pathname);
  };
  const pages = (await Promise.all((await locations("/sitemap-index.xml")).map(locations))).flat();
  if (pages.length === 0) throw new Error(`${SITE}'s sitemap lists no page`);
  const site = [...pages.map((path) => ({ path, status: 200 })), { path: NOWHERE, status: 404 }].map((page) => ({
    ...page,
    url: SITE + page.path,
    name: page.path.replace(/^\/|\/$/g, "").replaceAll("/", "-") || "home",
    own: SITE,
  }));
  const app = APP
    ? [{ url: new URL("/", APP).href, name: "app", own: new URL(APP).origin, status: 200, app: true }]
    : [];
  return Object.keys(WIDTHS).flatMap((width) => [...site, ...app].map((page) => ({ ...page, width: Number(width) })));
}

/** Looks at one page, once more when that did not end, and answers what is wrong with it. */
async function lookInTime(browser, page) {
  const first = await lookOnce(browser, page);
  // What a look found wrong is wrong however another one ends.
  if (!first.late || first.faults.length > 0) return verdict(first);
  // Said at once, not with the verdict: a run that is stopped before that has still named the page.
  console.log(`${page.url} at ${page.width}px: ${first.late}, looked at once more`);
  return verdict(await lookOnce(browser, page));
}

const verdict = ({ faults, late }) => (late ? [...faults, late] : faults);

/** One look in a context of its own: the `faults` it found and, when it did not end, why it is `late`. */
async function lookOnce(browser, page) {
  const { height, scale } = WIDTHS[page.width];
  const faults = new Set();
  let context;
  const looking = async () => {
    context = await browser.newContext({
      viewport: { width: page.width, height },
      deviceScaleFactor: scale,
      isMobile: page.width < 600,
      hasTouch: page.width < 600,
    });
    const late = await look(context, page, faults);
    if (!late) await context.close();
    return late;
  };
  let timer;
  const limit = new Promise((passed) => {
    timer = setTimeout(() => passed(`its look did not end within ${LIMIT} s`), LIMIT * 1000);
  });
  const late = await Promise.race([looking(), limit]).finally(() => clearTimeout(timer));
  // Lets go of the tab, and so ends what still waits in it. Not waited for: closing may hang as the page does.
  if (late) context?.close().catch(() => undefined);
  // As they are now: what ends with the tab is no fault of the page.
  return { faults: [...faults], late };
}

/**
 * What Chrome does, asked at its debugging port, beside the pipe Playwright drives it through. Chrome takes a free one
 * itself, as it does not start on one that is taken and another look may be under way here, and writes it down.
 */
async function askChrome() {
  const [port] = readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n");
  return whatChromeDoes(Number(port), { always: true, startedWith: `--user-data-dir=${profile}` });
}

/** Writes the picture of a page, and answers why there is none when Chrome gave none in time. */
async function photograph(tab, page, how) {
  try {
    await tab.screenshot({ path: join(OUT, named(page)), timeout: PICTURE * 1000, ...how });
    return undefined;
  } catch (error) {
    if (!(error instanceof errors.TimeoutError)) throw error;
    // Asked while the tab is still there. That Chrome gives no picture does not say what it waits for.
    const does = await askChrome().catch((why) => [`it could not be asked: ${why}`]);
    const lines = does.map((line) => `\n  ${line}`).join("");
    console.log(`What Chrome did as it gave no picture of ${page.url} at ${page.width}px:${lines}`);
    return `Chrome gave no picture of it within ${PICTURE} s`;
  }
}

/**
 * Opens one page as somebody who was never here, photographs it, and adds what is wrong with it to `faults`. Answers why
 * the look did not end, when a wait of its own passed first: that may be the way here or Chrome, not the page.
 */
async function look(context, page, faults) {
  const { scale } = WIDTHS[page.width];
  await context.route((url) => url.pathname.startsWith("/api/tools/"), asTheLook);
  const tab = await context.newPage();
  const expected = (url, status) =>
    (url === page.url && status === page.status) ||
    (page.app && status === 401 && SIGNED_OUT.some((path) => url === page.own + path));
  let answered;
  tab.on("pageerror", (error) => faults.add(`uncaught error: ${error.message}`));
  tab.on("console", (message) => {
    const { url } = message.location();
    // Chrome says each refused request here as well: the page's own are judged below, by what they were answered.
    const said =
      message.text().startsWith("Failed to load resource") &&
      (url.startsWith(`${page.own}/`) || url.startsWith("chrome-error:"));
    if (message.type() === "error" && !said && !ANALYTICS.test(url))
      faults.add(`console error: ${message.text()} (${url})`);
  });
  tab.on("response", (response) => {
    const url = response.url();
    if (url === page.url) answered ??= response.status();
    if (response.status() >= 400 && url.startsWith(`${page.own}/`) && !expected(url, response.status()))
      faults.add(`${response.status()} from ${response.request().method()} ${url}`);
  });
  tab.on("requestfailed", (request) => {
    // Chrome gives up a request a page no longer wants (ERR_ABORTED), as one does that is prefetched and left.
    const why = request.failure()?.errorText ?? "";
    if (request.url().startsWith(`${page.own}/`) && !/ERR_ABORTED/.test(why) && request.url() !== page.url)
      faults.add(`no answer from ${request.method()} ${request.url()}: ${why}`);
  });
  try {
    const open = () => tab.goto(page.url, { waitUntil: "load", timeout: LOAD * 1000 });
    let failed;
    const shown = await open()
      .catch((error) => {
        // No answer at all is asked once more: a connection lost on the way here is not the site's fault.
        if (answered === undefined) return open();
        throw error;
      })
      .catch((error) => {
        failed = error;
      });
    if (failed && answered === undefined) throw failed;
    if (answered !== page.status) faults.add(`answered ${answered}, not ${page.status}`);
    if (failed instanceof errors.TimeoutError) {
      // The picture is of what came.
      await photograph(tab, page);
      return `it did not finish loading within ${LOAD} s`;
    }
    if (!shown) {
      faults.add(`answered ${answered} with nothing in it: an empty page`);
      // Chrome puts an error page of its own in place of a 404 with nothing in it.
      await chromesOwnPage(tab).catch(() => undefined);
      return await photograph(tab, page);
    }
    await tab.waitForLoadState("networkidle", { timeout: 5_000 }).catch(() => undefined);
    // What appears as one scrolls is in the picture too.
    await tab.evaluate(async () => {
      for (let y = 0; y < document.body.scrollHeight; y += innerHeight) {
        scrollTo(0, y);
        await new Promise((done) => requestAnimationFrame(() => setTimeout(done, 30)));
      }
      scrollTo(0, 0);
    });
    const tall = await tab.evaluate(() => document.documentElement.scrollHeight);
    const clip = { x: 0, y: 0, width: page.width, height: Math.min(tall, TALLEST / scale) };
    const late = await photograph(tab, page, { fullPage: true, clip });
    if (late) return late;
    await judge(tab, page, faults);
  } catch (error) {
    faults.add(`could not be looked at: ${error.message.split("\n")[0]}`);
  }
  return undefined;
}

/** What a person would see is broken, none of which a status says. */
async function judge(tab, page, faults) {
  if (!(await tab.evaluate(() => document.body.innerText.trim()))) return void faults.add("an empty page");
  const past = await sidewaysScroll(tab);
  if (past > 0) faults.add(`scrolls ${past}px sideways`);
  for (const button of await uaStyledButtons(tab)) faults.add(`a button in the browser's own look: ${button.html}`);
  for (const button of await stretchedButtons(tab)) faults.add(`a stretched button: ${button}`);
  for (const run of await runTogether(tab)) faults.add(`words run together: "${run}"`);
  if (page.width !== DESKTOP) return;
  const header = async (fonts) => {
    const lines = await headerLines(tab);
    if (lines.length > 1) faults.add(`the header stands on ${lines.length} lines ${fonts}: ${lines.join(" / ")}`);
  };
  await header("as it came");
  // And for the visitor whose web fonts come too late, whom this run may not have been.
  await inStandIns(tab);
  await header("without its web fonts");
}

/** All the pictures of one width on one sheet, each under its name, how much is wrong beside it; a guide's cut short. */
async function sheet(browser, width, all) {
  const cards = all.map(
    (page) =>
      `<figure><figcaption class="${page.faults.length ? "bad" : ""}">${page.name}${page.faults.length ? `: ${page.faults.length} wrong` : ""}</figcaption><img src="${named(page)}" alt=""></figure>`,
  );
  const tab = await browser.newPage({ viewport: { width: 1800, height: 900 } });
  await tab.route("http://pictures/**", (route) => {
    const path = join(OUT, new URL(route.request().url()).pathname);
    return route.fulfill({ path }).catch(() => route.abort());
  });
  await tab.setContent(
    `<base href="http://pictures/"><style>body{margin:16px;font:500 13px sans-serif;background:#ddd;display:flex;flex-wrap:wrap;gap:14px;align-items:flex-start}
     figure{margin:0;width:${width === DESKTOP ? 339 : 184}px}
     img{width:100%;max-height:${width === DESKTOP ? 1500 : 3300}px;object-fit:cover;object-position:top;display:block}.bad{color:#b00}</style>${cards.join("")}`,
    { waitUntil: "load" },
  );
  await tab.screenshot({ path: join(OUT, `sheet-${width}.png`), timeout: PICTURE * 1000, fullPage: true });
  await tab.close();
}

const started = performance.now();
mkdirSync(OUT, { recursive: true });
// The pictures of the last look alone: `--out` may be a folder with something else in it.
for (const old of readdirSync(OUT)) if (/^[\w-]+-(1280|375)\.png$/.test(old)) rmSync(join(OUT, old));
const browser = await chromium.launch({
  executablePath: process.env.CHROME_PATH ?? "/usr/bin/google-chrome",
  // The third keeps Chrome from hanging when a page is resized (docs/solutions/chrome-page-answers-nothing.md).
  args: [
    "--no-sandbox",
    `--host-resolver-rules=MAP ${ANALYTICS_HOSTS} ~NOTFOUND`,
    "--disable-main-frame-before-activation",
    "--remote-debugging-port=0",
  ],
  ...(process.env.HTTPS_PROXY && {
    proxy: { server: process.env.HTTPS_PROXY, bypass: `127.0.0.1,localhost,${ANALYTICS_HOSTS}` },
  }),
});
// The folder Playwright made for this Chrome alone. Asked for now: later, Chrome may answer nothing any more.
const { commandLine } = await (await browser.newBrowserCDPSession()).send("SystemInfo.getInfo");
const profile = /--user-data-dir=(\S+)/.exec(commandLine)?.[1] ?? "";
const context = await browser.newContext();
const all = await looks(context);
await context.close();
const waiting = [...all];
await Promise.all(
  Array.from({ length: TABS }, async () => {
    for (let page = waiting.shift(); page; page = waiting.shift()) page.faults = await lookInTime(browser, page);
  }),
);
// Before the sheets, which only show it: what is wrong is said whatever becomes of them.
const wrong = all.filter((page) => page.faults.length > 0);
for (const page of wrong) {
  console.log(`${page.url} at ${page.width}px`);
  for (const fault of page.faults) console.log(`  ${fault}`);
}
for (const width of Object.keys(WIDTHS).map(Number)) {
  const ofWidth = all.filter((page) => page.width === width);
  await sheet(browser, width, ofWidth).catch((error) => {
    console.log(`There is no sheet of the pictures at ${width}px: ${error.message.split("\n")[0]}`);
  });
}
await browser.close();

const took = ((performance.now() - started) / 1000).toFixed(1);
console.log(`${all.length} looks in ${took} s, ${wrong.length} with something wrong. Pictures in ${OUT}`);
process.exitCode = wrong.length > 0 ? 1 : 0;
