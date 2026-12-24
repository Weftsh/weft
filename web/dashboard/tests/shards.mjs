// The dashboard's features in shards side by side (`WEFT_TEST_SHARDS`, three unless set): each a Playwright run of its
// own, with its own control planes and stand-ins on ports of its own (playwright.config.ts, `WEFT_TEST_SHARD`), so no
// scenario sees another shard's team. A scenario mostly waits on the browser: here, on four processors as CI's runner
// has, two took 110 s where one took 189 s, three 93 s where two took 116 s, and four 86 s, the processors then all
// busy, which is where races show. Each line a shard prints comes with its number; the run fails if any shard does.
// CI splits them across runners too: `WEFT_TEST_PART=2/2` is the second half, in as many shards again. Arguments are
// passed to every shard (`-- --grep "..."`), and a shard none of whose scenarios match passes. The tests that start a
// browser of their own (tests/browser) run once the first shard has ended, when its processor has nothing to do: before
// the shards or beside them as they start, they made the run longer.

import { spawn } from "node:child_process";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const playwright = join(here, "..", "node_modules", ".bin", "playwright");
const shards = Number(process.env.WEFT_TEST_SHARDS ?? "3");
const [part, parts] = (process.env.WEFT_TEST_PART ?? "1/1").split("/").map(Number);
if (!(part >= 1 && part <= parts)) throw new Error(`WEFT_TEST_PART is ${process.env.WEFT_TEST_PART}, not one like 1/2`);
const asked = process.argv.slice(2).filter((arg) => arg !== "--");
const extra = asked.length > 0 ? ["--pass-with-no-tests", ...asked] : [];

function run(name, command, args, env) {
  return new Promise((resolve) => {
    const child = spawn(command, args, {
      cwd: join(here, ".."),
      env: { ...process.env, ...env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    for (const stream of [child.stdout, child.stderr]) {
      createInterface({ input: stream }).on("line", (line) => console.log(`[${name}] ${line}`));
    }
    child.on("close", (code) => resolve(code === 0 ? 0 : 1));
  });
}

const running = Array.from({ length: shards }, (_, i) => {
  const args = ["test", `--shard=${(part - 1) * shards + i + 1}/${parts * shards}`, ...extra];
  return run(`${i + 1}/${shards}`, playwright, args, { WEFT_TEST_SHARD: String(i + 1) });
});
await Promise.race(running);
const browser = await run("browser", process.execPath, ["--test", "tests/browser/*.test.ts"], {});
const codes = await Promise.all(running);
const failed = codes.flatMap((code, i) => (code === 0 ? [] : [i + 1]));
if (browser !== 0) {
  console.error("the tests in tests/browser failed");
  process.exitCode = 1;
}
if (failed.length > 0) {
  console.error(`shard ${failed.join(" and ")} of ${shards} failed`);
  process.exit(1);
}
