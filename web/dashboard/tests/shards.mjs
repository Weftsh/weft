// The dashboard's features in shards side by side (`WEFT_TEST_SHARDS`, three unless set): each a Playwright run of its
// own, with its own control planes and stand-ins on ports of its own (playwright.config.ts, `WEFT_TEST_SHARD`), so no
// scenario sees another shard's team. A scenario mostly waits on the browser: here, on four processors as CI's runner
// has, two took 110 s where one took 189 s, three 93 s where two took 116 s, and four 86 s, the processors then all
// busy, which is where races show. Each line a shard prints comes with its number; the run fails if any shard does.
// CI splits them across runners too: `WEFT_TEST_PART=2/2` is the second half, in as many shards again. Arguments are
// passed to every shard (`-- --grep "..."`), and a shard none of whose scenarios match passes.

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

function shard(index) {
  return new Promise((resolve) => {
    const args = ["test", `--shard=${(part - 1) * shards + index}/${parts * shards}`, ...extra];
    const child = spawn(playwright, args, {
      cwd: join(here, ".."),
      env: { ...process.env, WEFT_TEST_SHARD: String(index) },
      stdio: ["ignore", "pipe", "pipe"],
    });
    for (const stream of [child.stdout, child.stderr]) {
      createInterface({ input: stream }).on("line", (line) => console.log(`[${index}/${shards}] ${line}`));
    }
    child.on("close", (code) => resolve(code === 0 ? 0 : 1));
  });
}

const codes = await Promise.all(Array.from({ length: shards }, (_, i) => shard(i + 1)));
const failed = codes.flatMap((code, i) => (code === 0 ? [] : [i + 1]));
if (failed.length > 0) {
  console.error(`shard ${failed.join(" and ")} of ${shards} failed`);
  process.exit(1);
}
