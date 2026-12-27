// What a walk found, told where anybody may read it: what is in the file, the answer and the annotations, and what never is.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const here = import.meta.dirname;
const HEARD = "heard-what-nobody-may-read";
const { NODE_TEST_CONTEXT, GITHUB_ACTIONS, WALK_ONLY, WALK_TREE, WALK_OUT, SUDO_USER, ...env } = process.env;
const start = (program, args, more = {}) => {
  const { status, stdout, stderr } = spawnSync(program, args, { encoding: "utf8", env: { ...env, ...more } });
  return { code: status, said: stdout + stderr };
};
const folder = (t) => {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-verdict-"));
  t.after(() => fs.rmSync(at, { recursive: true, force: true }));
  return at;
};
/** A walk of `areas`, the code of each, by the real transcript.mjs, run.sh's own `wave` and summary.mjs; answers the folder it is kept in. */
function walk(t, areas) {
  const at = folder(t);
  for (const name of ["areas", "raw", "norm", "said", "results"]) fs.mkdirSync(path.join(at, name));
  for (const [name, body] of Object.entries(areas)) {
    fs.writeFileSync(path.join(at, `areas/${name}.mjs`), `import { area, check, done, notHere, step } from ${JSON.stringify(path.join(here, "transcript.mjs"))};
const fails = (why = ${JSON.stringify(HEARD)}) => () => check(false, why);\n${body}\n`);
  }
  const wave = /^wave\(\) \{\n[^]*?\n\}$/m.exec(fs.readFileSync(path.join(here, "run.sh"), "utf8"))[0];
  const ran = start("bash", ["-c", `HERE=${at} OUT=${at} AREA_LIMIT=60; wanted() { true; }\n${wave}\nwave ${Object.keys(areas).join(" ")}`], { WALK_OUT: at, WEFT_E2E: at });
  assert.equal(ran.code, 0, ran.said);
  start("node", [path.join(here, "summary.mjs"), at, "1"]);
  return at;
}
/** The file `part` writes of the walk kept in `out`, and what it holds. */
function part(out, name = "part.json") {
  const file = path.join(out, name);
  const ran = start("node", [path.join(here, "verdict.mjs"), "part", out, file]);
  assert.equal(ran.code, 0, ran.said);
  const text = fs.readFileSync(file, "utf8");
  return { file, text, held: JSON.parse(text) };
}
const sum = (args, more) => start("node", [path.join(here, "verdict.mjs"), "sum", ...args], more);
const github = { GITHUB_ACTIONS: "true" };
const annotations = (said) => said.split("\n").filter((line) => /^\s*::/.test(line));
/** A part made up by hand, for what no step of ours says today. */
const madeUp = (t, steps) => {
  const file = path.join(folder(t), "made-up.json");
  fs.writeFileSync(file, JSON.stringify({ started: true, areas: [{ area: "shop", took: 1, steps }] }));
  return file;
};
const TOLD = 'area("shop", "A shop", { told: true });';

test("one step of each result is counted, a failure is told with what it said and what repeats it, and a mark that can go is named", (t) => {
  const { file, held } = part(walk(t, { shop: `${TOLD}
    await step("it answers", () => {});
    await step("its logs are read", fails("wanted 200, got 502"));
    await step("it is quiet", fails("it is loud"), { known: "#13" });
    await step("it is quick", () => {}, { known: "#12" });
    await step("it takes a year", () => notHere("a year is long"));
    done();` }));
  const [shop] = held.areas;
  assert.equal(typeof shop.took, "number");
  assert.deepEqual(shop.steps.map((s) => [s.how, s.what]), [["ok", "it answers"], ["FAIL", "its logs are read"], ["known", "it is quiet"], ["ok-now", "it is quick"], ["not-here", "it takes a year"]]);
  assert.match(shop.steps[2].why, /it is loud/, "what a known step said, where its area is told");
  const { code, said } = sum([file]);
  assert.equal(code, 1, said);
  assert.match(said, /^5 steps in 1 area: 1 ok, 1 FAIL, 1 known broken on main, 1 known broken that now work, 1 not run here\n/);
  assert.match(said, /shop: its logs are read\n +it said: wanted 200, got 502\n/);
  assert.match(said, /mark can go:\n +shop: it is quick\n/);
  assert.match(said, /sudo WALK_ONLY="shop" tools\/walk\.sh\n/);
  assert.match(said, /[Nn]o walk of main/, "that only the marks counted");
  assert.deepEqual(annotations(said), [], "beside GitHub");
});

