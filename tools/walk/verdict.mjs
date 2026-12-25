// verdict.mjs: what a walk found, in a few lines anybody may read. Of a step about access they hold the name alone: what it
// heard would tell of a hole before it is closed (docs/e2e.md, "The walk").
//
//   verdict.mjs part [--stopped] <folder of a walk> <file>
//       writes what may be told of it: all that needs to leave its machine; --stopped: it was ended on its way
//   verdict.mjs sum [--main <steps.txt>] [--areas "<area>..."] <file>...
//       one answer from those; a step that fails in that walk of main too is not held against the change, and each of the
//       areas that no file covers is named. On GitHub, annotations as well. Exit 0: nothing is held against it; 1:
//       something is; 2: a part could not start, was stopped or cannot be read, or an area was not walked
import fs from "node:fs";

const EARLY = "the area ended early";
const HIDDEN = "its name alone is told: what it heard is where it was walked";
const text = (file) => { try { return fs.readFileSync(file, "utf8"); } catch { return ""; } };
const json = (file) => { try { return JSON.parse(text(file)); } catch { return undefined; } };
const last = (file, count) => text(file).split("\n").filter((line) => line.trim()).slice(-count);

/** What may be told of one area. A `why` of null is one that may not. */
function ofArea(out, area) {
  // One that ended before it said a word, or whose results cannot be read, said nothing of what may be told.
  const { told, guarded, ended, took = null, results = [] } = json(`${out}/results/${area}.json`) ?? {};
  const steps = results.map((one) => ({ how: one.how, what: one.what, took: one.took, why: told === true && one.guarded === false ? one.why : null }));
  if (!ended) {
    // Its last line may be a guarded step's, however long ago that one began.
    const line = last(`${out}/said/${area}.txt`, 1)[0]?.replace(/^.*FAIL +the area ended early \(\d+\): /, "") ?? "";
    steps.push({ how: "FAIL", what: EARLY, took: null, why: told === true && guarded === false ? line : null });
  }
  return { area, took, steps };
}
function part(out, file, stopped) {
  const areas = (fs.existsSync(`${out}/said`) ? fs.readdirSync(`${out}/said`) : []).filter((name) => name.endsWith(".txt")).sort();
  const held = areas.length ? { started: true, ...(stopped ? { stopped } : {}), areas: areas.map((name) => ofArea(out, name.slice(0, -4))) } : { started: false, why: last(`${out}/why.txt`, 20) };
  fs.writeFileSync(file, `${JSON.stringify(held, null, 1)}\n`);
  return 0;
}

/** Marks those of `steps` that fail in the walk of main kept in `file` too; answers whether there is such a walk. */
function compared(steps, file) {
  const lines = (file ? text(file) : "").split("\n").flatMap((line) => {
    const [, how, area, said] = /^(ok|ok-now|FAIL|known|not-here) +(\S+) +(.*)$/.exec(line) ?? [];
    return how ? [{ how, area, said: said.replace(/^the area ended early \(\d+\)/, EARLY) }] : [];
  });
  for (const { area, said } of lines.filter((line) => line.how === "FAIL")) {
    // The whole name, then what it said or how long it took. A name may hold `: ` itself, so the longest that fits is meant.
    const fits = steps.filter((s) => s.area === area && said.startsWith(s.what) && /^(: |  (\?|[\d.]+) s$)/.test(said.slice(s.what.length)));
    const name = fits.map((s) => s.what).sort((a, b) => b.length - a.length)[0];
    for (const one of fits) if (one.what === name) one.onMain = true;
  }
  return lines.length > 0;
}

// An app may answer anything: one line, with nothing in it that steers a terminal or that GitHub's older commands begin with.
// Every line it stands on begins with words of ours, as `::` at the start of one is a command.
const plain = (said) => String(said).replace(/\s*[\r\n]+\s*/g, " | ").replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/g, " ").replaceAll("##[", "# #[");
const data = (said) => String(said).replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");
const property = (said) => data(said).replaceAll(":", "%3A").replaceAll(",", "%2C");
const heard = ({ why }) => (why === null ? HIDDEN : why ? `it said: ${why}` : "it said nothing");

