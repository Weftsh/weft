// What `tools/walk.sh` says of itself: `record`, that every area walked is recorded anew, or that one is not; and a walk
// alone, that no step failed, that one did, or that it could not start.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

/** `tools/walk.sh <mode>` with `walks` in place of the walk itself, given the tree and where to keep it; one recording is there before. `test` is what a test of the walk's own does, and `more` what else its caller has set. */
function walked(mode, walks, { test: does = "", more = {} } = {}) {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-record-"));
  const walk = path.join(at, "tools/walk");
  fs.mkdirSync(path.join(walk, "recorded"), { recursive: true });
  fs.copyFileSync(path.join(import.meta.dirname, "../walk.sh"), path.join(at, "tools/walk.sh"));
  fs.copyFileSync(path.join(import.meta.dirname, "as-caller.sh"), path.join(walk, "as-caller.sh"));
  fs.writeFileSync(path.join(walk, "walked.sh"), ""); // It builds first and writes down last: walked.test.mjs.
  fs.writeFileSync(path.join(walk, "needs.sh"), ""); // It looks at the machine: below.
  for (const [tests, code] of [["recorded", ""], ["shop", does]]) fs.writeFileSync(path.join(walk, `${tests}.test.mjs`), code);
  fs.writeFileSync(path.join(walk, "recorded/shop.txt"), "before\n");
  fs.writeFileSync(path.join(walk, "run.sh"), `#!/bin/bash\nmkdir -p "$2/norm" "$2/said"\n${walks}\n`, { mode: 0o755 });
  const { NODE_TEST_CONTEXT, WALK_ONLY, WALK_TREE, WALK_OUT, ...env } = process.env;
  const ran = spawnSync("bash", [path.join(at, "tools/walk.sh"), ...mode], { encoding: "utf8", env: { ...env, NODE_PATH: at, ...more } }); // Or it asks npm, for half a second: below.
  const shop = fs.readFileSync(path.join(walk, "recorded/shop.txt"), "utf8");
  fs.rmSync(at, { recursive: true, force: true });
  return { code: ran.status, shop, said: ran.stdout + ran.stderr };
}

test("an area whose every step went well is recorded", () => {
  const { code, shop, said } = walked(["record"], `echo now > "$2/norm/shop.txt"; echo "[1] ok" > "$2/said/shop.txt"`);
  assert.deepEqual([code, shop], [0, "now\n"], said);
});

test("an area with a failed step is not, and that is said", () => {
  const { code, shop, said } = walked(["record"], `echo now > "$2/norm/shop.txt"; echo "[1] FAIL" > "$2/said/shop.txt"; exit 1`);
  assert.deepEqual([code, shop], [1, "before\n"], said);
});

test("nor is one that ended before it wrote anything down", () => {
  const { code, shop, said } = walked(["record"], `echo "FAIL the area ended early" > "$2/said/shop.txt"; exit 1`);
  assert.deepEqual([code, shop], [1, "before\n"], said);
});

test("a walk's verdict is its steps': what was recorded neither fails it nor is touched", () => {
  const answers = `echo otherwise > "$2/norm/shop.txt"; echo "[1] ok" > "$2/said/shop.txt"`;
  for (const mode of [[], ["steps"]]) {
    const { code, shop, said } = walked(mode, answers);
    assert.deepEqual([code, shop, said], [0, "before\n", ""]);
    assert.equal(walked(mode, `${answers}; exit 1`).code, 1, "a step that failed");
    assert.equal(walked(mode, "exit 2").code, 2, "a walk that could not start");
  }
});

// With the GIT_DIR of a hook, or of `git rebase -x` in a linked worktree, those landed on the branch checked out there.
test("what a walk and its own tests commit stays out of the repository it was started from", (t) => {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-callers-"));
  t.after(() => fs.rmSync(at, { recursive: true, force: true }));
  const git = (whose, ...args) => execFileSync("git", ["-C", path.join(at, whose), ...args], { encoding: "utf8" });
  for (const whose of ["callers", "walks", "tests"]) { fs.mkdirSync(path.join(at, whose)); git(whose, "init", "-q"); }
  const commit = (whose) => `git -C ${path.join(at, whose)} -c user.name=walk -c user.email=walk@example.com -c commit.gpgsign=false commit -q --allow-empty -m ${whose}`;
  const does = `import { execSync } from "node:child_process"; execSync(${JSON.stringify(commit("tests"))});`;
  const { code, said } = walked(["steps"], commit("walks"), { test: does, more: { GIT_DIR: path.join(at, "callers/.git") } });
  assert.equal(code, 0, said);
  assert.deepEqual(["callers", "walks", "tests"].map((whose) => git(whose, "log", "--all", "--format=%s")), ["", "walks\n", "tests\n"], said);
});