test("of a guarded step, and of any step of an area without a mark, the name alone is told, whatever became of it", (t) => {
  const steps = `await step("a wall", fails(), { guarded: true }); await step("a known hole", fails(), { guarded: true, known: ${JSON.stringify(HEARD)} });
    await step("not today", () => notHere(${JSON.stringify(HEARD)}), { guarded: true }); done();`;
  const bare = steps.replaceAll("guarded: true, ", "").replaceAll(", { guarded: true }", "");
  const { file, text, held } = part(walk(t, { shop: `${TOLD}\n${steps}`, walls: `area("walls", "Walls");\n${bare}` }));
  assert.deepEqual(held.areas.map((a) => a.steps.length), [3, 3]);
  const { code, said } = sum([file], github);
  assert.equal(code, 1);
  for (const all of [text, said]) assert.ok(!all.includes(HEARD), all);
  for (const area of ["shop", "walls"]) assert.match(said, new RegExp(`${area}: a wall\n`));
  assert.equal(annotations(said).length, 3, "a notice, and an error for each wall");
});

test("a step refuses a mark it does not know, so one misspelt is not told", (t) => {
  const { text } = part(walk(t, { shop: `${TOLD}\nawait step("a wall", fails(), { guraded: true }); done();` }));
  assert.ok(!text.includes(HEARD), text);
});

test("an area that ended early has its steps so far, and that as a failure, with its last line where nothing guarded had begun", (t) => {
  const last = "console.log('the last of it'); process.exit(3);";
  const heard = `console.log(${JSON.stringify(HEARD)}); process.exit(3);`;
  const { file, text, held } = part(walk(t, {
    shop: `${TOLD}\nawait step("it answers", () => {}); ${last}`,
    after: `area("after", "One", { told: true });\nawait step("a wall", fails(), { guarded: true }); process.exit(3);`,
    inside: `area("inside", "One", { told: true });\nawait step("a wall", () => { ${heard} }, { guarded: true });`,
    bare: `area("bare", "One");\nawait step("it answers", () => {}); ${heard}`,
    before: heard,
  }));
  const by = Object.fromEntries(held.areas.map((a) => [a.area, a.steps.map((s) => `${s.how} ${s.what}`)]));
  const early = "FAIL the area ended early";
  assert.deepEqual(by, { shop: ["ok it answers", early], after: ["FAIL a wall", early], inside: [early], bare: ["ok it answers", early], before: [early] });
  assert.equal(held.areas.find((a) => a.area === "shop").steps[1].why, "the last of it");
  assert.ok(!text.includes(HEARD), text);
  assert.equal(sum([file]).code, 1);
});

test("a walk that never started says so, with the last lines of why, and 2 wins over 1", (t) => {
  const failed = part(walk(t, { shop: `${TOLD}\nawait step("it answers", fails()); done();` }));
  const at = folder(t);
  fs.writeFileSync(path.join(at, "why.txt"), `${Array.from({ length: 60 }, (_, i) => `line ${i}`).join("\n")}\n::error::nothing walked: no pasta\n`);
  const never = part(at);
  assert.equal(never.held.started, false);
  const { code, said } = sum([failed.file, never.file], github);
  assert.equal(code, 2, said);
  assert.match(said, /could not start[^]*nothing walked: no pasta/);
  assert.doesNotMatch(said, /line 9\n/, "the last lines alone");
  assert.match(said, /shop: it answers/, "and what the other part found");
  assert.ok(annotations(said).every((line) => /^::(notice|error) title=/.test(line)), said);
  fs.writeFileSync(path.join(at, "broken.json"), "{");
  for (const file of ["broken.json", "none.json"]) assert.equal(sum([failed.file, path.join(at, file)]).code, 2, file);
});

