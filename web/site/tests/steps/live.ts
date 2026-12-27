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
import { expect } from "@playwright/test";

import { BROKEN, DASHBOARD, NO_PICTURE, PLAIN, SILENT, STUCK, TOOL, UNFINISHED } from "../live-pages";
import { Given, Then, When } from "./common";

const LIVE = fileURLToPath(new URL("../live.mjs", import.meta.url));

/** What a look came to: how it ended, all it said, and the pictures it wrote. */
interface Looked {
  readonly code: number;
  readonly said: string;
  readonly pictures: string[];
}

/** Who the tool's API was told is asking, a question at a time. */
let askedBy: unknown[] = [];

/** The sites up for this scenario, and what the look at them came to. */
let servers: Server[] = [];
let origins: string[] = [];
/** Where the look under way writes its pictures. */
let out = "";
let looked: Looked;
/** What each of two looks at once came to. */
let both: Looked[] = [];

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

Given("a site with a page that says an error and then never draws another frame", async () => {
  origins = [await siteOf({ "/both": `${STUCK}<script>console.error("said so")</script>` }, PLAIN)];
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

/** Runs the look at the sites of this scenario, as `pnpm run live` does, its pictures written to `folder`. */
function look(folder: string, options: string[]): Promise<Looked> {
  const args = ["--experimental-strip-types", "--no-warnings", LIVE, ...origins, "--out", folder, ...options];
  return new Promise((done) => {
    execFile(process.execPath, args, (error, stdout, stderr) => {
      const pictures = readdirSync(folder).sort();
      rmSync(folder, { recursive: true, force: true });
      done({ code: error ? Number(error.code) : 0, said: stdout + stderr, pictures });
    });
  });
}

const newFolder = () => mkdtempSync(join(tmpdir(), "weft-live-"));

async function lookAtThem(...options: string[]) {
  out = newFolder();
  looked = await look(out, options);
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

When(
  "what is deployed there is looked at twice at once, with {int} seconds to load a page and {int} for its picture",
  async ({}, load: number, picture: number) => {
    const options = ["--load", String(load), "--picture", String(picture)];
    both = await Promise.all([look(newFolder(), options), look(newFolder(), options)]);
    closeServers();
  },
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
const lookedAtTwice = ({ said }: Looked) => said.match(/^.* looked at once more$/gm) ?? [];

Then("it says which page it looked at twice, and at which width", () => {
  // Which width opened it first is chance: it is one of them, and once.
  const twice = lookedAtTwice(looked);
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
    const [noPicture, unfinished, ...more] = lookedAtTwice(looked).sort();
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
  expect(lookedAtTwice(looked)).toHaveLength(4);
  expect(looked.said).toContain("8 looks in");
  expect(looked.said).toContain("4 with something wrong");
});

/** The processes of Chrome whose threads a look said the place of. */
const chromesOf = ({ said }: Looked) => new Set(said.match(/(?<=^ {2}threads: .*)\b(?:renderer|browser) \d+/gm));

Then("each says where the threads of its own Chrome stood", () => {
  for (const { said } of both) expect(said).toMatch(/^ {2}version: .*Chrome/m);
  // Only Linux says where a thread stands.
  if (process.platform !== "linux") return;
  const [one, other] = both.map(chromesOf);
  expect(one?.size, both[0]?.said).toBeGreaterThan(0);
  expect(other?.size, both[1]?.said).toBeGreaterThan(0);
  expect([...(one ?? [])].filter((process) => other?.has(process))).toEqual([]);
});

/** That a look named the page that says an error and gives no picture with both, after one look at each width. */
function namesErrorAndPicture(looked: Looked) {
  expect(looked.code, looked.said).toBe(1);
  for (const width of [1280, 375]) {
    expect(looked.said).toContain(`${origins[0]}/both at ${width}px\n  console error: said so`);
  }
  expect(looked.said.match(/^ {2}Chrome gave no picture of it within 5 s$/gm), looked.said).toHaveLength(2);
  expect(lookedAtTwice(looked)).toEqual([]);
}

Then("the look fails, naming the error and the missing picture, and looked at no page twice", () =>
  namesErrorAndPicture(looked),
);

Then("both looks fail, naming the error and the missing picture", () => {
  expect(both).toHaveLength(2);
  both.forEach(namesErrorAndPicture);
});

Then(
  "the look fails, naming the error and the look that did not end in {int} seconds, and looked at no page twice",
  ({}, seconds: number) => {
    expect(looked.code, looked.said).toBe(1);
    for (const width of [1280, 375]) {
      expect(looked.said).toContain(`${origins[0]}/both at ${width}px\n  console error: said so`);
    }
    const unended = looked.said.split("\n").filter((line) => line === `  its look did not end within ${seconds} s`);
    expect(unended, looked.said).toHaveLength(2);
    expect(lookedAtTwice(looked)).toEqual([]);
  },
);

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
