// otherwise.mjs <out>: what Weft answers otherwise in the walk kept in <out> than in the last walk of `main` before it,
// for the page of the run that walked it (the `walk` job of heavy.yml), and whole in <out>/otherwise.txt. That earlier
// walk is what its own run kept as `walk-answers`. It only tells, and always ends in 0: a difference may be meant, or the
// walk's own noise. It reads `norm` alone, never `raw`, which holds the keys the walk made up. Needs `gh`, `jq`, `unzip`.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { comparable, difference, steps, transcripts } from "./compare.mjs";

const { GITHUB_REPOSITORY: repo = "Weftsh/weft", GITHUB_SERVER_URL: server = "https://github.com", GITHUB_RUN_ID: run = "", GITHUB_SHA: commit = "" } = process.env;
const [LINES, WIDTH] = [200, 500];
const count = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** Why nothing was compared, in one line. */
class Nothing extends Error {}
/** What `program` prints. What it complains of goes to the job's log: that is GitHub's word, never an app's. */
function ask(seconds, why, program, ...args) {
  const { status, stdout } = spawnSync(program, args, { timeout: seconds * 1000, maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] });
  if (status !== 0) throw new Nothing(`Nothing was compared: ${why}.`);
  return stdout;
}
/** The last walk of main before this one: its run, its commit and its transcripts. */
function earlier() {
  const silent = "GitHub did not answer when asked for the walk before";
  const found = ask(30, silent, "bash", path.join(import.meta.dirname, "../lib/main-runs.sh"), "kept", "heavy.yml", "walk-answers", run).toString().trim();
  if (!found) throw new Nothing("Nothing to compare with: no earlier run on main still has its `walk-answers`.");
  const [id, sha, artifact] = found.split(" ");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "weft-answers-"));
  try {
    fs.writeFileSync(`${dir}/zip`, ask(20, silent, "gh", "api", `repos/${repo}/actions/artifacts/${artifact}/zip`));
    ask(10, "what the walk before kept could not be read", "unzip", "-q", `${dir}/zip`, "-d", `${dir}/norm`);
    return { id, sha, areas: transcripts(`${dir}/norm`) };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}
/** Both walks, area by area: what differs in each, which only one has, and how many steps are the same. */
function compared(before, after) {
  const [differ, notes] = [[], []];
  let [same, both] = [0, 0];
  for (const area of Object.keys(after).filter((name) => name in before).sort()) {
    const pair = comparable(before[area], after[area]);
    both += 1;
    notes.push(...pair.skipped.map((name) => `=== ${area}: not compared, since one of the two could not run it: ${name}`));
    if (pair.before === pair.after) same += steps(pair.after).steps.length;
    else differ.push({ area, text: `=== ${area} answers otherwise\n${difference(area, pair.before, pair.after).trimEnd()}` });
  }
  const only = (one, other) => Object.keys(one).filter((name) => !(name in other)).sort().join(", ");
  const alone = [["Only in this walk", only(after, before)], ["Only in the walk before", only(before, after)]].filter(([, names]) => names);
  const verdict = differ.length
    ? `${differ.length} of ${count(both, "area")} answer${differ.length === 1 ? "s" : ""} otherwise: ${differ.map((one) => one.area).join(", ")}`
    : `No difference: ${count(same, "step")} of ${count(both, "area")} answer${same === 1 ? "s" : ""} the same.`;
  return { told: [verdict, ...alone.map(([what, names]) => `${what}: ${names}`)], notes, differences: differ.map((one) => one.text).join("\n\n") };
}
/** A line as the page's block shows it. Markdown ends a line at a lone carriage return too, so none is left in it. */
function shown(line) {
  const text = line.replace(/[\0-\x08\x0b-\x1f\x7f]/g, (one) => `\\x${one.charCodeAt(0).toString(16).padStart(2, "0")}`);
  return `    ${text.length > WIDTH ? `${text.slice(0, WIDTH)} … ${text.length - WIDTH} more characters` : text}`;
}
function page(out) {
  // `norm` by its name: without one, `transcripts` would take the folder's own files for areas.
  const now = transcripts(`${out}/norm`);
  if (!Object.keys(now).length) throw new Nothing("No walk to compare: this one kept no answers.");
  const before = earlier();
  const { told, notes, differences } = compared(before.areas, now);
  fs.writeFileSync(`${out}/otherwise.txt`, `${[`${before.sha} (run ${before.id}) and ${commit}`, ...notes, differences, told.join("\n")].filter(Boolean).join("\n\n")}\n`);
  const from = `Compared with [the walk of \`${before.sha.slice(0, 10)}\`](${server}/${repo}/actions/runs/${before.id})`;
  const parts = [
    before.sha === commit
      ? `${from}. Both walks are of the same commit: whatever differs is the walk's own noise.`
      : `${from}; this one is of \`${commit.slice(0, 10)}\`. [What lies between the two](${server}/${repo}/compare/${before.sha}...${commit}).`,
    ...told,
  ];
  if (differences) {
    // Indented, so that nothing in it ends the block.
    const lines = differences.split("\n");
    parts.push(lines.slice(0, LINES).map(shown).join("\n"));
    if (lines.length > LINES) parts.push(`${count(lines.length - LINES, "more line")} ${lines.length === LINES + 1 ? "is" : "are"} in \`otherwise.txt\`, in the artifact \`walk\`.`);
  }
  return parts.join("\n\n");
}

let said;
try {
  said = page(process.argv[2]);
} catch (error) {
  if (!(error instanceof Nothing)) console.error(error);
  said = error instanceof Nothing ? error.message : "Nothing was compared: the comparison itself failed, and the step's log says why.";
}
console.log(`\n## Answers otherwise than the last walk of main\n\n${said}`);
