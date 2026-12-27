// What a release asks of tools/walk/walked.sh: that a commit ships what was walked, or that somebody says why not.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const HERE = import.meta.dirname;
// What passed unwalked while the script listed what ships: compiled into the programs, or what they are built with.
const ONCE_FORGOTTEN = ["skills/weft/platform.schema.json", "skills/weft/vercel-json-keys.json", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml"];
const PROGRAMS = ["weft", "weft-agent", "weft-router", "weft-control-plane"];
// Stand-ins for the two that build: what they make holds what it was made from, so a walk of old programs or screens
// shows. As cargo does, this one leaves a program alone whose code is the same, with the time it was linked at.
const CARGO = `echo "cargo $*" >> "$BUILT"; mkdir -p target/debug
for p in ${PROGRAMS.join(" ")}; do cmp -s bins/a.rs target/debug/$p || cp bins/a.rs target/debug/$p; touch -d 2020-01-01 target/debug/$p; done`;
// And as corepack does, this one takes the version the folder it is started in names, and is another's anywhere else.
const PNPM = `echo "pnpm $*" >> "$BUILT"; grep -qs packageManager package.json || { echo "ERR_PNPM_BAD_PM_VERSION in $PWD"; exit 1; }
[ ! -e broken ] || { echo "the screens do not build"; exit 1; }
case "$*" in *dashboard*build) out=dashboard/out ;; *site*build) out=site/dist ;; *) exit 0 ;; esac
mkdir -p $out && cp d.ts $out/index.html`;
// And for the walk itself: one area, whose recording says which programs and screens it was served.
const RUN = `cd "$1" && mkdir -p "$2/norm" "$2/said" && : > "$2/said/shop.txt" && [ ! -e during.sh ] || sh ./during.sh
cat target/debug/weft-agent web/dashboard/out/index.html web/site/dist/index.html > "$2/norm/shop.txt"`;

/**
 * A repository with something in each shipped path, the walk's own folder, and what builds and walks it stood in for. It
 * starts as a fresh clone does while main tracks no recordings: without tools/walk/recorded, and never with this
 * checkout's. The one that had the folder hid that a walk that passed was not written down.
 */
function tree() {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-walked-"));
  const git = (...args) => execFileSync("git", ["-c", "user.name=walk", "-c", "user.email=walk@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: at, encoding: "utf8" });
  const put = (file, text) => { fs.mkdirSync(path.dirname(path.join(at, file)), { recursive: true }); fs.writeFileSync(path.join(at, file), text); };
  const commit = (say) => { git("add", "-A"); git("commit", "-q", "-m", say); };
  const read = (file) => fs.readFileSync(path.join(at, file), "utf8");
  const { NODE_TEST_CONTEXT, SUDO_USER, WALK_ONLY, WALK_TREE, WALK_OUT, WALK_CARGO, ...own } = process.env;
  // Without a NODE_PATH each walk asks npm for one, for half a second: record.test.mjs.
  const env = { ...own, NODE_PATH: at, PATH: `${at}/stand-ins:${process.env.PATH}`, BUILT: path.join(at, "target/built") };
  const start = (shell, script, args, more) => { const ran = spawnSync(shell, [path.join(at, script), ...args], { cwd: at, encoding: "utf8", env: { ...env, ...more } }); return { code: ran.status, said: ran.stdout + ran.stderr }; };
  const run = (...args) => start("sh", "tools/walk/walked.sh", args);
  const walk = (more = {}, mode = "record") => start("bash", "tools/walk.sh", mode.split(" "), more);
  git("init", "-q");
  for (const file of ["bins/a.rs", "crates/b.rs", "install/c.sh", "web/d.ts", "Cargo.lock", ...ONCE_FORGOTTEN, "README.md", "docs/README.md", "docs/e.md"]) put(file, "one\n");
  put("web/package.json", '{ "packageManager": "pnpm@10.28.0" }\n');
  put(".gitignore", "target\nout\ndist\nstand-ins\nduring.sh\nbroken\n");
  const standIn = (name, does) => { put(`stand-ins/${name}`, `#!/bin/sh\nset -e\n${does}\n`); fs.chmodSync(path.join(at, "stand-ins", name), 0o755); };
  standIn("cargo", CARGO);
  standIn("pnpm", PNPM);
  put("tools/walk/run.sh", `#!/bin/bash\nset -e\n${RUN}\n`);
  fs.chmodSync(path.join(at, "tools/walk/run.sh"), 0o755);
  put("tools/walk/needs.sh", ""); // It looks at the machine: record.test.mjs.
  for (const tests of ["recorded", "shop"]) put(`tools/walk/${tests}.test.mjs`, "");
  for (const file of ["walk.sh", "walk/walked.sh", "walk/as-caller.sh", "walk/compare.mjs"]) fs.copyFileSync(path.join(HERE, "..", file), path.join(at, "tools", file));
  commit("one");
  put("target/built", "");
  return { at, put, commit, read, run, walk, git, standIn, gone: () => fs.rmSync(at, { recursive: true, force: true }) };
}

test("a commit that ships what was walked may be released, whatever else it changed", () => {
  const t = tree();
  assert.match(t.run("check").said, /nobody has walked/, "before any walk");
  assert.match(t.walk().said, /as walked/);
  t.commit("the recording");
  t.put("docs/e.md", "two\n");
  t.commit("a guide");
  assert.equal(t.run("check").code, 0);
  assert.equal(t.run("note", "a reason nobody needed").said, "", "its notes have nothing to say");
  t.gone();
});

test("one that ships anything else is refused, by name, until somebody says why it goes out", () => {
  const t = tree();
  t.walk();
  t.put("web/d.ts", "two\n");
  t.commit("the dashboard");
  const refused = t.run("check");
  assert.equal(refused.code, 1);
  assert.match(refused.said, /changed since the last walk \([0-9a-f]{40}\): web\n/);
  assert.match(refused.said, /tools\/walk\.sh record/);
  for (const none of ["", "   ", " \t\r\n "]) {
    assert.equal(t.run("check", none).code, 1, "no reason is no reason");
    assert.equal(t.run("note", none).said, "");
  }
  const reason = "a fix for $(touch told) that cannot wait";
  const passed = t.run("check", reason);
  assert.equal(passed.code, 0);
  assert.ok(passed.said.includes(reason), passed.said);
  assert.equal(t.run("note", reason).said, `\n**Released before it was walked by hand:** ${reason}\n`);
  assert.ok(!/^::/m.test(t.run("check", `${reason}\n::set-output name=x::y`).said), "a line of its own is a command to the runner");
  assert.equal(fs.existsSync(path.join(t.at, "told")), false);
  t.gone();
});

test("one is refused for any path but those that never ship, also one nobody thought of, or that went", () => {
  const t = tree();
  t.walk();
  t.commit("the recording");
  const refusedFor = (name) => {
    const refused = t.run("check");
    assert.equal(refused.code, 1, name);
    assert.ok(refused.said.includes(`: ${name}\n`), refused.said);
    t.git("reset", "-q", "--hard", "HEAD~1");
    assert.equal(t.run("check").code, 0);
  };
  for (const file of [...ONCE_FORGOTTEN, "new/thing.rs"]) {
    t.put(file, "two\n");
    t.commit("what the programs hold");
    refusedFor(file.split("/")[0]);
  }
  t.git("rm", "-qr", "install");
  t.commit("without the install");
  refusedFor("install");
  t.put("README.md", "two\n");
  t.put("docs/README.md", "two\n");
  t.commit("guides");
  assert.equal(t.run("check").code, 0);
  t.put("web/README.md", "in a folder that ships\n");
  t.commit("another");
  refusedFor("web");
  // Git that cannot say what the commit holds is no walk of it.
  fs.renameSync(path.join(t.at, ".git"), path.join(t.at, "away"));
  assert.notEqual(t.run("check").code, 0);
  t.gone();
});

// Git took one side's id for the dashboard and the other's for the programs while each had a line of its own, and marked
// only the commit: what nobody had ever run together passed as walked.
test("two walks merged are no walk of what the merge ships, however their recordings are put together", () => {
  const t = tree();
  const recording = "tools/walk/recorded/walked";
  t.walk();
  t.commit("the recording");
  const from = t.git("rev-parse", "HEAD").trim();
  const walked = {};
  for (const [branch, file] of [["screens", "web/d.ts"], ["programs", "bins/a.rs"]]) {
    t.git("checkout", "-q", "-b", branch, from);
    t.put(file, "two\n");
    t.commit(branch);
    assert.match(t.walk().said, /as walked/);
    t.commit(`the recording of ${branch}`);
    assert.equal(t.run("check").code, 0);
    walked[branch] = t.read(recording);
  }
  assert.throws(() => t.git("merge", "-q", "screens"), "git joins no two recordings by itself");
  const marked = t.read(recording);
  const side = (kept) => { let on = "both"; return marked.split("\n").filter((line) => { const mark = /^(<{7}|={7}|>{7})/.exec(line)?.[0][0]; if (mark) on = { "<": "ours", "=": "theirs", ">": "both" }[mark]; return !mark && (on === "both" || kept.includes(on)); }).join("\n"); };
  assert.equal(side(["ours"]), walked.programs, "one side of what git marks is that side's whole recording");
  assert.equal(side(["theirs"]), walked.screens);
  t.put("tools/walk/recorded/shop.txt", "either\n");
  t.commit("the merge");
  for (const kept of [["ours"], ["theirs"], ["ours", "theirs"]]) {
    t.put(recording, side(kept));
    t.commit(`the merge, keeping ${kept}`);
    const refused = t.run("check");
    assert.equal(refused.code, 1, `keeping ${kept}: ${refused.said}`);
    assert.match(refused.said, /changed since the last walk \([0-9a-f]{40}\): (bins|web)\n/);
  }
  // Both kept are two walks, and what either was of may still be released.
  t.git("checkout", "-q", "programs", "--", "bins", "web");
  t.git("checkout", "-q", from, "--", "bins");
  t.git("checkout", "-q", "screens", "--", "web");
  t.commit("what was walked on one side");
  assert.equal(t.run("check").code, 0);
  assert.match(t.walk().said, /as walked/);
  assert.equal(t.read(recording).trim().split("\n").length, 2, "the next walk takes the place of both");
  t.gone();
});

// The runner reads a line that starts with `::` as a command, and dash's `echo` makes a line of a typed `\\n`. A path
// is as much another's text as a reason is: git writes a new line in a name as those two characters.
test("neither a reason nor a path puts a line of its own in the log, whatever is typed in it", () => {
  const t = tree();
  t.put("x\n::add-mask::a path", "one\n");
  t.commit("a path with a new line in it");
  const commands = (said) => said.split("\n").filter((line) => line.startsWith("::"));
  const refused = t.run("check");
  assert.equal(refused.code, 1);
  assert.deepEqual(commands(refused.said).map((line) => line.slice(0, 9)), ["::error::"], refused.said);
  for (const typed of ["cannot wait\\n::error::made by the reason", "cannot\\cwait", "cannot\n::error::wait"]) {
    const { code, said } = t.run("check", typed);
    assert.equal(code, 0, said);
    assert.match(said, /^released without a walk [^\n]*\n$/, "one whole line");
    assert.ok(said.endsWith(`: ${typed.replace("\n", " ")}\n`), said);
  }
  t.gone();
});

test("a walk without what builds it on its path says how to start it, as the refusal of a release does", () => {
  const t = tree();
  const how = 'sudo env "PATH=$PATH" tools/walk.sh';
  assert.ok(t.run("check").said.includes(`${how} record`));
  // As sudo starts it, whose own path has nothing of ~/.cargo/bin.
  const none = t.walk({ WALK_CARGO: "cargo-that-is-only-in-somebodys-home" });
  assert.equal(none.code, 2);
  assert.match(none.said, /nothing walked: no cargo-that-is-only-in-somebodys-home on this path/);
  assert.ok(none.said.includes(how), none.said);
  t.gone();
});

test("a whole walk is of what its commit builds, however old what was there, and is written down", () => {
  const t = tree();
  assert.match(t.walk().said, /as walked/);
  assert.match(t.read("target/built"), /^cargo build .*--target-dir \S+\/target /m, "where run.sh starts them from");
  t.put("bins/a.rs", "two\n");
  t.put("web/d.ts", "two\n");
  t.commit("a program and the screens");
  assert.match(t.walk().said, /as walked/);
  assert.equal(t.read("tools/walk/recorded/shop.txt"), "two\ntwo\ntwo\n", "the programs, the dashboard and weft.sh");
  // Cargo links no program again for code it does not take: its time says nothing of its age.
  t.put("crates/b.rs", "two\n");
  t.commit("what no program takes");
  const again = t.walk();
  assert.match(again.said, /as walked/);
  assert.equal(again.code, 0);
  t.commit("the recording");
  assert.equal(t.run("check").code, 0);
  t.gone();
});

test("one that only walks, or compares, is written down by its steps, whatever answers otherwise than recorded", () => {
  const t = tree();
  t.put("tools/walk/recorded/shop.txt", "one\n");
  for (const [mode, code] of [["steps", 0], ["check", 1]]) {
    const { code: ended, said } = t.walk({}, mode);
    assert.equal(ended, code, said);
    assert.match(said, /wrote down [0-9a-f]+ as walked/);
    assert.equal(t.read("tools/walk/recorded/shop.txt"), "one\n", "what was recorded is left");
    assert.equal(t.run("check").code, 0);
    fs.rmSync(path.join(t.at, "tools/walk/recorded/walked"));
  }
  t.put("during.sh", "exit 1\n");
  for (const mode of ["steps", "check"]) assert.doesNotMatch(t.walk({}, mode).said, /wrote down/, "a step that failed");
  t.gone();
});

test("on a fresh clone, with no folder for the recordings, a whole walk is written down in every mode", () => {
  for (const [mode, code] of [["steps", 0], ["check", 1], ["record", 0]]) {
    const t = tree();
    assert.equal(fs.existsSync(path.join(t.at, "tools/walk/recorded")), false);
    const { code: ended, said } = t.walk({}, mode);
    assert.match(said, /wrote down [0-9a-f]+ as walked/, `${mode}: ${said}`);
    assert.equal(ended, code, `${mode}: ${said}`);
    assert.equal(t.run("check", "").code, 0, mode);
    t.gone();
  }
});

// press.test.mjs opens a browser with the dashboard's Playwright, which a fresh clone does not have, and looked for it
// where WALK_TREE says, which is nowhere but for another checkout. It passed on a machine with a Playwright of its own.
test("a whole walk's own tests run with the Playwright its build installs", () => {
  const t = tree();
  t.put(".git/info/exclude", "node_modules\n");
  t.standIn("pnpm", `case "$*" in install*) at=dashboard/node_modules/@playwright/test; mkdir -p $at; echo 'exports.whose = "the dashboard";' > $at/index.js ;; esac\n${PNPM}`);
  fs.copyFileSync(path.join(HERE, "stack.mjs"), path.join(t.at, "tools/walk/stack.mjs"));
  t.put("tools/walk/shop.test.mjs", 'import { playwright } from "./stack.mjs";\nif (playwright().whose !== "the dashboard") throw new Error("another Playwright");\n');
  const { code, said } = t.walk();
  assert.equal(code, 0, said);
  assert.match(said, /as walked/);
  t.gone();
});

test("a walk that could not be written down, or recorded, does not end well", () => {
  const t = tree();
  const recorded = path.join(t.at, "tools/walk/recorded");
  const badly = (mode, why, more) => {
    const { code, said } = t.walk(more, mode);
    assert.equal(code, 1, `${mode}, ${why}: ${said}`);
    assert.doesNotMatch(said, /wrote down|recorded 1 areas/, `${mode}, ${why}`);
  };
  // A folder where the file goes: root, who walks, may write any file there is.
  fs.mkdirSync(path.join(recorded, "walked"), { recursive: true });
  for (const mode of ["steps", "check"]) badly(mode, "the file");
  assert.equal(t.walk().code, 1, "record, the file");
  fs.rmSync(recorded, { recursive: true });
  t.standIn("mkdir", `case "$*" in *recorded) exit 1 ;; esac; exec /bin/mkdir "$@"`);
  for (const mode of ["steps", "check", "record"]) badly(mode, "the folder");
  badly("record", "the folder, for one area", { WALK_ONLY: "shop" });
  t.gone();
});

test("a walk of what does not build walks nothing, and one of some areas builds and writes down nothing", () => {
  const t = tree();
  t.walk();
  fs.rmSync(path.join(t.at, "tools/walk/recorded/walked"));
  t.put("target/built", "");
  assert.equal(t.walk({ WALK_ONLY: "shop" }).code, 0);
  assert.equal(t.read("target/built"), "");
  fs.rmSync(path.join(t.at, "tools/walk/recorded/shop.txt"));
  t.put("web/broken", "");
  const broken = t.walk();
  assert.equal(broken.code, 2);
  assert.match(broken.said, /the screens do not build/);
  for (const file of ["shop.txt", "walked"]) assert.equal(fs.existsSync(path.join(t.at, "tools/walk/recorded", file)), false, file);
  t.gone();
});

test("a walk of what changed is of the areas it reaches, with programs built for it, and never written down as whole", () => {
  const t = tree();
  const reaches = (does) => t.standIn("cargo", `case "$*" in "xtask walk-areas") ${does}; exit ;; esac\n${CARGO}`);
  fs.appendFileSync(path.join(t.at, "tools/walk/run.sh"), 'echo "walked: $WALK_ONLY"; exit "$(cat target/ends 2> /dev/null || echo 0)"\n');
  t.commit("a walk that says what it is of");
  const kept = () => fs.existsSync(path.join(t.at, "tools/walk/recorded"));
  reaches("echo 'why: shop' >&2; echo shop; echo env");
  assert.deepEqual(t.walk({}, "changed --list"), { code: 0, said: "shop\nenv\nwhy: shop\n" });
  assert.equal(t.read("target/built"), "", "a list builds nothing");
  for (const [ends, code] of [["0", 0], ["1", 1], ["2", 2]]) {
    t.put("target/ends", ends);
    const walked = t.walk({}, "changed");
    assert.equal(walked.code, code, walked.said);
    assert.match(walked.said, /walked: shop env\n/);
  }
  assert.match(t.read("target/built"), /cargo build/);
  t.put("target/built", "");
  reaches("echo 'docs alone' >&2");
  assert.deepEqual(t.walk({}, "changed"), { code: 0, said: "nothing to walk\ndocs alone\n" });
  reaches("exit 1");
  for (const more of [{}, { WALK_ONLY: "shop" }, { WALK_TREE: os.tmpdir() }]) assert.equal(t.walk(more, "changed").code, 2);
  assert.equal(t.walk({}, "changed --lst").code, 2);
  assert.equal(t.read("target/built") + kept(), "false", "nothing built, nothing written down");
  t.gone();
});

test("a walk of changes no commit holds, or of a tree that moved on meanwhile, is not written down", () => {
  const t = tree();
  const written = () => fs.existsSync(path.join(t.at, "tools/walk/recorded/walked"));
  t.put("docs/e.md", "a guide being written\n");
  t.put("new.toml", "");
  assert.match(t.walk().said, /changes no commit has: \?\? new.toml\n/);
  fs.rmSync(path.join(t.at, "new.toml"));
  t.put("bins/a.rs", "two\n");
  assert.match(t.walk().said, /changes no commit has/);
  // Put away before the walk ends: what was walked is still what no commit has.
  t.put("during.sh", "git checkout -q -- bins\n");
  assert.match(t.walk().said, /changes no commit has/);
  assert.equal(written(), false);
  t.put("during.sh", "echo three > bins/a.rs; git -c user.name=walk -c user.email=walk@example.com -c commit.gpgsign=false commit -qam three\n");
  assert.match(t.walk().said, /not written down as walked: .* moved on/);
  assert.equal(written(), false);
  t.gone();
});

test("a walk of another checkout leaves what was written down of this one", () => {
  const t = tree();
  const other = fs.mkdtempSync(path.join(os.tmpdir(), "weft-walked-other-"));
  t.git("clone", "-q", t.at, other);
  t.put("bins/a.rs", "two\n");
  t.commit("the change");
  t.walk();
  const before = t.read("tools/walk/recorded/walked");
  const said = t.walk({ WALK_TREE: other }).said;
  assert.match(said, /not written down as walked: .* is not the checkout/);
  assert.equal(t.read("tools/walk/recorded/walked"), before);
  assert.equal(t.run("check").code, 0);
  fs.rmSync(other, { recursive: true, force: true });
  t.gone();
});

test("what a walk under sudo builds is built as who called it, where the checkout is theirs", () => {
  const t = tree();
  const me = os.userInfo().username;
  t.standIn("id", `[ "$*" = -u ] && echo 0`);
  t.standIn("runuser", `echo "as $2" >> "$BUILT"; while [ "$1" != -- ]; do shift; done; shift; exec "$@"`);
  assert.match(t.walk({ SUDO_USER: me }).said, /as walked/);
  const built = t.read("target/built").split("\n");
  assert.equal(built[0], `as ${me}`, "before anything is built");
  assert.ok(built.some((line) => line.startsWith("cargo build")));
  // A folder of root's is one they cannot leave by changing branch.
  t.standIn("mkdir", `[ "$*" != "-p ${t.at}/tools/walk/recorded" ] || [ -d "$2" ] || echo "recorded made" >> "$BUILT"; exec /bin/mkdir "$@"`);
  for (const mode of ["steps", "check", "record"]) {
    fs.rmSync(path.join(t.at, "tools/walk/recorded"), { recursive: true });
    t.put("target/built", "");
    t.walk({ SUDO_USER: me }, mode);
    assert.match(t.read("target/built"), new RegExp(`^as ${me}\nrecorded made$`, "m"), mode);
  }
  t.put("target/built", "");
  assert.match(t.walk({ SUDO_USER: `not-${me}` }).said, /as walked/);
  assert.ok(!t.read("target/built").includes("as "), "somebody else's checkout is built as root");
  t.gone();
});

// A walk built weft.sh as root in a checkout that is somebody's, and left it so: they could not build over it, and a
// whole walk stopped there. `nobody` calls here, since only root could make a file that is another's than the test's.
test("what an earlier walk left to root is the caller's again before they build over it", () => {
  const t = tree();
  t.standIn("id", `[ "$*" = -u ] && echo 0`);
  t.standIn("stat", "echo nobody");
  t.standIn("chown", `for last; do echo "$1 $2 $last" >> "$BUILT"; done`);
  t.standIn("runuser", `echo "as $2" >> "$BUILT"; while [ "$1" != -- ]; do shift; done; shift; exec "$@"`);
  const left = ["web/site/dist/index.html", "web/site/.astro/types.d.ts", "web/site/node_modules/.astro/deps.js", "target/debug/weft"];
  t.put(".git/info/exclude", "node_modules\n.astro\n");
  for (const file of [...left, "tools/walk/recorded/env.txt"]) t.put(file, "");
  assert.match(t.walk({ SUDO_USER: "nobody" }).said, /as walked/);
  const first = t.read("target/built").split("as nobody\n")[0].split("\n");
  for (const file of left) for (let at = file; at !== "."; at = path.dirname(at)) assert.ok(first.includes(`-h nobody: ${at}`), `${at} in ${first.join(", ")}`);
  assert.ok(!first.some((line) => line.includes("bins")), "and nothing it does not build into");
  assert.match(t.read("target/built"), /^-h nobody: tools\/walk\/recorded$/m, "the folder of recordings too, to change branch over");
  t.gone();
});
