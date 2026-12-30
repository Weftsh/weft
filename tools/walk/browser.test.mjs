// What is wrong with one page is said of that page, and never keeps what is wrong with the others from being said.
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import test, { after } from "node:test";

// A folder of this run alone: pictures an older one left would pass for this one's, and may be another user's.
const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-browser-"));
after(() => fs.rmSync(out, { recursive: true, force: true }));
Object.assign(process.env, { WALK_OUT: path.join(out, "walk"), WEFT_E2E: path.join(out, "e2e") });
const { chromium, close, lookAtEach, person, shot, statusLines } = await import("./browser.mjs");

// CI run 52131748093: `page.setViewportSize: Test ended.`, about once in 1,800 loads (docs/solutions/chrome-page-answers-nothing.md).
// Here and not beside the dashboard's own test of it: a change to any of these files runs this one.
test("every Chrome whose pages are resized is started with the switch that keeps it from hanging", () => {
  const root = path.join(import.meta.dirname, "../..");
  for (const file of ["web/dashboard/tests/chrome-args.ts", "web/site/playwright.config.ts", "web/site/tests/live.mjs", "tools/walk/browser.mjs"]) {
    const code = fs.readFileSync(path.join(root, file), "utf8").replace(/^\s*(\/\/|\*).*$/gm, "");
    assert.ok(code.includes('"--disable-main-frame-before-activation"'), `${file} starts Chrome without it`);
  }
});

// Busy for ever from the moment its picture is begun: the browser makes the window as tall as the page for it.
const STUCK = '<p style="height: 3000px">Here</p><script>addEventListener("resize", () => { for (;;); })</script>';
const PAGES = {
  "/stuck": `<!doctype html><title>Stuck</title>${STUCK}`,
  "/wide": '<!doctype html><title>Wide</title><p style="width: 3000px">Here</p>',
  "/loud": '<!doctype html><title>Loud</title><p>Here</p><script>console.error("a word is missing")</script>',
  "/good": "<!doctype html><title>Good</title><p>Here</p>",
  // As the Servers page is while `Confirm` works: the UI SDK tells a screen reader so, in a line of its own.
  "/drained": '<!doctype html><title>Drained</title><div role="status">Moving rove from srv_b to srv_c.</div><div role="status" aria-live="polite" aria-atomic="true" data-ui-sdk-announcer>Drain srv_b…</div>',
};
/** The pages above on a server of their own, whose address `use` is given, and which goes with the browser once it is done. */
async function served(use) {
  const server = http.createServer((asked, answer) => {
    const page = PAGES[asked.url];
    answer.writeHead(page ? 200 : 404, { "content-type": "text/html" }).end(page);
  });
  await new Promise((up) => server.listen(0, "127.0.0.1", up));
  try {
    await use(`http://127.0.0.1:${server.address().port}`);
  } finally {
    await close();
    server.closeAllConnections();
    server.close();
  }
}
test("a page that gives no picture is named with its width, and the pages after it are looked at all the same", () => served(async (at) => {
  const pages = ["/stuck", "/wide", "/loud", "/good"].map((name) => [name, `${at}${name}`]);
  // The one browser first: two asked for at once start two, and one of them is never closed.
  await chromium();
  const looks = [1280, 375].map(async (width) => {
    const page = await person({ width });
    page.setDefaultTimeout(3000);
    return lookAtEach(page, pages, { look: (tab, name) => shot(tab, `look-${width}${name.replace("/", "-")}`), counts: (met) => !/favicon/.test(met) });
  });
  for (const [i, faults] of (await Promise.all(looks)).entries()) {
    const width = [1280, 375][i];
    assert.deepEqual(faults.map((fault) => fault.replace(/(?<=scrolls )\d+|(?<=Timeout )\d+/, "<n>").replace(/ \(http.*/, "")), [
      `/stuck at ${width}: no picture of ${at}/stuck at ${width}: page.screenshot: Timeout <n>ms exceeded.`,
      `/wide at ${width}: scrolls <n> px sideways`,
      `/loud at ${width}: console: a word is missing`,
    ]);
    for (const name of ["wide", "loud", "good"]) assert.ok(fs.existsSync(`${out}/walk/shots/look-${width}-${name}.png`), `no picture of ${name} at ${width}`);
  }
}));

// Heavy run 52771290048: the note was looked for by an id that the announcement held too, and one was asked for where there were two.
test("a page's status lines are the ones a person sees, without what is announced to a screen reader", () => served(async (at) => {
  const page = await person();
  await page.goto(`${at}/drained`);
  assert.equal(await page.getByRole("status").filter({ hasText: "srv_b" }).count(), 2);
  assert.deepEqual(await statusLines(page).filter({ hasText: "srv_b" }).allInnerTexts(), ["Moving rove from srv_b to srv_c."]);
}));
