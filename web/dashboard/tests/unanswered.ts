// What the browser was doing when a scenario ran out of its time (issue 580: a page answered nothing any more, and the
// job's log could not say whether Chrome did, or whether the page's process was at work or stood still). A reporter, so
// it runs outside the process the scenario runs in, and asks over a connection of its own: Chrome's debugging port,
// beside the pipe Playwright drives it through. It asks just before the time is up, while the page is still there, and
// says what it heard only if the scenario then does run out. A scenario that ends in time is never asked about.

import { execFile } from "node:child_process";
import { readdirSync, readFileSync, readlinkSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";

import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";

/** How long before a scenario's time is up it asks: the two answers it waits for, one after the other. */
const ASKED_BEFORE_MS = 2_000;
const ANSWER_MS = 1_000;
/** What a process used of one processor, in percent, from which it counts as busy. */
const BUSY = 50;

/** Has `ask` run in `ms` milliseconds. The tests, which cannot tell how late a timer is, run it themselves. */
type Later = (ask: () => void, ms: number) => NodeJS.Timeout | undefined;

export default class Unanswered implements Reporter {
  readonly #port: number;
  readonly #later: Later;
  readonly #print: (line: string) => void;
  readonly #printing: Promise<void>[] = [];
  #timer: NodeJS.Timeout | undefined;
  #heard: Promise<string[]> | undefined;

  constructor({
    port,
    print = console.log,
    later = setTimeout,
  }: {
    port: number;
    print?: (line: string) => void;
    later?: Later;
  }) {
    this.#port = port;
    this.#later = later;
    this.#print = print;
  }

  onTestBegin(test: Pick<TestCase, "timeout">): void {
    this.#heard = undefined;
    clearTimeout(this.#timer);
    if (test.timeout === 0) return;
    const ask = () => {
      this.#heard = whatChromeDoes(this.#port).catch((why: unknown) => [`it could not be asked: ${String(why)}`]);
    };
    this.#timer = this.#later(ask, Math.max(0, test.timeout - ASKED_BEFORE_MS));
  }

  onTestEnd(test: Pick<TestCase, "title">, result: Pick<TestResult, "status">): void {
    clearTimeout(this.#timer);
    if (result.status !== "timedOut" || !this.#heard) return;
    const say = (lines: string[]) => {
      this.#print(`What the browser did just before "${test.title}" ran out of its time:`);
      for (const line of lines) this.#print(`  ${line}`);
    };
    this.#printing.push(this.#heard.then(say));
  }

  async onEnd(): Promise<void> {
    await Promise.all(this.#printing);
  }
}

/** The version of the Chrome whose debugging port is `port`, whether it and its pages answer, and what its processes use. */
export async function whatChromeDoes(port: number): Promise<string[]> {
  const [version, answers, processes] = await Promise.all([versionOf(port), whoAnswers(port), whatIsBusy(port)]);
  return [`version: ${version}`, ...answers, `processes: ${processes}`];
}

async function whoAnswers(port: number): Promise<string[]> {
  const began = Date.now();
  const said = (who: string, method: string, ms: number | undefined) =>
    `${who}: ${ms === undefined ? `no answer to ${method} within ${ANSWER_MS} ms` : `answers ${method} in ${ms} ms`}`;
  const signal = AbortSignal.timeout(ANSWER_MS);
  const read = async (what: string) => (await fetch(`http://127.0.0.1:${port}/json/${what}`, { signal })).json();
  let browser: { webSocketDebuggerUrl: string };
  let targets: { type: string; url: string; webSocketDebuggerUrl: string }[];
  try {
    [browser, targets] = (await Promise.all([read("version"), read("list")])) as [typeof browser, typeof targets];
  } catch (why) {
    if (!signal.aborted) return [`browser: its debugging port is closed (${String(why)})`];
    return [said("browser", "Browser.getVersion", undefined), "page: not asked, as only the browser can pass it on"];
  }
  const pages = targets.filter((target) => target.type === "page");
  const left = () => ANSWER_MS * 2 - (Date.now() - began);
  return Promise.all([
    asked(browser.webSocketDebuggerUrl, "Browser.getVersion", {}, left()).then((ms) =>
      said("browser", "Browser.getVersion", ms),
    ),
    ...pages.map(async (page) => {
      const ms = await asked(page.webSocketDebuggerUrl, "Runtime.evaluate", { expression: "1" }, left());
      // Its path alone: what follows it can hold a grant.
      return said(`page ${new URL(page.url).pathname}`, "Runtime.evaluate", ms);
    }),
  ]);
}

/** In how many milliseconds `method` was answered at `address`; undefined when it was not within `limit`. */
function asked(address: string, method: string, params: object, limit: number): Promise<number | undefined> {
  const began = Date.now();
  const socket = new WebSocket(address);
  return new Promise<number | undefined>((resolve) => {
    const late = setTimeout(() => resolve(undefined), limit);
    socket.onopen = () => socket.send(JSON.stringify({ id: 1, method, params }));
    socket.onmessage = () => {
      clearTimeout(late);
      resolve(Date.now() - began);
    };
  }).finally(() => socket.close());
}

interface Process {
  readonly pid: number;
  readonly parent: number;
  /** What Chrome calls it ("renderer" is a page's); undefined for the browser's own. */
  readonly type: string | undefined;
  /** Whether it was started with the debugging port. */
  readonly started: boolean;
  /** The processor time it used, in hundredths of a second, as Linux counts it. */
  readonly used: number;
}

/** The processes of the Chrome on `port`, from /proc, so that they are known when Chrome itself says nothing. */
function processes(port: number): Process[] {
  const all = new Map<number, Process>();
  for (const pid of readdirSync("/proc").filter((name) => /^\d+$/.test(name))) {
    try {
      const command = readFileSync(`/proc/${pid}/cmdline`, "utf8");
      // What follows the name, which is in brackets and may hold anything: the state, the parent, ...
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8")
        .replace(/^.*\) /s, "")
        .split(" ");
      all.set(Number(pid), {
        pid: Number(pid),
        parent: Number(stat[1]),
        type: /--type=([\w-]+)/.exec(command)?.[1],
        started: new RegExp(`--remote-debugging-port=${port}(?!\\d)`).test(command),
        used: Number(stat[11]) + Number(stat[12]),
      });
    } catch {
      // It ended while the others were read.
    }
  }
  const isChromes = (one: Process | undefined): boolean =>
    one !== undefined && (one.started || isChromes(all.get(one.parent)));
  const chromes = [...all.values()].filter(isChromes);
  // Without a type: the browser's own, which the others come from, and what a script that started it runs.
  return chromes.filter((one) => one.type ?? chromes.some((by) => by.type && by.parent === one.pid));
}

async function whatIsBusy(port: number): Promise<string> {
  if (process.platform !== "linux") return "not known, as only Linux has /proc";
  const before = new Map(processes(port).map((one) => [one.pid, one.used]));
  const began = Date.now();
  await sleep(ANSWER_MS);
  const hundredths = (Date.now() - began) / 10;
  const said = processes(port)
    .filter((one) => one.type !== "zygote" && before.has(one.pid))
    .map((one) => {
      const share = Math.round(((one.used - (before.get(one.pid) ?? 0)) / hundredths) * 100);
      return `${one.type ?? "browser"} ${one.pid} ${share >= BUSY ? "busy" : "waiting"} (${share}%)`;
    });
  return said.join(", ") || "none is left";
}

function versionOf(port: number): Promise<string> {
  if (process.platform !== "linux") return Promise.resolve("not known, as only Linux has /proc");
  const browser = processes(port).find((one) => one.type === undefined);
  if (!browser) return Promise.resolve("not known, as no Chrome runs");
  return new Promise((resolve) => {
    execFile(readlinkSync(`/proc/${browser.pid}/exe`), ["--version"], { timeout: 5_000 }, (why, out) =>
      resolve(why ? `not known: ${why.message}` : out.trim()),
    );
  });
}
