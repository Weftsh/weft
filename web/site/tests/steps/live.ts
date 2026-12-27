// The look at what is deployed (`tests/live.mjs`), run against a small site made here: a page with every fault it is
// there to name, and beside it a dashboard with none (specs/features/site/live.feature).

import { execFile } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { createServer, type RequestListener, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { chromesOwnPage } from "@weft/guardrails";
import { expect, test } from "@playwright/test";

import { Given, Then, When } from "./common";

const LIVE = fileURLToPath(new URL("../live.mjs", import.meta.url));

/** Every fault a page can have and still answer 200. */
const BROKEN = `<!doctype html><title>Broken</title><meta name="viewport" content="width=device-width">
<header style="display:flex;flex-wrap:wrap"><a href="/">Weft</a><a href="/" style="width:100%">Deploy</a></header>
<main><p style="width:1500px">It listens on Weft's<code>PORT</code>.</p><button>Send</button>
<a class="btn" style="display:block;width:300px">Copy</a></main>
<script src="/gone.js"></script><script>console.error("said so"); throw new Error("fell over");</script>`;

/** The dashboard signed out, with none: what it asks first is refused, as it should be. */
const DASHBOARD = `<!doctype html><title>Weft</title><meta name="viewport" content="width=device-width">
<header style="display:flex;gap:20px"><a href="/">Weft</a><a href="/">Docs</a></header>
<main><p>Sign in with <code>GitHub</code>.</p>
<button style="font:inherit;border:1px solid;border-radius:8px;padding:8px;background:#fff">Sign in</button></main>
<script>fetch("/v1/me"); fetch("/v1/projects"); fetch("/v1/servers");</script>`;

/** A page with no fault, which asks nothing. */
const PLAIN = DASHBOARD.replace(/<script>.*<\/script>/, "");

/** A tool's page, which asks its API as it opens, naming itself as the site's own widgets do. */
const TOOL = `${PLAIN}<script>fetch("/api/tools/vps-size?source=web-widget", { method: "POST", body: "{}",
  headers: { "content-type": "application/json", "x-weft-tool-source": "web-widget" } });</script>`;

/** A page that is given no frame after its first: whatever waits for one waits for ever. */
const STUCK = `${PLAIN}<script>requestAnimationFrame = () => 0</script>`;

/** What is asked for here gets no answer, for as long as the look waits. */
const SILENT = "/never-answered";

/** A page that answers, and that Chrome gives no picture of: a picture waits for the fonts, and one never comes. */
const NO_PICTURE = `${PLAIN}<script>scrollTo = () => {
  const late = new FontFace("Late", "url(${SILENT})");
  document.fonts.add(late);
  late.load();
};</script>`;

/** A page that never finishes loading: an image in it never comes. */
const UNFINISHED = `${PLAIN}<img src="${SILENT}" alt="">`;

/** Who the tool's API was told is asking, a question at a time. */
let askedBy: unknown[] = [];

/** The sites up for this scenario, and what the look at them came to. */
let servers: Server[] = [];
let origins: string[] = [];
/** Where the look under way writes its pictures. */
let out = "";
let looked: { code: number; said: string; pictures: string[] };

async function serve(answer: RequestListener): Promise<string> {
  const server = createServer(answer);
  await new Promise<void>((up) => server.listen(0, "127.0.0.1", up));
  servers.push(server);
  return `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
}

function closeServers() {
  for (const server of servers) {
    server.closeAllConnections();
    server.close();
  }
  servers = [];
}

/** A site of these pages, its sitemap in the two files Astro writes, at the address the real one has. */
const siteOf = (pages: Record<string, string | (() => string)>, missing?: string) =>
  serve((request, response) => {
    const path = request.url ?? "/";
    if (path.startsWith("/api/tools/")) {
      askedBy.push(request.headers["x-weft-tool-source"]);
      return void response.writeHead(200, { "content-type": "application/json" }).end("{}");
    }
    const list = (paths: string[]) => paths.map((at) => `<loc>https://weft.sh${at}</loc>`).join("");
    if (path === SILENT) return;
    if (path === "/sitemap-index.xml") return void response.end(list(["/sitemap-0.xml"]));
    if (path === "/sitemap-0.xml") return void response.end(list(Object.keys(pages)));
    if (path === "/favicon.ico") return void response.writeHead(204).end();
    const page = pages[path] ?? missing;
    const body = typeof page === "function" ? page() : page;
    response.writeHead(path in pages ? 200 : 404, { "content-type": "text/html" }).end(body);
  });

Given(
  "a site with a broken page and nothing at an unknown address, and a dashboard nobody is signed in to",
  async () => {
    const site = await siteOf({ "/broken": BROKEN });
    const app = await serve((request, response) => {
      if (request.url?.startsWith("/v1/")) return void response.writeHead(401).end();
      response.writeHead(200, { "content-type": "text/html" }).end(DASHBOARD);
    });
    origins = [site, app];
  },
);