function sum(args) {
  const given = (name) => { const at = args.indexOf(name); return at < 0 ? undefined : args.splice(at, 2)[1]; };
  const [main, asked = ""] = [given("--main"), given("--areas")];
  const parts = args.map((file) => ({ file, ...json(file) }));
  const whole = (one) => one.started === true && Array.isArray(one.areas) && one.areas.every((a) => Array.isArray(a.steps));
  const steps = parts.filter(whole).flatMap((one) => one.areas.flatMap(({ area, steps }) => steps.map((step) => ({ area, ...step }))));
  const areas = new Set(steps.map((s) => s.area)).size;
  // What stands in the way of an answer: `name` says of what, `why` how it ended.
  const missing = parts.filter((one) => !whole(one)).map(({ file, started, why }) =>
    started === false
      ? { name: `the walk of ${file} could not start`, lines: Array.isArray(why) && why.length ? why : ["it left no word of why"] }
      : { name: `${file} is missing or cannot be read`, lines: [] });
  for (const { file, areas } of parts.filter((one) => whole(one) && one.stopped)) {
    const begun = areas.filter((a) => a.steps.some((s) => s.what === EARLY)).map((a) => a.area);
    missing.push({ name: `the walk of ${file} was stopped before it ended`, lines: begun.length ? [`on its way: ${begun.join(", ")}`] : [] });
  }
  const covered = new Set(parts.filter(whole).flatMap((one) => one.areas.map((a) => a.area)));
  const unwalked = asked.split(/\s+/).filter((area) => area && !covered.has(area));
  if (unwalked.length) missing.push({ name: "areas no runner answered for", lines: ["it died, could not start or ran out of time", `not walked: ${unwalked.join(", ")}`] });
  if (!missing.length && !steps.length) missing.push({ name: "nothing was walked", lines: [] });

  const known = compared(steps, main);
  const of = (how) => steps.filter((s) => s.how === how);
  const [both, held] = [of("FAIL").filter((s) => s.onMain), of("FAIL").filter((s) => !s.onMain)];
  const counts = `${steps.length} steps in ${areas} area${areas === 1 ? "" : "s"}: ${of("ok").length} ok, ${of("FAIL").length} FAIL, ` +
    `${of("known").length} known broken on main, ${of("ok-now").length} known broken that now work, ${of("not-here").length} not run here`;
  const beside = known ? `${both.length} of the FAIL also fail on main` : "No walk of main to compare with: only the `known` marks count";
  const say = [counts, `${beside}.`];
  const list = (heading, those, line) => { if (those.length) say.push("", `${heading}:`, ...those.flatMap(line)); };
  const named = (s) => `  ${s.area}: ${plain(s.what)}`;
  const failure = (s) => [named(s), `    ${plain(heard(s))}`];
  for (const { name, lines } of missing) say.push("", plain(name), ...lines.map((line) => `  | ${plain(line)}`));
  list("Failed", held, failure);
  list("Also fails on main, and is not held against the change", both, failure);
  list("Works now, so its `known` mark can go", of("ok-now"), named);
  list("To repeat an area", [...new Set(of("FAIL").map((s) => s.area))], (area) => `  sudo WALK_ONLY="${area}" tools/walk.sh`);
  console.log(say.join("\n"));

  if (process.env.GITHUB_ACTIONS === "true") {
    console.log(`::notice title=The walk::${data(`${counts}. ${beside}.`)}`);
    const errors = [...missing.map(({ name, lines }) => [name, lines.join("\n") || name]), ...held.map((s) => [`${s.area}: ${s.what}`, s.why || heard(s)])];
    // GitHub keeps ten a step.
    const left = errors.length > 10 ? errors.splice(9) : [];
    if (left.length) errors.push([`${left.length} more`, `${left.length} more: ${left.map(([name]) => name).join("; ")}`]);
    for (const [title, said] of errors) console.log(`::error title=${property(title)}::${data(said)}`);
  }
  return missing.length ? 2 : held.length ? 1 : 0;
}

const [how, ...args] = process.argv.slice(2);
try {
  const stopped = how === "part" && args[0] === "--stopped";
  if (stopped) args.shift();
  if (how === "part" && args.length === 2) process.exitCode = part(...args, stopped);
  else if (how === "sum" && args.length) process.exitCode = sum(args);
  else throw new Error("usage: verdict.mjs part [--stopped] <folder of a walk> <file> | verdict.mjs sum [--main <steps.txt>] [--areas <areas>] <file>...");
} catch (error) {
  console.log(plain(error.message));
  process.exitCode = 2;
}
