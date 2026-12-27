// Run by tests/shards.mjs once its first shard has ended: it starts browsers of its own.

import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { after, before, describe, test } from "node:test";

import { chromium, type Browser, type Page } from "@playwright/test";

import Unanswered from "../unanswered.ts";

// Serves an empty page, and never answers `/never`.
const site = createServer((request, response) => {
  if (request.url !== "/never") response.setHeader("content-type", "text/html").end("<title>made to hang</title>");
});
let address = "";

// Two endless loops that share one processor with the pages made to hang, so that a page never gets half of it: what the
// log says of a page may not depend on what else runs. Each has a session of its own, as Linux shares by session.
const crowded = /Cpus_allowed_list:\s*(\d+)/.exec(readFileSync("/proc/self/status", "utf8"))?.[1] ?? "0";
const crowd: ChildProcess[] = [];

before(async () => {
  for (let i = 0; i < 2; i++) {
    const loop = ["60", "taskset", "-c", crowded, "sh", "-c", "echo begun; while :; do :; done"];
    crowd.push(spawn("timeout", loop, { detached: true, stdio: ["ignore", "pipe", "inherit"] }));
  }
  await Promise.all(crowd.map((loop) => once(loop.stdout!, "data")));
  await new Promise<void>((resolve) => site.listen(0, "127.0.0.1", resolve));
  address = `http://127.0.0.1:${(site.address() as AddressInfo).port}/hung?grant=made-up`;
});
after(() => {
  crowd.forEach((loop) => loop.kill());
  site.closeAllConnections();
  site.close();
});

/**
 * A reporter that asks as soon as a scenario begins, and not by a timer: no wait here is a guess at how fast this machine
 * is, or at which of two timers it runs first. When it would have asked is held in `later`.
 */
function asksAtOnce(port: number, lines: string[]): Unanswered {
  const later = (ask: () => void, ms: number) => {
    assert.equal(ms, 28_000, "it asks two seconds before the scenario's time is up");
    ask();
    return undefined;
  };
  return new Unanswered({ port, print: (line) => lines.push(line), later });
}

/**
 * What the log says of a scenario that runs out of its time once `hang` was done to its page. What `hang` returns undoes
 * it, once all is said and the browser is to close. Each test has a `port` of its own below 4710, where the shards' begin
 * (playwright.config.ts): it runs beside however many of them there are.
 */
async function said(port: number, hang: (page: Page) => Promise<() => void>): Promise<string> {
  const lines: string[] = [];
  const reporter = asksAtOnce(port, lines);
  let undo = () => {};
  const browser: Browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH || undefined,
    args: ["--no-sandbox", `--remote-debugging-port=${port}`],
  });
  try {
    const page = await browser.newPage();
    await page.goto(address);
    undo = await hang(page);
    reporter.onTestBegin({ timeout: 30_000 });
    reporter.onTestEnd({ title: "a page made to hang" }, { status: "timedOut" });
    await reporter.onEnd();
  } finally {
    undo();
    await browser.close();
  }
  return lines.join("\n");
}

/** Leaves the page no processor but the crowded one. */
async function crowdIn(page: Page): Promise<void> {
  const chrome = await page.context().browser()!.newBrowserCDPSession();
  const { processInfo } = await chrome.send("SystemInfo.getProcessInfo");
  for (const { id } of processInfo.filter((one) => one.type === "renderer")) {
    execFileSync("taskset", ["-a", "-c", "-p", crowded, String(id)]);
  }
}

/**
 * Runs `script` in the crowded page, whose answer never comes, and is done once `begun` shows that the page is at it: asked any
 * sooner, the page still answers. What the script says once the browser is closed is of no interest.
 */
const never = (script: string, begun: (page: Page) => Promise<unknown>) => async (page: Page) => {
  await crowdIn(page);
  const began = begun(page);
  page.evaluate(script).catch(() => undefined);
  await began;
  return () => {};
};