test("two parts are added up", (t) => {
  const one = part(walk(t, { shop: `${TOLD}\nawait step("it answers", () => {}); done();` }));
  const two = part(walk(t, { env: 'area("env", "One");\nawait step("it is set", () => {}); await step("it is gone", () => {}); done();' }));
  const { code, said } = sum([one.file, two.file]);
  assert.equal(code, 0, said);
  assert.match(said, /^3 steps in 2 areas: 3 ok, 0 FAIL/);
});

test("an area handed out that no file covers is named, in the answer and to GitHub, and never counted as passed", (t) => {
  const one = part(walk(t, { shop: `${TOLD}\nawait step("it answers", () => {}); done();` }));
  const all = sum(["--areas", "shop", one.file], github);
  assert.equal(all.code, 0, all.said);
  assert.doesNotMatch(all.said, /[Nn]ot walked/);
  const never = part(folder(t));
  for (const [what, files] of [["a runner that left no file", [one.file]], ["one that could not start", [one.file, never.file]], ["none that left one", []]]) {
    const { code, said } = sum(["--areas", "shop env walls", ...files], github);
    assert.equal(code, 2, `${what}: ${said}`);
    const names = files.length ? /not walked: env, walls\n/ : /not walked: shop, env, walls\n/;
    assert.match(said, names, what);
    assert.equal(annotations(said).filter((line) => line.startsWith("::error") && line.includes("walls")).length, 1, said);
  }
  // Ten failures use up what GitHub keeps, and the areas are named all the same.
  const many = madeUp(t, Array.from({ length: 12 }, (_, i) => ({ how: "FAIL", what: `step ${i}`, took: 1, why: "no" })));
  assert.match(annotations(sum(["--areas", "shop env", many], github).said)[1], /not walked[^]*env/);
});

test("a runner stopped on its way makes no answer, also when what it had begun ends early on main too", (t) => {
  const early = { shop: `${TOLD}\nprocess.exit(3);` };
  const out = walk(t, early);
  const file = path.join(out, "part.json");
  assert.equal(start("node", [path.join(here, "verdict.mjs"), "part", "--stopped", out, file]).code, 0);
  const { code, said } = sum(["--areas", "shop", "--main", path.join(walk(t, early), "steps.txt"), file], github);
  assert.equal(code, 2, said);
  assert.match(said, /stopped before it ended[^]*shop/);
  assert.match(said, /::error title=[^:]*stopped before it ended/);
});

test("a failure that is on main too is told apart and not held against the change, and one that only resembles it is held", (t) => {
  const area = (...names) => `${TOLD}\n${names.map((name) => `await step(${JSON.stringify(name)}, fails("no: not at all"));`).join("\n")} done();`;
  const main = path.join(walk(t, { shop: area("a step", "edge mode: refused with too few servers") }), "steps.txt");
  const against = (...names) => sum(["--main", main, part(walk(t, { shop: area(...names) })).file], github);
  const same = against("a step", "edge mode: refused with too few servers");
  assert.equal(same.code, 0, same.said);
  assert.match(same.said, /[Aa]lso fails on main[^]*shop: a step\n/);
  assert.doesNotMatch(same.said, /::error|[Nn]o walk of main/);
  for (const other of ["a step more", "a", "edge mode", "edge mode: held by its holder", "edge mode: refused"]) {
    const { code, said } = against("a step", "edge mode: refused with too few servers", other);
    assert.equal(code, 1, `${other}: ${said}`);
    assert.deepEqual(annotations(said).filter((line) => line.startsWith("::error")).length, 1, said);
  }
  const early = { shop: `${TOLD}\nprocess.exit(3);` };
  const ended = path.join(walk(t, early), "steps.txt");
  const { file } = part(walk(t, early));
  assert.deepEqual([sum(["--main", ended, file]).code, sum(["--main", main, file]).code], [0, 1], "an area that ended early there, and one that did not");
  const none = sum(["--main", path.join(folder(t), "steps.txt"), file]);
  assert.equal(none.code, 1);
  assert.match(none.said, /[Nn]o walk of main/);
});