Given("a site with a tool that calculates as its page opens", async () => {
  askedBy = [];
  // The unknown address is answered with a page here, so that what is looked at has no fault.
  origins = [await siteOf({ "/tool": TOOL }, PLAIN)];
});

Given("a site with a page that never draws another frame, beside a good one", async () => {
  origins = [await siteOf({ "/good": PLAIN, "/stuck": STUCK }, PLAIN)];
});

Given("a site with a page that draws no more frames the first time it is opened", async () => {
  let opened = 0;
  origins = [await siteOf({ "/once": () => (opened++ === 0 ? STUCK : PLAIN) }, PLAIN)];
});

/** A page that is `first` the first time it is opened, at whichever width, and as it should be from then on. */
const onlyFirst = (first: string) => {
  let opened = 0;
  return () => (opened++ === 0 ? first : PLAIN);
};

Given(
  "a site with a page that gives no picture the first time it is opened, and one that does not finish loading",
  async () => {
    const pages = { "/no-picture": onlyFirst(NO_PICTURE), "/unfinished": onlyFirst(UNFINISHED) };
    origins = [await siteOf(pages, PLAIN)];
  },
);

Given(
  "a site with a page that never gives a picture and one that never finishes loading, beside a good one",
  async () => {
    origins = [await siteOf({ "/good": PLAIN, "/no-picture": NO_PICTURE, "/unfinished": UNFINISHED }, PLAIN)];
  },
);

Given("a site with a page that says an error and gives no picture", async () => {
  origins = [await siteOf({ "/both": `${NO_PICTURE}<script>console.error("said so")</script>` }, PLAIN)];
});

Given("a site whose list of pages gives no answer the first time", async () => {
  const site = await siteOf({ "/good": PLAIN }, PLAIN);
  let asked = 0;
  // In front of the site: it hangs up on the first who asks for the list.
  servers.at(-1)?.prependListener("request", (request) => {
    if (request.url === "/sitemap-0.xml" && asked++ === 0) request.socket.destroy();
  });
  origins = [site];
});

/** A site of one page, which has a folder stand where the desktop's sheet is to be written once it is opened. */
const siteWithoutSheet = (page: string) =>
  siteOf(
    {
      "/only": () => {
        mkdirSync(join(out, "sheet-1280.png"), { recursive: true });
        return page;
      },
    },
    PLAIN,
  );

Given("a site with a broken page, where no sheet of the desktop's pictures can be made", async () => {
  origins = [await siteWithoutSheet(BROKEN)];
});

Given("a site with nothing wrong, where no sheet of the desktop's pictures can be made", async () => {
  origins = [await siteWithoutSheet(PLAIN)];
});

/** Runs the look at the sites of this scenario, as `pnpm run live` does. */
async function lookAtThem(...options: string[]) {
  out = mkdtempSync(join(tmpdir(), "weft-live-"));
  // A debugging port for each worker's Chrome: several scenarios look at once.
  const own = ["--out", out, "--chrome-port", String(4420 + test.info().parallelIndex)];
  const args = ["--experimental-strip-types", "--no-warnings", LIVE, ...origins, ...own, ...options];
  looked = await new Promise((done) => {
    execFile(process.execPath, args, (error, stdout, stderr) => {
      done({ code: error ? Number(error.code) : 0, said: stdout + stderr, pictures: readdirSync(out).sort() });
    });
  });
  rmSync(out, { recursive: true, force: true });
  closeServers();
}

When("what is deployed there is looked at", () => lookAtThem());

When("what is deployed there is looked at, with {int} seconds for each look", ({}, seconds: number) =>
  lookAtThem("--limit", String(seconds)),
);

When(
  "what is deployed there is looked at, with {int} seconds to load a page and {int} for its picture",
  ({}, load: number, picture: number) => lookAtThem("--load", String(load), "--picture", String(picture)),
);

Then("the look fails, naming the broken page with each of its faults and the unknown address", () => {
  const [site] = origins;
  expect(looked.code, looked.said).toBe(1);
  for (const fault of [
    `${site}/broken at 1280px`,
    `${site}/broken at 375px`,
    `404 from GET ${site}/gone.js`,
    "console error: said so",
    "uncaught error: fell over",
    "sideways",
    "a button in the browser's own look",
    `a stretched button: "Copy" is 300px wide`,
    `words run together: "It listens on Weft'sPORT"`,
    "the header stands on 2 lines as it came: Weft / Deploy",
    `${site}/no-such-page-of-weft at 1280px\n  answered 404 with nothing in it: an empty page`,
    "6 looks in",
    "4 with something wrong",
  ]) {
    expect(looked.said).toContain(fault);
  }
});

Then("it finds nothing wrong with the dashboard, whose refusals to somebody signed out are right", () => {
  expect(looked.said).not.toContain(origins[1]);
});

Then("there is a picture of every page at both widths, and a sheet of each width's", () => {
  const pictures = ["app", "broken", "no-such-page-of-weft", "sheet"];
  expect(looked.pictures).toEqual(pictures.flatMap((name) => [`${name}-1280.png`, `${name}-375.png`]));
});

