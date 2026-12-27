// Where each thread of a process stands: which calls it is in, as offsets into the program, and what it waits for in the
// kernel. For a page that answers nothing though its process does no work (issue 1485): only its stacks say on what it
// waits. They are read from /proc, with nothing installed and nothing stopped, and hold addresses alone, never what else
// lies on a stack, so a public log may show them. docs/solutions/chrome-page-answers-nothing.md turns them into names.

import { closeSync, existsSync, openSync, readdirSync, readFileSync, readSync } from "node:fs";
import { basename } from "node:path";

/** How much of a stack is read, in bytes from where the thread stands, and how many of its calls are said. */
const READ = 256 * 1024;
const CALLS = 32;
/** The calls that have to follow from one another before they count as a stack, and not as what an earlier call left. */
const LINKED = 3;

interface Mapping {
  readonly start: number;
  readonly end: number;
  readonly runs: boolean;
  /** The file it is of, by its name alone, and where that file begins in memory. */
  readonly file: string;
  readonly base: number;
}

function mappingsOf(pid: number): Mapping[] {
  const bases = new Map<string, number>();
  return readFileSync(`/proc/${pid}/maps`, "utf8")
    .trimEnd()
    .split("\n")
    .map((line) => {
      const [, start = "", end = "", may = "", path = ""] = /^(\w+)-(\w+) (\S+) \S+ \S+ \d+ *(.*)$/.exec(line) ?? [];
      const at = parseInt(start, 16);
      if (!bases.has(path)) bases.set(path, at);
      const file = path.startsWith("/") ? basename(path) : "";
      return { start: at, end: parseInt(end, 16), runs: may[2] === "x", file, base: bases.get(path) ?? at };
    });
}

/**
 * Where the threads of `processes` stand, by what a process is called: a line for each place, with who is there, so that
 * the idle ones, which stand in the same few places, take a few lines in all.
 */
export function whereThreadsStand(processes: ReadonlyMap<string, number>): string[] {
  const places = new Map<string, string[]>();
  const add = (who: string, place: string) => places.set(place, [...(places.get(place) ?? []), who]);
  for (const [name, pid] of processes) {
    try {
      for (const [thread, place] of stacksOf(pid)) add(`${name} ${thread}`, place);
    } catch (why) {
      add(name, `could not be read: ${String(why)}`);
    }
  }
  return [...places].map(([place, who]) => `${who.join(", ")}: ${place}`);
}

/**
 * The name of each thread of `pid`, with what it waits for and its calls from the innermost out. Chrome keeps the address
 * of the caller's frame at the start of each frame, so its calls follow from one another; the C library's own, innermost,
 * may be missing, and the first may be one that has already returned.
 */
function stacksOf(pid: number): [thread: string, place: string][] {
  const mappings = mappingsOf(pid);
  const within = (at: number) => mappings.find(({ start, end }) => at >= start && at < end);
  const said = (at: number) => {
    const code = within(at);
    return code?.runs && code.file ? `${code.file}+0x${(at - code.base).toString(16)}` : undefined;
  };
  const memory = openSync(`/proc/${pid}/mem`, "r");
  try {
    return readdirSync(`/proc/${pid}/task`).flatMap((thread): [string, string][] => {
      const of = (what: string) => readFileSync(`/proc/${pid}/task/${thread}/${what}`, "utf8").trim();
      try {
        const who = of("comm");
        // The system call and its arguments, then where the stack and the program stand.
        const [stack, program] = of("syscall").split(" ").slice(-2).map(Number);
        if (!stack || !program) return [[who, "runs"]];
        const calls = callsFrom(memory, stack, within(stack)?.end ?? stack, said);
        const at = [said(program), ...calls].filter(Boolean).join(" ");
        return [[who, `waits in ${of("wchan")}, called from ${at}`]];
      } catch (why) {
        // Else it ended while the others were read.
        return existsSync(`/proc/${pid}/task/${thread}`) ? [[thread, `could not be read: ${String(why)}`]] : [];
      }
    });
  } finally {
    closeSync(memory);
  }
}

function callsFrom(memory: number, from: number, end: number, said: (at: number) => string | undefined): string[] {
  const bytes = Buffer.alloc(Math.max(0, Math.min(READ, end - from)));
  const read = readSync(memory, bytes, 0, bytes.length, from);
  const word = (at: number) => (at >= from && at + 8 <= from + read ? Number(bytes.readBigUInt64LE(at - from)) : 0);
  for (let first = from; first < from + read; first += 8) {
    const calls: string[] = [];
    for (let frame = first; calls.length < CALLS;) {
      const call = said(word(frame + 8));
      if (!call) break;
      calls.push(call);
      const caller = word(frame);
      if (caller <= frame) break;
      frame = caller;
    }
    if (calls.length >= LINKED) return calls;
  }
  return [];
}
