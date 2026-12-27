#!/usr/bin/env bash
help() {
  cat <<'HELP'
Runs every gate a change reaches (`cargo xtask affected`) and says only what failed.

  gates.sh                        run it anywhere in the checkout, to repeat CI's answer here
  gates.sh --database COMMAND...  run one command with a throwaway Postgres, as the gates run the tests that need one

It first installs what is missing of cargo-nextest, cargo-machete, ast-grep and Semgrep, ready-made, at CI's releases,
and says so when the branch is behind main. All green is one line. Otherwise it says for each failure:
  FAILED gate: test    "(also on main)" after it: it fails on origin/main on this machine too. It still counts. No such
                       mark: main does not have it, or it could not be tried there
  | ...                at most 20 lines of what it said, from the one that names the fault
  again: ...           what repeats only that one, from the root of the checkout
"not run here" is a gate, or a part of one, this machine cannot run: CI does.
The last line says what happened, what to do next and where the whole log is.
Exit code 0: all that ran is green. 1: something failed, or a tool could not be installed. 2: it could not start.
HELP
}

# What ci.yml's `tool:` lines install (gates_test.py holds the two to each other): program, release, architecture, the
# archive's sha256 and its address. In here and not in a file beside it, because agents run a copy of this one file.
READY_MADE='
cargo-nextest 0.9.154 x86_64  4168dffaa1d41dd9490c7027e4f59fe654d0a139cebcc96bf418d42c7c4b0e31 nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-x86_64-unknown-linux-gnu.tar.gz
cargo-nextest 0.9.154 aarch64 991bd6d0abb41769429936b95e3ae3f925e61a6098cc205d73aca3b1bffabe80 nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-aarch64-unknown-linux-gnu.tar.gz
cargo-machete 0.10.1  x86_64  785d381985140ffa172246d82089adeb7f2eb9c774d961c48f77a4494023afb5 bnjbvr/cargo-machete/releases/download/v0.10.1/cargo-machete-v0.10.1-x86_64-unknown-linux-musl.tar.gz
cargo-machete 0.10.1  aarch64 32271da65eee1b52af60aad7ed34c0466d05b58988fbaeadda510bcef5765282 bnjbvr/cargo-machete/releases/download/v0.10.1/cargo-machete-v0.10.1-aarch64-unknown-linux-musl.tar.gz
'

set -uo pipefail
stop() { echo "could not start: $1" >&2; exit 2; }