// CI run 51431974561: `page.setViewportSize: Test timeout of 30000ms exceeded.`, and nothing of what Chrome was doing.
// Side by side, as each mostly waits.
describe("a scenario that runs out of its time", { concurrency: true }, () => {
  test("a page that runs without end is busy, and the browser still answers", async () => {
    const log = await said(
      4691,
      never("console.log('begun'); for (;;);", (page) => page.waitForEvent("console")),
    );
    assert.match(log, /just before "a page made to hang" ran out of its time/);
    assert.match(log, /version: .*Chrom\w+ .*\d+\.\d+\.\d+\.\d+/);
    assert.match(log, /browser: answers Browser\.getVersion in \d+ ms/);
    assert.match(log, /page \/hung: no answer to Runtime\.evaluate within/);
    const gets = /renderer \d+ busy \(wants a processor \d+%, gets (\d+)%\)/.exec(log)?.[1];
    assert.ok(Number(gets) < 50, `busy, though others keep it from the processor: ${log}`);
    assert.equal(
      log.match(/browser \d+ (busy|waiting)/g)?.length,
      1,
      "what a script that starts Chrome runs is not the browser",
    );
    assert.doesNotMatch(log, /made-up/, "the page's grant stays out of the log");
  });

  test("a page that waits for what never comes answers nothing, and is not busy", async () => {
    const ask = "const r = new XMLHttpRequest(); r.open('GET', '/never', false); r.send();";
    const log = await said(
      4692,
      never(ask, (page) => page.waitForRequest("**/never")),
    );
    assert.match(log, /browser: answers Browser\.getVersion in \d+ ms/);
    assert.match(log, /page \/hung: no answer to Runtime\.evaluate within/);
    assert.match(log, /renderer \d+ waiting/);
    assert.doesNotMatch(log, /renderer \d+ busy/);
    // CI run 52131748093: a page like this, every process "waiting (wants a processor 0%, gets 0%)", and not on what.
    const threads = log.split("\n").filter((line) => line.startsWith("  threads: "));
    const alone = /^ {2}threads: renderer \d+ \w+: waits in \w+, called from (.*)$/;
    const calls = threads.flatMap((line) => alone.exec(line)?.[1]?.split(" ") ?? []);
    const chromes = calls.filter((call) => /^chrom\S*\+0x[0-9a-f]+$/.test(call));
    assert.ok(chromes.length >= 8, `the page's thread stands where no idle one does, and its calls are said: ${log}`);
    for (const line of threads) {
      const only = /^ {2}threads: [^:]+: (runs|waits in [\w.]+, called from( ?[\w.+-]+\+0x[0-9a-f]+)+)$/;
      assert.match(line, only, "every thread could be read, and nothing is said of a stack but the calls on it");
    }
  });

  test("a page that answers has no stacks in the log", async () => {
    const log = await said(4695, () => Promise.resolve(() => {}));
    assert.match(log, /page \/hung: answers Runtime\.evaluate in \d+ ms/);
    assert.doesNotMatch(log, /threads: /);
  });

  test("a browser that stands still answers nothing, and its version is known all the same", async () => {
    const stop = async () => {
      const pids = execFileSync("pgrep", ["-f", "--", "--remote-debugging-port=4693"], { encoding: "utf8" });
      const own = pids.trim().split("\n").map(Number);
      own.forEach((pid) => process.kill(pid, "SIGSTOP"));
      return () => own.forEach((pid) => process.kill(pid, "SIGCONT"));
    };
    const log = await said(4693, stop);
    assert.match(log, /version: .*\d+\.\d+\.\d+\.\d+/);
    assert.match(log, /browser: no answer to Browser\.getVersion within/);
    assert.match(log, /browser \d+ waiting/);
  });

  test("a browser that is gone is said to be, and a scenario that ends in time says nothing", async () => {
    const lines: string[] = [];
    const reporter = asksAtOnce(4694, lines);
    for (const status of ["passed", "timedOut"] as const) {
      assert.deepEqual(lines, []);
      reporter.onTestBegin({ timeout: 30_000 });
      reporter.onTestEnd({ title: "a page made to hang" }, { status });
      await reporter.onEnd();
    }
    assert.match(lines.join("\n"), /browser: its debugging port is closed/);
  });
});
