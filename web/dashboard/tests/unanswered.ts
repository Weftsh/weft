// What the browser was doing when a scenario ran out of its time (issue 580: a page answered nothing any more, and the
// job's log could not say whether Chrome did, or whether the page's process was at work or stood still). A reporter, so
// it runs outside the process the scenario runs in, and asks over a connection of its own: Chrome's debugging port,
// beside the pipe Playwright drives it through. It asks just before the time is up, while the page is still there, and
// says what it heard only if the scenario then does run out. A scenario that ends in time is never asked about.

import { execFile } from "node:child_process";
import { existsSync, readdirSync, readFileSync, readlinkSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";

import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";

import { whereThreadsStand } from "./thread-stacks.ts";

/** What a page needs to answer: its own process, the one that draws for it, and the browser. */
const NEEDED = ["renderer", "gpu-process", undefined];

/** How long before a scenario's time is up it asks: the two answers it waits for, one after the other. */
const ASKED_BEFORE_MS = 2_000;
const ANSWER_MS = 1_000;
const NO_ANSWER = "no answer";
/** The part of the time, in percent, that a thread has to want a processor for its process to count as busy. */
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

/**
 * The version of the Chrome whose debugging port is `port`, whether it and its pages answer, and what its processes use.
 * When one does not answer, also where the threads of its processes stand: that a page waits does not say on what. With
 * `always`, in any case: a page that answers may still give no picture (web/site/tests/live.mjs). `startedWith` is the
 * argument no other Chrome here was started with: another one than the port for a Chrome that took a free port itself.
 */
export async function whatChromeDoes(
  port: number,
  { always = false, startedWith = `--remote-debugging-port=${port}` } = {},
): Promise<string[]> {
  const [version, answers, [busy, stand]] = await Promise.all([
    versionOf(startedWith),
    whoAnswers(port),
    whatIsBusy(startedWith),
  ]);
  return [`version: ${version}`, ...answers, `processes: ${busy}`, ...standing(answers, stand, always)];
}

/**
 * The lines of where threads `stand`, for the log: none when all of `answers` came, as they then say nothing, unless
 * they are `always` to be said.
 */
export function standing(answers: readonly string[], stand: readonly string[], always = false): string[] {
  return always || answers.some((line) => line.includes(NO_ANSWER)) ? stand.map((at) => `threads: ${at}`) : [];
}

async function whoAnswers(port: number): Promise<string[]> {
  const began = Date.now();
  const said = (who: string, method: string, ms: number | undefined) =>
    `${who}: ${ms === undefined ? `${NO_ANSWER} to ${method} within ${ANSWER_MS} ms` : `answers ${method} in ${ms} ms`}`;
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
  /** Whether it was started with the argument that is this Chrome's alone. */
  readonly started: boolean;
  /** When it was read, in milliseconds. */
  readonly at: number;
  readonly threads: ReadonlyMap<string, Thread>;
}

/** What Linux has counted for a thread since it began, in milliseconds. */
interface Thread {
  /** On a processor. */
  readonly ran: number;
  /** Ready to run, while others had the processors. */
  readonly queued: number;
}

function threadsOf(pid: string): Map<string, Thread> {
  const threads = new Map<string, Thread>();
  for (const id of readdirSync(`/proc/${pid}/task`)) {
    try {
      const [ran, queued] = readFileSync(`/proc/${pid}/task/${id}/schedstat`, "utf8").split(" ");
      threads.set(id, { ran: Number(ran) / 1e6, queued: Number(queued) / 1e6 });
    } catch {
      // It ended while the others were read.
    }
  }
  return threads;
}

/** The processes of the Chrome `startedWith` this argument, from /proc, so that they are known when it says nothing. */
function processes(startedWith: string): Process[] {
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
        // Its arguments, each up to a NUL, or up to a space where Chrome wrote its own title over them.
        started: command.split(/[\0 ]/).includes(startedWith),
        at: performance.now(),
        threads: threadsOf(pid),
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

/**
 * Busy is a process with a thread that wants a processor most of the time, whether it gets one or not: how much it gets
 * says as much of what else runs here, and a page in an endless loop got under half of one beside six other loops.
 */
async function whatIsBusy(startedWith: string): Promise<[busy: string, stand: string[]]> {
  if (!existsSync("/proc/self/schedstat")) return ["not known, as only Linux counts it, in /proc/<pid>/schedstat", []];
  const before = new Map(processes(startedWith).map((one) => [one.pid, one]));
  await sleep(ANSWER_MS);
  const now = processes(startedWith);
  // Read whether or not all answer, which is not known yet: once the scenario's time is up its page may be gone.
  const needed = now.filter(({ type }) => NEEDED.includes(type));
  const stand = whereThreadsStand(new Map(needed.map(({ pid, type }) => [`${type ?? "browser"} ${pid}`, pid])));
  const said = now.flatMap((one) => {
    const was = before.get(one.pid);
    if (!was || one.type === "zygote") return [];
    let [wants, gets] = [0, 0];
    for (const [id, counted] of one.threads) {
      const then = was.threads.get(id) ?? { ran: 0, queued: 0 };
      const ran = counted.ran - then.ran;
      wants = Math.max(wants, ran + counted.queued - then.queued);
      gets += ran;
    }
    const percent = (ms: number) => Math.round((ms / (one.at - was.at)) * 100);
    const state = percent(wants) >= BUSY ? "busy" : "waiting";
    return [
      `${one.type ?? "browser"} ${one.pid} ${state} (wants a processor ${percent(wants)}%, gets ${percent(gets)}%)`,
    ];
  });
  return [said.join(", ") || "none is left", stand];
}

function versionOf(startedWith: string): Promise<string> {
  if (process.platform !== "linux") return Promise.resolve("not known, as only Linux has /proc");
  const browser = processes(startedWith).find((one) => one.type === undefined);
  if (!browser) return Promise.resolve("not known, as no Chrome runs");
  return new Promise((resolve) => {
    execFile(readlinkSync(`/proc/${browser.pid}/exe`), ["--version"], { timeout: 5_000 }, (why, out) =>
      resolve(why ? `not known: ${why.message}` : out.trim()),
    );
  });
}