const here = import.meta.dirname;
const root = path.join(here, "../..");
const [SINCE, INSTALL] = ["crates/adapters/runc/src/network_version.rs", "crates/application/src/install_pasta_keepalive.rs"];
const since = Number(/const SINCE: u32 = (\d+);/.exec(fs.readFileSync(path.join(root, SINCE), "utf8"))[1]);
// Ubuntu 24.04's own, as its package is called and as it says itself.
const OLD = ["pasta 0.0~git20240220.1e6f92b-1", "pasta unknown version"];
/**
 * The real `tools/walk.sh steps` on a machine made of stand-ins, which has all a walk takes: `programs` are put on its
 * path in place of its own (`null`: there is none), `env` in what the caller hands over, as sudo leaves it: with neither
 * NODE_PATH nor the browsers' folder. `said` ends in what the walk itself was handed, where it was reached.
 */
function on({ programs = {}, env = {}, edit = {} } = {}) {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-needs-"));
  const put = (file, text) => { fs.mkdirSync(path.dirname(path.join(at, file)), { recursive: true }); fs.writeFileSync(path.join(at, file), text, { mode: 0o755 }); };
  for (const file of ["tools/walk.sh", SINCE, INSTALL]) put(file, (edit[file] ?? String)(fs.readFileSync(path.join(root, file), "utf8")));
  for (const file of fs.readdirSync(here).filter((name) => /\.(sh|mjs)$/.test(name) && !name.endsWith(".test.mjs"))) put(`tools/walk/${file}`, fs.readFileSync(path.join(here, file)));
  put("tools/walk/shop.test.mjs", 'import fs from "node:fs"; fs.writeFileSync("tested", "");');
  put("tools/walk/run.sh", '#!/bin/bash\necho "walked with NODE_PATH=$NODE_PATH PLAYWRIGHT_BROWSERS_PATH=${PLAYWRIGHT_BROWSERS_PATH:-}"\n');
  // Playwright's stand-in, among the machine's own packages: it starts what is in the browsers' folder, or what it is given.
  put("packages/playwright/index.js", `const fs = require("node:fs");
exports.chromium = { launch: async ({ executablePath: named = process.env.PLAYWRIGHT_BROWSERS_PATH + "/chromium-1/chrome" }) => {
  if (!fs.existsSync(named)) throw new Error("browserType.launch: Executable doesn't exist at " + named + "\\nmore of it");
  fs.appendFileSync(${JSON.stringify(path.join(at, "started"))}, named + "\\n");
  return { isConnected: () => true, close: async () => fs.appendFileSync(${JSON.stringify(path.join(at, "started"))}, "closed\\n") };
} };`);
  put("home/.cache/ms-playwright/chromium-1/chrome", "");
  for (const name of ["initdb", "pg_ctl"]) put(`postgres/${name}`, "#!/bin/sh\n");
  // Nothing was walked on it before, so there is nothing to remove: verdict.test.mjs has a folder that holds an older walk.
  const machine = { npm: `echo ${at}/packages`, pasta: `echo "pasta 0.0~git${since}.238c69f-1"`, runc: ":", buildah: ":", rm: ":", ...programs };
  for (const [name, does] of Object.entries(machine)) if (does !== null) put(`path/${name}`, `#!/bin/sh\n${does}\n`);
  // Of this machine's own programs, those alone that the scripts themselves are written with.
  for (const name of ["bash", "sh", "basename", "cp", "cut", "dirname", "getent", "git", "head", "id", "ls", "mkdir", "mktemp", "sed", "sort", "tail", "tee"]) {
    const found = spawnSync("sh", ["-c", `command -v ${name}`], { encoding: "utf8" }).stdout.trim();
    if (found && !(name in programs)) fs.symlinkSync(found, path.join(at, "path", name));
  }
  fs.symlinkSync(process.execPath, path.join(at, "path/node"));
  const handed = { PATH: path.join(at, "path"), HOME: path.join(at, "home"), TMPDIR: at, WALK_ONLY: "shop", WEFT_POSTGRES_BIN: path.join(at, "postgres") };
  for (const [name, value] of Object.entries(env)) handed[name] = value.replace("<at>", at);
  const ran = spawnSync("bash", [path.join(at, "tools/walk.sh"), "steps"], { cwd: at, encoding: "utf8", env: handed });
  const [started, tested] = [fs.existsSync(path.join(at, "started")) ? fs.readFileSync(path.join(at, "started"), "utf8") : "", fs.existsSync(path.join(at, "tested"))];
  fs.rmSync(at, { recursive: true, force: true });
  const short = (text) => text.replaceAll(at, "<at>");
  return { code: ran.status, said: short(ran.stdout + ran.stderr), started: short(started), tested };
}
/** That a walk on such a machine ends before it began, saying each of `why`. */
function refused(machine, ...why) {
  const { code, said, tested } = on(machine);
  assert.equal(code, 2, said);
  assert.ok(!tested && !/walked with/.test(said), said);
  for (const one of why) assert.match(said, one);
  return said;
}