# The throwaway Postgres of xtask/src/postgres.rs, for one command.
with_database() {
  # `${as[@]+...}`: under `set -u`, bash before 4.4 (a Mac's is 3.2) takes an empty array for one that is not set.
  local bin port status as=()
  [ $# -gt 0 ] || stop "--database needs the command to run"
  bin=${WEFT_POSTGRES_BIN:-$(find /usr/lib/postgresql/*/bin -maxdepth 0 2>/dev/null | sort -V | tail -1)}
  [ -x "$bin/initdb" ] || stop "no Postgres here: install it, or set WEFT_POSTGRES_BIN to the folder of initdb"
  if [ "$(id -u)" = 0 ]; then chown postgres "$work" && as=(runuser -u postgres --); fi
  port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
  (cd "$work" && ${as[@]+"${as[@]}"} "$bin/initdb" -D "$work/data" -U weft --auth=trust -E UTF8 --no-sync &&
    ${as[@]+"${as[@]}"} "$bin/pg_ctl" -D "$work/data" -l "$work/log" -w -s start \
      -o "-p $port -k $work -c listen_addresses=127.0.0.1 -c max_connections=300 -c fsync=off \
        -c shared_preload_libraries=pg_stat_statements -c pg_stat_statements.max=100000 \
        -c pg_stat_statements.track_utility=off") >"$work.said" 2>&1 ||
    stop "Postgres did not start: $(cat "$work.said" "$work/log" 2>/dev/null | tail -n 3)"
  WEFT_TEST_DATABASE_URL="postgres://weft@127.0.0.1:$port/postgres" "$@"
  status=$?
  (cd "$work" && ${as[@]+"${as[@]}"} "$bin/pg_ctl" -D "$work/data" -m immediate -s stop)
  return "$status"
}

# `ready_made <program>` and `with_pip <program> <requirements>` install one, or print why they could not.
ready_made() {
  local name release arch sum address got system machine bin=${CARGO_HOME:-$HOME/.cargo}/bin
  system=$(uname -s) machine=$(uname -m)
  [ "$system" = Linux ] && read -r name release arch sum address < <(grep -E "^$1 +[^ ]+ +$machine " <<<"$READY_MADE") ||
    { echo "no ready-made $1 for $system on $machine"; return 1; }
  curl -fsSL --retry 3 -o "$work/$name.tar.gz" "https://github.com/$address" 2>"$work/why" ||
    { echo "$name $release could not be downloaded: $(tail -1 "$work/why")"; return 1; }
  got=$({ sha256sum "$work/$name.tar.gz" 2>/dev/null || shasum -a 256 "$work/$name.tar.gz"; } | cut -d' ' -f1)
  [ "$got" = "$sum" ] ||
    { echo "$name $release has another checksum: $got, and not $sum. It was not installed"; return 1; }
  { mkdir -p "$work/$name" "$bin" && tar -xzf "$work/$name.tar.gz" -C "$work/$name" &&
    install -m 755 "$(find "$work/$name" -type f -name "$name")" "$bin/$name"; } 2>"$work/why" ||
    { echo "$name $release could not be unpacked: $(tail -1 "$work/why")"; return 1; }
}
with_pip() {
  local venv=$HOME/.cache/weft-$1
  { python3 -m venv --clear "$venv" && "$venv/bin/pip" install -q --disable-pip-version-check -r "$2"; } \
    >"$work/why" 2>&1 || { echo "$1 could not be installed: $(tail -1 "$work/why")"; return 1; }
}
# Semgrep asks its maker for a newer release, for minutes where the network refuses it, unless it is told not to.
# `need <program> <its gate> <what the log says when it was missed> <how to install it>...`: only when it does not run
# yet.
need() {
  local gate=$2 missed=$3 why
  case $1 in
    cargo-*) cargo "${1#cargo-}" --version ;;
    semgrep) semgrep --version --disable-version-check ;;
    *) "$1" --version ;;
  esac >/dev/null 2>&1 && return
  why=$("${@:4}") || printf '%s\t%s\t%s\n' "$gate" "$missed" "$why" >>"$work/not-installed"
}

case ${1:-} in
  '' | --database) ;;
  -h | --help) help; exit 0 ;;
  *) help >&2; stop "it does not know $1" ;;
esac
# By its real path, as programs print it. A Mac's mktemp looks at TMPDIR only when it is given a name.
work=$(mktemp -d "${TMPDIR:-/tmp}/weft-gates-work-XXXXXX") && work=$(cd "$work" && pwd -P) || stop "no folder for its work"
trap 'rm -rf "$work" "$work.said"' EXIT
if [ "${1:-}" = --database ]; then shift; with_database "$@"; exit; fi

self=$(realpath "$0")
root=$(git rev-parse --show-toplevel 2>/dev/null) && cd "$root" && [ -d xtask ] || stop "run it inside a checkout of Weft"

if [ "$(git rev-parse --is-shallow-repository)" = true ]; then deepen=--unshallow; fi
if ! git fetch -q ${deepen:-} origin main 2>"$work/why"; then
  echo "main could not be fetched ($(tail -1 "$work/why")): this compares with origin/main as it was last fetched."
fi
behind=$(git rev-list --count HEAD..origin/main 2>/dev/null || echo 0)
[ "$behind" = 0 ] || echo "The branch is behind main by $behind commit(s): \`git merge origin/main\`, then run this again. Going on without."

export PATH="$PATH:$HOME/.cache/weft-ast-grep/bin:$HOME/.cache/weft-semgrep/bin"
need cargo-nextest tests 'cargo-nextest not installed' ready_made cargo-nextest
need cargo-machete 'unused dependencies' 'SKIPPED: cargo-machete' ready_made cargo-machete
need ast-grep 'Rust rule pack' 'SKIPPED: ast-grep' with_pip ast-grep .unslop/requirements.txt
need semgrep Semgrep 'SKIPPED: semgrep' with_pip semgrep .semgrep/requirements.txt

log=$(mktemp "${TMPDIR:-/tmp}/weft-gates-XXXXXX") || stop "no file for its log"
cargo xtask affected >"$log" 2>&1 </dev/null
status=$?

cat >"$work/read.py" <<'PYTHON'
import os
import re
import shlex
import signal
import subprocess
import sys

log, status, work, me = sys.argv[1], int(sys.argv[2]), sys.argv[3], shlex.quote(sys.argv[4])
root = os.getcwd()
MOST = 20
# Seconds a command gets on main.
LIMIT = float(os.environ.get("WEFT_GATES_MAIN_LIMIT", "900"))
CHROME = "CHROME_PATH=" + shlex.quote(os.environ.get("CHROME_PATH", "/usr/bin/google-chrome"))
# The line that names the fault, the surest first.
FAULT = [r"^\s*✘", r"panicked at", r"^Diff in ", r"^error\b", r"^Error: ", r"^✖ (?!\d+ problem)|^\s*not ok ", r"\berror\b|\bError\b|\[warn\]|FAIL"]
# nextest: `FAIL [   0.008s] ( 3/12) weft-domain abuse::tests::name`, or another word of nextest_lines_test.txt.
TEST = re.compile(r"^ *(?:FAIL \+ LEAK|ABORT SIG \d+|[A-Z][A-Z0-9-]+) \[[^]]*\] +(?:\([^)]*\) +)?(\S+) +(\S.*)$")
# Playwright: `  ✘  1 [project] › file.spec.js:21:3 › Feature › Scenario @tag (5.9s)`, and later what it said, after
# `  1) [project] › file.spec.js:21:3 › Feature › Scenario @tag › the step ────`. A shard puts `[2/3] ` before each.
SHARD = re.compile(r"^\[\d+/\d+\] ")
SCENARIO = re.compile(r"^ +✘ +\d+ .*?(\S+\.spec\.[jt]s:\d+:\d+) › (.*?)(?: @\S+)*(?: \(\d\S*\))?$")
SAID = re.compile(r"^  \d+\) .*?(\S+\.spec\.[jt]s:\d+:\d+) › ")

def read(path):
    with open(path, encoding="utf-8", errors="replace") as file:
        return re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", file.read()).splitlines()


def fault(lines):
    """Where the line is that names the fault, or None."""
    found = (at for sort in FAULT for at, line in enumerate(lines) if re.search(sort, line))
    return next(found, None)


def excerpt(lines):
    at = fault(lines)
    # An indented one says what is wrong in the file the line before it names.
    start = max(0, len(lines) - MOST) if at is None else max(0, at - lines[at].startswith(" "))
    return [line if len(line) < 500 else line[:500] + " ..." for line in lines[start : start + MOST] if line.strip(" ─")]


def plain(line):
    """A line without what differs between two checkouts: where they are, and numbers."""
    return re.sub(r"\d+", "0", line.replace(root, "").replace(f"{work}/main", "")).strip()


def failed_tests(lines):
    """nextest's failed tests, from the list at its end, each with what it printed."""
    # A gate can run nextest twice, and stops at the first run that fails: the last run is the one to read.
    last = lambda sort: max((at for at, line in enumerate(lines) if re.match(sort, line)), default=-1)
    end = last(r"^ +Summary \[")
    if end <= last(r"^ +Starting \d+ tests? "):
        return []
    listed = [match.groups() for match in map(TEST.match, lines[end + 1 :]) if match]
    starts = {match.groups(): at for at, match in enumerate(map(TEST.match, lines[:end])) if match}
    ends = [*sorted(starts.values()), end]
    said = lambda test: lines[starts[test] + 1 : min(e for e in ends if e > starts[test])] if test in starts else []
    return [(test, said(test)) for test in dict.fromkeys(listed)]


def nextest(binary, test):
    crate = binary.split("::")[0]
    command = f"cargo nextest run -p {crate} -E {shlex.quote(f'binary_id(={binary}) and test(={test})')}"
    if crate == "weft-adapter-postgres" and "WEFT_TEST_DATABASE_URL" not in os.environ:
        # Through bash: agents run a copy of this file that is not executable.
        return f"bash {me} --database {command}"
    if crate == "weft-adapter-runc" and os.getuid() != 0:
        runner = f"CARGO_TARGET_{os.uname().machine.upper()}_UNKNOWN_LINUX_GNU_RUNNER"
        return f"{runner}='sudo -n --preserve-env=LLVM_PROFILE_FILE' {command}"
    return command


def of_tests(gate, lines):
    for (binary, test), said in failed_tests(lines):
        command = nextest(binary, test)
        # All scenarios are one test: each step that failed is a failure of its own, which the name of its file repeats.
        steps = [at for at, line in enumerate(said) if re.match(r"^\s*✘", line)]
        after = [at for at, line in enumerate(said) if re.match(r"^\s*(✘|Scenario)", line)] + [len(said)]
        parts = [said[at : min(end for end in after if end > at)] for at in steps]
        files = [(re.search(r"([\w.-]+\.feature):\d+", "\n".join(part)), part) for part in parts]
        files = [(named, part) for named, part in files if named]
        for named, part in files:
            yield {"gate": gate, "test": f"{test} ({named[0]})", "said": part, "again": f"WEFT_FEATURE={named[1]} {command}"}
        if not files:
            yield {"gate": gate, "test": f"{binary} {test}", "id": (binary, test), "said": said, "again": command}


def of_scenarios(gate, lines, package):
    lines = [SHARD.sub("", line) for line in lines]
    starts = {match[1]: at for at, match in enumerate(map(SAID.match, lines)) if match}
    for place, title in dict(match.groups() for match in map(SCENARIO.match, lines) if match).items():
        at = starts.get(place, len(lines))
        end = min((start for start in starts.values() if start > at), default=len(lines))
        only = shlex.quote(re.sub(r"([\\^$.*+?()\[\]{}|/])", r"\\\1", title.replace(" › ", " ")) + r"(?!\S)")
        again = f"(cd {package} && pnpm exec bddgen && {CHROME} pnpm exec playwright test --grep {only})"
        yield {"gate": gate, "test": title, "id": title, "said": lines[at + 1 : end], "again": again}


def again(gate, why, lines):
    """What repeats a gate that is not a list of tests, from what xtask says it ran."""
    ran = re.search(r"`([^`]*)` (?:in (\S+) )?exited with", why)
    types = re.search(r"\b(?:web/(\w+)|the (dashboard))'s types exited", why)
    floors = re.findall(r"(\S+)'s own tests run", why)
    if gate == "Rust rule pack" and "of the Rust pack found" in why:
        return "PATH=\"$PATH:$HOME/.cache/weft-ast-grep/bin\" ast-grep scan --config .unslop/sgconfig.yml --error ."
    if floors:
        return "cargo xtask coverage " + " ".join(floors)
    if types:
        return f"pnpm --dir web/{types[1] or types[2]} run typecheck"
    if "the control plane's build exited" in why:
        return "cargo build --locked -p weft-control-plane"
    if ran and ran[2]:
        folder = os.path.relpath(ran[2], root)
        pages = re.search(r"^Lighthouse: only (\S+), the pages", "\n".join(lines), re.M)
        pages = f"WEFT_LIGHTHOUSE_PAGES={pages[1]} " if pages and "lighthouse" in ran[1] else ""
        return f"{CHROME} {pages}pnpm --dir {folder} {ran[1].removeprefix('pnpm ')}"
    if ran and gate != "Rust rule pack":
        command = re.sub(r"^\S*/cargo ", "cargo ", ran[1].split(" -E ")[0])
        if command.startswith("cargo nextest run "):
            # Tests that ran are read above: what is left is a build that failed. Of xtask's arguments only the crates
            # stay: nextest refuses `--no-run` beside some of those on how to run the tests.
            crates = re.findall(r" (?:--workspace|(?:-p|--exclude) \S+)", command)
            return "cargo nextest run --no-run --locked" + "".join(crates)
        return command
    return {
        "format": "cargo xtask check",
        "static checks": "cargo xtask check",
        "Rust rule pack": 'PATH="$PATH:$HOME/.cache/weft-ast-grep/bin" cargo xtask check',
        "Semgrep": "cargo xtask semgrep",
        "web lint": "pnpm --dir web run lint",
        "unused dependencies": "cargo machete",
    }.get(gate, "cargo xtask affected")


def failures(lines):
    """Every failure of the gate that stopped the run, and that gate. Never none: what cannot be read is one too."""
    last = max((at for at, line in enumerate(lines) if line.startswith("xtask: ")), default=None)
    why = "\n".join(lines[last:]) if last is not None else ""
    begun = {line[2:]: at for at, line in enumerate(lines) if line.startswith("▶ ")}
    said = re.match(r"xtask: gate `(.*?)` failed", why)
    gate = said[1] if said else (list(begun)[-1] if begun and last is None else "before the first gate")
    part = lines[begun.get(gate, -1) + 1 :]
    package = next((p for p in ("web/dashboard", "web/site") if gate == {"web/dashboard": "dashboard", "web/site": "marketing site"}[p]), None)
    found = list(of_tests(gate, part)) or (list(of_scenarios(gate, part, package)) if package else [])
    if not found and gate == "static checks":
        starts = [at for at, line in enumerate(part) if line.startswith("  - ")]
        ends = [*starts[1:], next((at for at, line in enumerate(part) if line.startswith("xtask: ")), len(part))]
        found = [{"gate": gate, "said": part[a:b][:MOST], "whole": True, "again": again(gate, why, part)} for a, b in zip(starts, ends)]
    return gate, found or [{"gate": gate, "said": part, "again": again(gate, why, part)}]


def shell(command, folder):
    """How a command ended in `folder`, and what it printed."""
    env = {**os.environ, "CARGO_TARGET_DIR": f"{folder}/target"}
    out = f"{work}/tried"
    # In a group of its own, so that what it started ends with it. Not `timeout`: a Mac has none.
    with open(out, "w") as file:
        ran = subprocess.Popen(["bash", "-c", command], cwd=folder, env=env, stdin=subprocess.DEVNULL, stdout=file, stderr=file, start_new_session=True)
        for seconds, then in ((LIMIT, signal.SIGTERM), (10, signal.SIGKILL), (None, None)):
            try:
                ran.wait(seconds)
                break
            except subprocess.TimeoutExpired:
                os.killpg(ran.pid, then)
    return ran.returncode, read(out)


def on_main(found):
    """Marks what fails on origin/main too: the same test, or else the same line that names the fault."""
    main = f"{work}/main"
    if subprocess.run(["git", "worktree", "add", "-q", "--detach", main, "origin/main"], capture_output=True).returncode:
        return
    try:
        ready = {}
        for one in found:
            command = one["again"]
            # What is said of a change as a whole, such as a missing line in the changelog, main has not.
            if command == "cargo xtask affected":
                continue
            first = []
            if "pnpm" in command:
                first = ["pnpm --dir web install --frozen-lockfile --prefer-offline"]
                package = re.search(r"web/(?:dashboard|site)\b", command)
                if package and "run build" not in command:
                    first += [f"pnpm --dir {package[0]} run build", "cargo build --locked -p weft-control-plane"]
            for step in first:
                ready[step] = ready[step] if step in ready else shell(step, main)[0] == 0
            if not all(ready[step] for step in first):
                continue
            code, lines = shell(command, main)
            if code == 0:
                continue
            if "id" in one:
                there = [test for test, _ in failed_tests(lines)] + [f["id"] for f in of_scenarios("", lines, "")]
                one["main"] = one["id"] in there
            else:
                at = 0 if one.get("whole") else fault(one["said"])
                named = [line for line in excerpt(one["said"]) if not line.startswith("xtask: ")] if at is None else [one["said"][at]]
                one["main"] = bool(named) and {plain(line) for line in named} <= {plain(line) for line in lines}
    finally:
        subprocess.run(["git", "worktree", "remove", "--force", main], capture_output=True)


lines = read(log)
missed = []
for line in read(f"{work}/not-installed") if os.path.exists(f"{work}/not-installed") else []:
    missed.append(line.split("\t", 2))
instead = lambda said: next((f"{said} It could not be installed: {why}." for _, mark, why in missed if mark in said), said)
not_run = [instead(line.strip()) for line in lines if re.match(r"^  (SKIPPED|LEFT OUT|cargo-nextest not installed)", line)]
not_run = list(dict.fromkeys(re.sub(r"^(SKIPPED|LEFT OUT):? ", "", line) for line in not_run))
# A gate that needs one of them and was never reached says nothing of it itself.
not_run += [f"{gate}: {why}" for gate, mark, why in missed if not any(mark in said for said in lines)]

if status == 0 and not missed:
    print("Green: all that ran passed.", *(["Not run here: " + " | ".join(not_run)] if not_run else []), f"Next: push. The whole log: {log}")
    sys.exit(0)
for line in not_run:
    print(f"not run here: {line}")
if status == 0:
    print(f"Not green: what ran passed, but {len(missed)} tool(s) could not be installed. Next: put right what stands above, then run this again. The whole log: {log}")
    sys.exit(1)
gate, found = failures(lines)
on_main(found)
for one in found:
    print(f"\nFAILED {one['gate']}" + (f": {one['test']}" if "test" in one else "") + (" (also on main)" if one.get("main") else ""))
    print(*(f"  | {line}" for line in (one["said"] if one.get("whole") else excerpt(one["said"]))), sep="\n")
    print(f"  again: {one['again']}")
print(f"\nNot green: {len(found)} failure(s) in the gate `{gate}`, exit code {status}. The gates after it did not run. Next: fix what stands above, try it with its `again` command, then run this again. The whole log: {log}")
sys.exit(1)
PYTHON
python3 -I "$work/read.py" "$log" "$status" "$work" "$self"