Then(
  "the look fails, naming at both widths the page whose look did not end in {int} seconds, and no other",
  ({}, seconds: number) => {
    expect(looked.code, looked.said).toBe(1);
    for (const width of [1280, 375]) {
      expect(looked.said).toContain(`${origins[0]}/stuck at ${width}px\n  its look did not end within ${seconds} s\n`);
    }
    expect(looked.said).toContain("6 looks in");
    expect(looked.said).toContain("2 with something wrong");
  },
);

Then("there is a picture of every other page at both widths, and a sheet of each width's", () => {
  const pictures = ["good", "no-such-page-of-weft", "sheet"];
  expect(looked.pictures).toEqual(pictures.flatMap((name) => [`${name}-1280.png`, `${name}-375.png`]));
});

/** The lines that say a page was looked at once more. */
const lookedAtTwice = () => looked.said.match(/^.* looked at once more$/gm) ?? [];

Then("it says which page it looked at twice, and at which width", () => {
  // Which width opened it first is chance: it is one of them, and once.
  const twice = lookedAtTwice();
  expect(twice, looked.said).toHaveLength(1);
  expect(twice[0]).toMatch(/\/once at (1280|375)px: its look did not end within 5 s, looked at once more$/);
});

When("the unknown address is opened and Chrome's own page for it is waited for", async ({ page }) => {
  await expect(page.goto(`${origins[0]}/no-such-page-of-weft`)).rejects.toThrow("ERR_HTTP_RESPONSE_CODE_FAILURE");
  await chromesOwnPage(page);
  closeServers();
});

Then("Chrome's own page is there to photograph", async ({ page }) => {
  expect(page.url()).toBe("chrome-error://chromewebdata/");
  expect((await page.screenshot()).length).toBeGreaterThan(0);
});

Then("the look finds nothing wrong", () => {
  expect(looked.code, looked.said).toBe(0);
});

Then("every question the tool's API was asked came from {string}", ({}, source: string) => {
  // One at least at each width: a look that asked nothing would have shown nothing.
  expect(askedBy.length).toBeGreaterThanOrEqual(2);
  expect(new Set(askedBy)).toEqual(new Set([source]));
});

Then(
  "it says at once which page gave no picture and which did not finish loading, at which width, and nothing twice",
  () => {
    const [noPicture, unfinished, ...more] = lookedAtTwice().sort();
    expect(noPicture).toMatch(
      /\/no-picture at (1280|375)px: Chrome gave no picture of it within 5 s, looked at once more$/,
    );
    expect(unfinished).toMatch(
      /\/unfinished at (1280|375)px: it did not finish loading within 5 s, looked at once more$/,
    );
    expect(more).toEqual([]);
    expect(looked.said.indexOf("looked at once more")).toBeLessThan(looked.said.indexOf("6 looks in"));
  },
);

Then("it says where Chrome's threads stood when it gave no picture", () => {
  expect(looked.said).toMatch(
    /^What Chrome did as it gave no picture of http\S+\/no-picture at (1280|375)px:\n {2}version: /m,
  );
  // Only Linux says where a thread stands.
  if (process.platform === "linux") expect(looked.said).toMatch(/^ {2}threads: .*renderer \d+ /m);
});

Then("the look fails, naming at both widths the page without a picture and the one that did not finish loading", () => {
  expect(looked.code, looked.said).toBe(1);
  for (const width of [1280, 375]) {
    const at = `at ${width}px\n  `;
    expect(looked.said).toContain(`${origins[0]}/no-picture ${at}Chrome gave no picture of it within 5 s\n`);
    expect(looked.said).toContain(`${origins[0]}/unfinished ${at}it did not finish loading within 5 s\n`);
  }
  expect(lookedAtTwice()).toHaveLength(4);
  expect(looked.said).toContain("8 looks in");
  expect(looked.said).toContain("4 with something wrong");
});

Then("the look fails, naming the error and the missing picture, and looked at no page twice", () => {
  expect(looked.code, looked.said).toBe(1);
  for (const width of [1280, 375]) {
    expect(looked.said).toContain(`${origins[0]}/both at ${width}px\n  console error: said so`);
  }
  expect(looked.said.match(/^ {2}Chrome gave no picture of it within 5 s$/gm), looked.said).toHaveLength(2);
  expect(lookedAtTwice()).toEqual([]);
});

Then("it says that it asked for the list once more", () => {
  expect(looked.said).toContain(`${origins[0]}/sitemap-0.xml gave no answer, asked once more`);
});

const NO_SHEET = "There is no sheet of the pictures at 1280px: ";

Then("what is wrong with the broken page is said before the sheet that could not be made is named", () => {
  expect(looked.code, looked.said).toBe(1);
  const fault = looked.said.indexOf(`${origins[0]}/only at 1280px\n`);
  expect(fault, looked.said).toBeGreaterThanOrEqual(0);
  expect(looked.said.indexOf(NO_SHEET), looked.said).toBeGreaterThan(fault);
});

Then("it names the sheet that could not be made", () => {
  expect(looked.said).toContain(NO_SHEET);
});
