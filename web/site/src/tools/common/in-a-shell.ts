// For the tools' tests: a paste run by a real shell, with a stand-in for `weft` that writes down what it was given and
// refuses what the control plane does. What a visitor copies is held to what a shell makes of it, not to how it looks.
// A test of quoting puts nothing in a value that would do harm were the quoting wrong: at most a file made here.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** Each `weft` call: its words, and for a variable set with no value what it read on standard input. */
export interface Call {
  words: string[];
  stdin?: string;
}

/** `$#` words, each ended by a NUL, then standard input where `env set` was given no value, as the CLI reads it. */
const STAND_IN = `weft() {
  for word in "$@"; do printf '%s\\0' "$word" >> calls; done
  case "$1 $2 $#" in "env set 4" | "env set 5") [ "$5" != "--no-redeploy" ] && [ $# = 5 ] || { printf '<' >> calls; cat >> calls; } ;; esac
  printf '\\0\\0' >> calls
}
`;

/** Runs `paste` in a folder of its own, its home too, that holds `files`, with `typed` after it, and tells what `weft`
 *  was called with and which files the paste made. The shell reads both from its standard input a line at a time, as it
 *  reads a terminal: a command that reads its input to the end is given what of the paste the shell had not read yet. */
export function inAShell(
  paste: string,
  files: Record<string, string> = {},
  typed = "",
): { calls: Call[]; made: string[] } {
  const folder = mkdtempSync(join(tmpdir(), "weft-tools-"));
  try {
    const held = { ...files, calls: "", "stand-in": STAND_IN };
    for (const [name, text] of Object.entries(held)) writeFileSync(join(folder, name), text);
    const input = `. ./stand-in\n${paste}\n${typed}`;
    const env = { PATH: "/usr/bin:/bin", HOME: folder };
    execFileSync("bash", ["--noprofile", "--norc"], { cwd: folder, env, input, timeout: 10_000 });
    const calls = readFileSync(join(folder, "calls"), "utf8").split("\0\0").slice(0, -1);
    const read = calls.map((call) => {
      const words = call.replace(/^\0/, "").split("\0");
      const last = words.at(-1) ?? "";
      return last.startsWith("<") ? { words: words.slice(0, -1), stdin: last.slice(1) } : { words };
    });
    return { calls: read, made: readdirSync(folder).filter((name) => !(name in held)) };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}