test("what sudo does not hand on reaches the walk, which starts its browser once and closes it", () => {
  const { code, said, started } = on();
  assert.equal(code, 0, said);
  assert.equal(said, "walked with NODE_PATH=<at>/packages PLAYWRIGHT_BROWSERS_PATH=<at>/home/.cache/ms-playwright\n");
  assert.equal(started, "<at>/home/.cache/ms-playwright/chromium-1/chrome\nclosed\n");
});

test("a machine without getent, as a Mac, says nothing of it", () => {
  const { code, said } = on({ programs: { getent: null } });
  assert.equal(code, 0, said);
  assert.equal(said, "walked with NODE_PATH=<at>/packages PLAYWRIGHT_BROWSERS_PATH=<at>/home/.cache/ms-playwright\n");
});

test("what the caller did hand over is what counts, a browser named by CHROME_PATH too", () => {
  const theirs = on({ env: { NODE_PATH: "<at>/packages:/theirs", PLAYWRIGHT_BROWSERS_PATH: "<at>/none", CHROME_PATH: "<at>/postgres/initdb" } });
  assert.equal(theirs.said, "walked with NODE_PATH=<at>/packages:/theirs PLAYWRIGHT_BROWSERS_PATH=<at>/none\n");
  assert.equal(theirs.started, "<at>/postgres/initdb\nclosed\n");
  assert.equal(on({ env: { CHROME_PATH: "<at>/postgres/initdb" } }).started, "<at>/postgres/initdb\nclosed\n", "no folder is looked for in its place");
});