test("of twelve failures GitHub is given ten errors, the last of which names the three left", (t) => {
  const names = Array.from({ length: 12 }, (_, i) => `step number ${i + 1}`);
  const { said } = sum([madeUp(t, names.map((what) => ({ how: "FAIL", what, took: 1, why: "no" })))], github);
  const [notice, ...errors] = annotations(said);
  assert.match(notice, /^::notice title=[^:]*::12 steps in 1 area: 0 ok, 12 FAIL/);
  assert.equal(errors.length, 10, said);
  assert.match(errors[9], /3 more[^]*shop: step number 10[^]*shop: step number 11[^]*shop: step number 12/);
});

test("what an app answered is never a command to GitHub", (t) => {
  const why = "100% of it\n::error::made up\r\n  ::add-mask::x\n##[error]older";
  const { said } = sum([madeUp(t, [{ how: "FAIL", what: "one, two: 50%", took: 1, why }])], github);
  const lines = said.split(/[\r\n]+/).filter((line) => /^\s*::|##\[/.test(line));
  assert.deepEqual(lines.map((line) => line.split("::")[1].split(" ")[0]), ["notice", "error"], said);
  assert.ok(lines[1].startsWith("::error title=shop%3A one%2C two%3A 50%25::100%25 of it%0A::error::made up%0D%0A"), lines[1]);
});

test("a walk that cannot start leaves why, and nothing of the walk before it", (t) => {
  const walked = walk(t, { shop: `${TOLD}\nawait step("it answered once", () => {}); done();` });
  fs.writeFileSync(path.join(walked, "why.txt"), "an older why\n");
  const older = () => { const out = folder(t); fs.cpSync(walked, out, { recursive: true }); return out; };
  const never = (ran, out, why) => {
    assert.equal(ran.code, 2, ran.said);
    const { held, text } = part(out);
    assert.equal(held.started, false, text);
    assert.match(held.why.at(-1), why);
    assert.doesNotMatch(text, /an older why|answered once/);
  };
  let out = older();
  never(start("bash", [path.join(here, "run.sh"), folder(t), out], { WALK_VIEW: "1" }), out, /no .*weft-control-plane: cargo build/);
  out = older();
  never(start("bash", [path.join(here, "run.sh"), folder(t), out], { WALK_VIEW: "1", WALK_ONLY: "shpo" }), out, /no area called shpo/);
  // The real walk.sh, on a machine that lacks what `lacks` names, or whose walk itself cannot start.
  const tree = folder(t);
  const put = (file, text) => { fs.mkdirSync(path.dirname(path.join(tree, file)), { recursive: true }); fs.writeFileSync(path.join(tree, file), text, { mode: 0o755 }); };
  for (const file of ["walk.sh", "walk/as-caller.sh"]) put(`tools/${file}`, fs.readFileSync(path.join(here, "..", file)));
  put("tools/walk/needs.sh", '[ "$LACKS" != "$1" ] || { echo "nothing walked: no $1"; exit 2; }\n');
  put("tools/walk/walked.sh", '[ "$LACKS" != build ] || { echo "nothing walked: it does not build" >&2; exit 1; }\n');
  put("tools/walk/one.test.mjs", 'if (process.env.LACKS === "tests") { console.log("nothing walked: a test failed"); process.exit(1); }\n');
  put("cargo", '#!/bin/sh\necho "nothing walked: no areas" >&2; exit 1\n');
  for (const mode of ["steps", "check", "record", "changed"]) {
    for (const lacks of mode === "changed" ? ["areas"] : ["machine", "build", "browser", "tests"]) {
      out = older();
      const ran = start("bash", [path.join(tree, "tools/walk.sh"), mode], { LACKS: lacks, NODE_PATH: tree, WALK_OUT: out, WALK_CARGO: path.join(tree, "cargo") });
      never(ran, out, lacks === "tests" ? /./ : /nothing walked: /);
      assert.match(fs.readFileSync(path.join(out, "why.txt"), "utf8"), /nothing walked: |failed/, `${mode} without ${lacks}`);
    }
  }
});

test("every area says its own file's name, and one that tells what it heard says so in the one way that counts", () => {
  for (const file of fs.readdirSync(path.join(here, "areas"))) {
    const text = fs.readFileSync(path.join(here, "areas", file), "utf8");
    assert.match(text, new RegExp(`^area\\("${file.replace(/\.mjs$/, "")}", "[^"]*"(, \\{ told: true \\})?\\);$`, "m"), file);
  }
});
