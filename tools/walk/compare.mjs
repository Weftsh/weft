// compare.mjs <before> <after> [area]...: what the app answers in one walk and not in the other, area by area. Each is
// the recordings (tools/walk/recorded) or a folder a walk was kept in (WALK_OUT). Prints each difference as `diff -u`
// does and exits 1; nothing but a last line, and 0, when every answer is the same.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** A transcript's steps: each with the line that names it, what follows, and whether this machine could run it. */
export function steps(transcript) {
  const [head, ...rest] = transcript.split(/^(?=== )/m);
  return { head, steps: rest.map((text) => ({ name: text.slice(3, text.indexOf("\n")), text, ran: !/^-> not-here/m.test(text) })) };
}
/** Both transcripts without the steps either machine could not run, whose names are answered too. */
export function comparable(before, after) {
  const [a, b] = [steps(before), steps(after)];
  const skipped = new Set([...a.steps, ...b.steps].filter((s) => !s.ran).map((s) => s.name));
  // A step only one of them has is a difference, whether it ran or not.
  const both = (name) => a.steps.some((s) => s.name === name) && b.steps.some((s) => s.name === name);
  const kept = ({ head, steps: all }) => head + all.filter((s) => !(skipped.has(s.name) && both(s.name))).map((s) => s.text).join("");
  return { before: kept(a), after: kept(b), skipped: [...skipped].filter(both) };
}
/** What differs between two transcripts of an area, as `diff -u` writes it. */
export function difference(area, before, after) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "weft-walk-"));
  try {
    fs.writeFileSync(`${dir}/before`, before);
    fs.writeFileSync(`${dir}/after`, after);
    return spawnSync("diff", ["-U3", "--label", `before/${area}`, "--label", `after/${area}`, `${dir}/before`, `${dir}/after`], { encoding: "utf8", maxBuffer: 1 << 28 }).stdout;
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}
/** The transcripts of a walk, or of the recordings. */
export const transcripts = (at) => {
  const dir = fs.existsSync(`${at}/norm`) ? `${at}/norm` : at;
  return Object.fromEntries((fs.existsSync(dir) ? fs.readdirSync(dir) : []).filter((f) => f.endsWith(".txt")).map((f) => [path.basename(f, ".txt"), fs.readFileSync(`${dir}/${f}`, "utf8")]));
};

// Started, not imported: by whatever path, so without its links, as node gives this file's own.
if (fs.existsSync(process.argv[1] ?? "") && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [from, to, ...wanted] = process.argv.slice(2);
  if (!to) {
    console.error("compare.mjs <before> <after> [area]...");
    process.exit(2);
  }
  const [before, after] = [transcripts(from), transcripts(to)];
  // A walk of some areas is compared in those alone.
  const areas = wanted.length ? wanted : Object.keys(after).sort();
  if (!areas.length) {
    console.log(`nothing to compare: no walk in ${to}`);
    process.exit(1);
  }
  let [differ, same] = [0, 0];
  for (const area of areas) {
    if (!before[area] || !after[area]) {
      console.log(`=== ${area}: nothing to compare it with in ${before[area] ? to : from}`);
      differ += 1;
      continue;
    }
    const pair = comparable(before[area], after[area]);
    for (const name of pair.skipped) console.log(`=== ${area}: not compared, since one of the two could not run it: ${name}`);
    const found = difference(area, pair.before, pair.after);
    if (found) console.log(`=== ${area} answers otherwise\n${found}`);
    if (found) differ += 1;
    else same += steps(pair.after).steps.length;
  }
  console.log(differ ? `${differ} of ${areas.length} areas answer otherwise` : `the same: ${same} steps of ${areas.length} areas`);
  process.exit(differ ? 1 : 0);
}