test("a walk with no browser to be had says why, and how to name one, before its own tests", () => {
  const said = refused({ env: { PLAYWRIGHT_BROWSERS_PATH: "<at>/none" } }, /Executable doesn't exist at <at>\/none/, /CHROME_PATH=/, /PLAYWRIGHT_BROWSERS_PATH=/);
  assert.doesNotMatch(said, /more of it/, "the first line of why");
  refused({ programs: { npm: "exit 1" } }, /Cannot find module 'playwright'/, /NODE_PATH=/);
});

test("a pasta older than Weft needs, or none, is refused with the command that installs the one a server gets", () => {
  const mended = /sudo tools\/walk\/needs\.sh pasta/;
  for (const old of OLD) refused({ programs: { pasta: `echo "${old}"` } }, new RegExp(old.replaceAll(".", "\\.")), new RegExp(`git${since} or later`), mended);
  refused({ programs: { pasta: null } }, /no pasta/, mended);
  // The oldest that will do is said in one place alone.
  refused({ edit: { [SINCE]: (code) => code.replace(`SINCE: u32 = ${since}`, `SINCE: u32 = ${since + 1}`) } }, new RegExp(`git${since + 1} or later`), mended);
  refused({ edit: { [SINCE]: (code) => code.replace("const SINCE", "const OLDEST") } }, /network_version\.rs no longer says/);
});

test("the install's own lines, marked or named another way, are refused by the file they are no longer in", () => {
  const others = [["keepalive: begin", "keep-alive: begin"], ["keepalive: end", "keep-alive: end"], ["pasta_says()", "pasta_said()"]];
  for (const [was, is] of others) {
    const said = refused({ edit: { [INSTALL]: (code) => code.replace(was, is) } }, /install_pasta_keepalive\.rs no longer has/);
    assert.equal(said.trim().split("\n").length, 1, said);
  }
});

test("a pasta that says nothing through a pipe, as Debian 13's, is judged by its package", () => {
  const debian = (version) => ({ programs: { pasta: ":", "dpkg-query": `[ "$*" = '-W -f \${Version} passt' ] && printf %s ${version}` } });
  const { code, said } = on(debian("0.0~git20250503.587980c-2"));
  assert.equal(code, 0, said);
  refused(debian("0.0~git20240220.1e6f92b-1"), /git20240220/);
  refused({ programs: { pasta: ":", "dpkg-query": "exit 1" } }, /no known version/);
});

test("a machine without runc, buildah or Postgres hears of each, and of all it lacks at once", () => {
  const none = { WEFT_POSTGRES_BIN: "<at>/none" };
  refused({ programs: { runc: null } }, /no runc.*apt-get install -y runc/);
  refused({ programs: { buildah: null } }, /no buildah.*apt-get install -y buildah/);
  refused({ env: none }, /no Postgres.*<at>\/none.*apt-get install -y postgresql/);
  refused({ programs: { runc: null, buildah: null, pasta: null }, env: none }, /no runc/, /no buildah/, /no Postgres/, /no pasta/);
});

/**
 * The real run.sh, asked for `only` of a tree with nothing built in it: it says what it lacks before it starts anything.
 * With `added`, a copy of it beside the same areas and one more of that name, which no wave has.
 */
function asked(only, added) {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-asked-"));
  const walk = added ? path.join(at, "walk") : here;
  if (added) {
    fs.cpSync(path.join(here, "areas"), path.join(walk, "areas"), { recursive: true });
    fs.copyFileSync(path.join(here, "run.sh"), path.join(walk, "run.sh"));
    fs.writeFileSync(path.join(walk, `areas/${added}.mjs`), "");
  }
  const ran = spawnSync("bash", [path.join(walk, "run.sh"), at, path.join(at, "out")], { encoding: "utf8", env: { ...process.env, WALK_VIEW: "1", WALK_ONLY: only } });
  fs.rmSync(at, { recursive: true, force: true });
  return { code: ran.status, said: ran.stdout + ran.stderr };
}

test("an area there is none of is refused by its name, not passed over as if it had been walked", () => {
  for (const only of ["shpo", "shop shpo", "*"]) {
    const { code, said } = asked(only);
    assert.equal(code, 2, said);
    assert.match(said, new RegExp(`no area called ${only.split(" ").at(-1).replace("*", "\\*")}`));
    assert.match(said, /\bshop\b.*\bsignin\b/, "the areas there are");
  }
  assert.doesNotMatch(asked("shop signin").said, /no area/);
});

test("an area that is in no wave is refused with where to name it, beside one that is in a wave too", () => {
  for (const only of ["zz", "shop zz"]) {
    const { code, said } = asked(only, "zz");
    assert.equal(code, 2, said);
    assert.match(said, /^WALK_ONLY: no wave has zz, .*FIRST= in tools\/walk\/run\.sh$/m);
    assert.doesNotMatch(said, /cargo build/, "before it looks at what is built");
  }
  assert.match(asked("shop", "zz").said, /cargo build/, "one that is in a wave goes on");
});

test("every area is walked in a wave", () => {
  const run = fs.readFileSync(path.join(here, "run.sh"), "utf8");
  const waves = [...run.matchAll(/^(?:FIRST|SECOND|LONG|LAST)="(.*)"$/gm)].flatMap((m) => m[1].split(" "));
  const areas = fs.readdirSync(path.join(here, "areas")).map((f) => f.replace(/\.mjs$/, ""));
  const missing = areas.filter((area) => !waves.includes(area));
  assert.equal(missing.length, 0, `no wave has ${missing.join(" ")}, so nothing would walk it: add it to FIRST= in tools/walk/run.sh`);
  assert.deepEqual(waves.sort(), areas.sort());
});

test("a walk starts the programs it looked for, whatever folder WEFT_E2E_PROFILE names", (t) => {
  const run = fs.readFileSync(path.join(here, "run.sh"), "utf8");
  const [start] = /^up\(\) \{\n[^]*?\n\}$/m.exec(run);
  const before = run.slice(0, run.indexOf(start)).match(/^unset .*$/gm).join("\n");
  const tree = fs.mkdtempSync(path.join(os.tmpdir(), "weft-profile-"));
  t.after(() => fs.rmSync(tree, { recursive: true, force: true }));
  fs.mkdirSync(path.join(tree, "tools/e2e"), { recursive: true });
  fs.writeFileSync(path.join(tree, "tools/e2e/up.sh"), '#!/bin/bash\necho "target/${WEFT_E2E_PROFILE:-debug}"\n', { mode: 0o755 });
  const ran = spawnSync("bash", ["-c", `${before}\nSHOOTS=()\n${start}\nup`], { encoding: "utf8", env: { ...process.env, TREE: tree, WEFT_E2E_PROFILE: "main-copy" } });
  assert.equal(ran.stdout, "target/debug\n", ran.stderr);
});

test("a walk of no step at all is no walk that went well", () => {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "weft-summary-"));
  const summed = (said) => {
    fs.mkdirSync(path.join(out, "said"), { recursive: true });
    fs.writeFileSync(path.join(out, "said/shop.txt"), said);
    return spawnSync("node", [path.join(here, "summary.mjs"), out, "1"], { encoding: "utf8" }).status;
  };
  assert.deepEqual([summed(""), summed("[1] ok a step (0.1 s)\n"), summed("[1] FAIL a step (0.1 s)\n")], [1, 0, 1]);
  fs.rmSync(out, { recursive: true, force: true });
});
