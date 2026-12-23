// What a release asks of tools/walk/walked.sh: that a commit ships what was walked, or that somebody says why not.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const HERE = import.meta.dirname;
const PROGRAMS = ["weft", "weft-agent", "weft-router", "weft-control-plane"];
// Stand-ins for the two that build: what they make holds what it was made from, so a walk of old programs or screens
// shows. As cargo does, this one leaves a program alone whose code is the same, with the time it was linked at.
const CARGO = `echo "cargo $*" >> "$BUILT"; mkdir -p target/debug
for p in ${PROGRAMS.join(" ")}; do cmp -s bins/a.rs target/debug/$p || cp bins/a.rs target/debug/$p; touch -d 2020-01-01 target/debug/$p; done`;
const PNPM = `echo "pnpm $*" >> "$BUILT"; [ ! -e web/broken ] || { echo "the screens do not build"; exit 1; }
case "$*" in *dashboard*build) out=web/dashboard/out ;; *site*build) out=web/site/dist ;; *) exit 0 ;; esac
mkdir -p $out && cp web/d.ts $out/index.html`;
// And for the walk itself: one area, whose recording says which programs and screens it was served.
const RUN = `cd "$1" && mkdir -p "$2/norm" "$2/said" && : > "$2/said/shop.txt" && [ ! -e during.sh ] || sh ./during.sh
cat target/debug/weft-agent web/dashboard/out/index.html web/site/dist/index.html > "$2/norm/shop.txt"`;

/** A repository with something in each shipped path, the walk's own folder, and what builds and walks it stood in for. */
function tree() {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-walked-"));
  const git = (...args) => execFileSync("git", ["-c", "user.name=walk", "-c", "user.email=walk@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: at, encoding: "utf8" });
  const put = (file, text) => { fs.mkdirSync(path.dirname(path.join(at, file)), { recursive: true }); fs.writeFileSync(path.join(at, file), text); };
  const commit = (say) => { git("add", "-A"); git("commit", "-q", "-m", say); };
  const read = (file) => fs.readFileSync(path.join(at, file), "utf8");
  const { NODE_TEST_CONTEXT, WALK_ONLY, WALK_TREE, WALK_OUT, WALK_CARGO, ...own } = process.env;
  const env = { ...own, PATH: `${at}/stand-ins:${process.env.PATH}`, BUILT: path.join(at, "target/built") };
  const start = (shell, script, args, more) => { const ran = spawnSync(shell, [path.join(at, script), ...args], { cwd: at, encoding: "utf8", env: { ...env, ...more } }); return { code: ran.status, said: ran.stdout + ran.stderr }; };
  const run = (...args) => start("sh", "tools/walk/walked.sh", args);
  const walk = (more = {}) => start("bash", "tools/walk.sh", ["record"], more);
  git("init", "-q");
  for (const file of ["bins/a.rs", "crates/b.rs", "install/c.sh", "web/d.ts", "Cargo.lock", "docs/e.md", "tools/walk/recorded/shop.txt"]) put(file, "one\n");
  put(".gitignore", "target\nout\ndist\nstand-ins\nduring.sh\nbroken\n");
  for (const [name, does] of [["cargo", CARGO], ["pnpm", PNPM]]) { put(`stand-ins/${name}`, `#!/bin/sh\nset -e\n${does}\n`); fs.chmodSync(path.join(at, "stand-ins", name), 0o755); }
  put("tools/walk/run.sh", `#!/bin/bash\nset -e\n${RUN}\n`);
  fs.chmodSync(path.join(at, "tools/walk/run.sh"), 0o755);
  for (const tests of ["recorded", "shop"]) put(`tools/walk/${tests}.test.mjs`, "");
  for (const file of ["walk.sh", "walk/walked.sh"]) fs.copyFileSync(path.join(HERE, "..", file), path.join(at, "tools", file));
  commit("one");
  put("target/built", "");
  return { at, put, commit, read, run, walk, git, gone: () => fs.rmSync(at, { recursive: true, force: true }) };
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

test("a walk of changes no commit holds, or of a tree that moved on meanwhile, is not written down", () => {
  const t = tree();
  const written = () => fs.existsSync(path.join(t.at, "tools/walk/recorded/walked"));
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
