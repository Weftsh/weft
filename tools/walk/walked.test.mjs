// What a release asks of tools/walk/walked.sh: that a commit ships what was walked, or that somebody says why not.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const SCRIPT = path.join(import.meta.dirname, "walked.sh");

/** A repository with something in each shipped path, its programs built, and the walk's own folder. */
function tree() {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-walked-"));
  const git = (...args) => execFileSync("git", ["-c", "user.name=walk", "-c", "user.email=walk@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: at, encoding: "utf8" });
  const put = (file, text) => { fs.mkdirSync(path.dirname(path.join(at, file)), { recursive: true }); fs.writeFileSync(path.join(at, file), text); };
  const commit = (say) => { git("add", "-A"); git("commit", "-q", "-m", say); };
  const run = (...args) => { const ran = spawnSync("sh", [path.join(at, "tools/walk/walked.sh"), ...args], { cwd: at, encoding: "utf8" }); return { code: ran.status, said: ran.stdout + ran.stderr }; };
  git("init", "-q");
  for (const file of ["bins/a.rs", "crates/b.rs", "install/c.sh", "web/d.ts", "Cargo.lock", "docs/e.md", "tools/walk/recorded/shop.txt"]) put(file, "one\n");
  put(".gitignore", "target\n");
  fs.copyFileSync(SCRIPT, path.join(at, "tools/walk/walked.sh"));
  commit("one");
  for (const program of ["weft", "weft-agent", "weft-router", "weft-control-plane"]) put(`target/debug/${program}`, "built\n");
  return { at, put, commit, run, gone: () => fs.rmSync(at, { recursive: true, force: true }) };
}

test("a commit that ships what was walked may be released, whatever else it changed", () => {
  const t = tree();
  assert.match(t.run("check").said, /nobody has walked/, "before any walk");
  assert.match(t.run("write", t.at).said, /as walked/);
  t.commit("the recording");
  t.put("docs/e.md", "two\n");
  t.commit("a guide");
  assert.equal(t.run("check").code, 0);
  assert.equal(t.run("note", "a reason nobody needed").said, "", "its notes have nothing to say");
  t.gone();
});

test("one that ships anything else is refused, by name, until somebody says why it goes out", () => {
  const t = tree();
  t.run("write", t.at);
  t.put("web/d.ts", "two\n");
  t.commit("the dashboard");
  const refused = t.run("check");
  assert.equal(refused.code, 1);
  assert.match(refused.said, /changed since the last walk \([0-9a-f]{40}\): web\n/);
  assert.match(refused.said, /tools\/walk\.sh record/);
  assert.equal(t.run("check", "").code, 1, "no reason is no reason");
  const reason = "a fix for $(touch told) that cannot wait";
  const passed = t.run("check", reason);
  assert.equal(passed.code, 0);
  assert.ok(passed.said.includes(reason), passed.said);
  assert.equal(t.run("note", reason).said, `\n**Released before it was walked by hand:** ${reason}\n`);
  assert.ok(!/^::/m.test(t.run("check", `${reason}\n::set-output name=x::y`).said), "a line of its own is a command to the runner");
  assert.equal(fs.existsSync(path.join(t.at, "told")), false);
  t.gone();
});

test("a walk of changes no commit holds, or of programs older than their code, is not written down", () => {
  const t = tree();
  t.put("bins/a.rs", "two\n");
  assert.match(t.run("write", t.at).said, /changes no commit has/);
  t.commit("two");
  const later = new Date(Date.now() + 60_000);
  fs.utimesSync(path.join(t.at, "bins/a.rs"), later, later);
  assert.match(t.run("write", t.at).said, /bins\/a\.rs is newer than/);
  assert.equal(fs.existsSync(path.join(t.at, "tools/walk/recorded/walked")), false);
  t.gone();
});
