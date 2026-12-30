#!/bin/bash
# The vercel.json conformance corpus (PRD, "Host config compatibility": "a few hundred public repos that ship a
# vercel.json ... Any drop in pass rate blocks a release; the GA target is that at least 90% deploy with no edits";
# decision 0131), run by the heavy suites' workflow and by hand. It carries out specs/features/conformance.feature,
# saying each step as it holds.
#
#   tools/conformance-test.sh                       the whole corpus, then judged
#   tools/conformance-test.sh --part k/n            only every n-th entry from the k-th (k from 0): ten runners share it
#   tools/conformance-test.sh --judge <results>...  the parts' results.tsv judged together
#
# The corpus is every folder holding a vercel.json, outside node_modules, in the repositories
# tools/conformance/sources.tsv names, each read at the commit it pins and below the path it gives. Each entry is
# handed to the agent as a repository of its own holding that folder at its place and nothing else, so a build reads
# what a deploy of that folder reads. This tree, built as a release, runs as a server runs it: a control plane with its
# data in memory, an agent and a router. Each entry becomes a project whose root directory is its folder, deployed with
# no edits as production. It deploys when its build is ready and live within $CONFORMANCE_MINUTES minutes (10) and the
# router then answers its address with the app's own answer: any status under 500 that is not the router's "No app is
# deployed", after which it is asked again for a minute (tools/lib/ask-deployed.sh). Each project freezes a minute after it is last asked, so the corpus never holds the server's memory at once.
#
# Each entry's outcome goes to target/conformance/results.tsv: the entry, deployed or not, the status the router gave,
# why not (the reason its deployment failed, or else the build's last line), and why its first deploy failed when it
# was deployed twice. An entry tools/conformance/deployed.txt lists that does not deploy is deployed once more, as a
# person would, before it counts: an app whose own build fails now and then must not stop a release at random.
# Judged, the run fails if a listed entry did not deploy: a drop in the pass rate, which blocks a release. Entries
# that deploy and are not listed are printed, to add, and so is every entry that deployed only on its second try.
#
# Its ports (control plane :4780, router :8180) and folders are its own, so the e2e stack can stay up beside it.
# Builds go to target/release (or CARGO_TARGET_DIR); logs to target/conformance/log. Needs git, python3, openssl, curl
# and ss, and the network a server has (the corpus's repositories, nodejs.org, the npm registry).
set -eEuo pipefail
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=${WEFT_CONFORMANCE_DIR:-$ROOT/target/conformance}
SOURCES=$ROOT/tools/conformance/sources.tsv
DEPLOYED=$ROOT/tools/conformance/deployed.txt
MINUTES=${CONFORMANCE_MINUTES:-10}
TARGET=90
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
CP=4780 ROUTER=8180
LOG=$U/log

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
holds() { say "✓ $*"; }
fail() { say "FAILED: $*"; exit 1; }

# Judges results: what deployed against what deployed last time, and the pass rate against the PRD's target.
judge() { # <results.tsv>...
  python3 - "$DEPLOYED" "$TARGET" "$@" << 'PY'
import sys
listed_file, target, *results = sys.argv[1:]
listed = {l.strip() for l in open(listed_file) if l.strip() and not l.startswith("#")}
outcome, retried = {}, {}
for path in results:
    for line in open(path):
        entry, result, *rest = line.rstrip("\n").split("\t")
        outcome[entry] = result
        first = rest[2] if len(rest) > 2 else ""
        if first and result == "deployed":
            retried[entry] = first
deployed = {e for e, r in outcome.items() if r == "deployed"}
dropped = sorted(e for e in listed if e in outcome and e not in deployed)
missing = sorted(e for e in listed if e not in outcome)
new = sorted(deployed - listed)
rate = 100 * len(deployed) / len(outcome) if outcome else 0
print(f"  {len(deployed)} of {len(outcome)} entries deployed with no edits: {rate:.1f}% (the target for general availability is {target}%)")
for e in dropped: print(f"  DROPPED: {e} deployed last time and did not now")
for e in missing: print(f"  GONE: {e} is listed in deployed.txt and is no longer in the corpus: take it out")
for e in new: print(f"  NEW: {e} deployed and is not listed: add it to deployed.txt")
for e, why in sorted(retried.items()): print(f"  SECOND TRY: {e} deployed only when deployed again; the first time: {why}")
sys.exit(1 if dropped or missing else 0)
PY
}

if [ "${1:-}" = --judge ]; then
  shift
  mkdir -p "$LOG"
  judge "$@" || fail "an entry that deployed last time did not deploy now, or left the corpus"
  holds "Then every entry that deployed last time deploys again"
  holds "And the pass rate is reported against the target of 90 in 100"
  exit 0
fi
PART=0 PARTS=1
if [ "${1:-}" = --part ]; then
  [[ "${2:-}" =~ ^([0-9]+)/([0-9]+)$ ]] && [ "${BASH_REMATCH[1]}" -lt "${BASH_REMATCH[2]}" ] || {
    echo "--part takes k/n with k under n, such as 0/10" >&2
    exit 2
  }
  PART=${BASH_REMATCH[1]} PARTS=${BASH_REMATCH[2]}
fi
for port in $CP $ROUTER; do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another conformance run going?" >&2; exit 1; fi
done
umask 077
mkdir -p "$LOG" && rm -f "$LOG"/* "$U/results.tsv"
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
wait_for() { # <what> <seconds> <command...>: until the command succeeds
  local what=$1 seconds=$2; shift 2
  for _ in $(seq 1 $((seconds * 5))); do "$@" > /dev/null 2>&1 && return 0; sleep 0.2; done
  fail "$what, not within $seconds s"
}
gone() { [ ! -e "/proc/$1" ] || [ "$(cut -d' ' -f3 "/proc/$1/stat" 2>/dev/null)" = Z ]; }
stop() { # <pid>...: asked to stop, then waited for (a zombie counts as gone), and killed after 30 s
  local pid
  for pid in "$@"; do kill "$pid" 2> /dev/null || true; done
  for pid in "$@"; do
    for _ in $(seq 1 300); do gone "$pid" && break; sleep 0.1; done
    gone "$pid" || kill -KILL "$pid" 2> /dev/null || true
  done
}

# shellcheck source=tools/lib/prebuilt-bins.sh
. "$ROOT/tools/lib/prebuilt-bins.sh"
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
# shellcheck source=tools/lib/ask-deployed.sh
. "$ROOT/tools/lib/ask-deployed.sh"
B=$(weft_release_bins weft-control-plane weft-agent weft-router weft)

# The run's own folder, short enough for the agent's sockets, which apps in containers (another user) can reach.
R=$(mktemp -d /tmp/weft-conformance.XXXXXX) && chmod 0755 "$R"
D=$R/data
mkdir -p "$D" "$R/git/corpus" "$R/src" && chmod 0755 "$D"
PIDS=()
cleanup() {
  local status=$?
  set +e
  stop "${PIDS[@]}"
  if [ -d "$D/containers/state" ]; then
    for id in $(runc --root "$D/containers/state" list -q 2> /dev/null); do
      runc --root "$D/containers/state" delete --force "$id" 2> /dev/null || true
    done
  fi
  # shellcheck disable=SC2046
  while read -r pid cwd; do
    case "$cwd" in "$D"/*) kill "$pid" 2> /dev/null || true ;; esac
  done < <(weft_e2e_folders $(pgrep -u "$(id -u)" . 2> /dev/null) || true)
  if [ "$status" = 0 ]; then rm -rf "$R"; else echo "the run's folder is kept for reading: $R" >&2; fi
}
trap cleanup EXIT
for secret in token agent-token secret-key; do openssl rand -hex 32 > "$R/$secret"; done

weft() { WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$CP "$B/weft" "$@"; }
agent_online() { weft --json servers list | python3 -c 'import json,sys; sys.exit(0 if any(s["id"] == "srv_conformance" and s["status"] == "online" for s in json.load(sys.stdin)) else 1)'; }
(export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key")
  export WEFT_LISTEN=127.0.0.1:$CP
  exec "$B/weft-control-plane") >> "$LOG/control-plane.log" 2>&1 &
PIDS+=($!)
wait_for "the control plane answering on :$CP" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$CP/healthz"
(umask 022 && cd "$D" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
  exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP WEFT_SERVER_ID=srv_conformance \
    WEFT_DATA_DIR="$D" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB=${CONFORMANCE_MEMORY_MB:-65536} \
    WEFT_ROUTER_URL=http://127.0.0.1:$ROUTER "$B/weft-agent") >> "$LOG/agent.log" 2>&1 &
AGENT=$!
PIDS+=($AGENT)
(umask 022 && cd "$D" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_DATA_DIR="$D" \
  WEFT_ROUTER_LISTEN=127.0.0.1:$ROUTER "$B/weft-router") >> "$LOG/router.log" 2>&1 &
PIDS+=($!)
# $AGENT is its subshell until that execs the agent, which it may not have done yet.
is_agent() { [ "$(ps -o comm= -p "$1")" = weft-agent ]; }
wait_for "the agent's pid to be the agent's" 10 is_agent "$AGENT"
wait_for "the router answering on :$ROUTER" 30 curl -s --noproxy '*' -o /dev/null "http://127.0.0.1:$ROUTER/"
wait_for "the agent calling in" 60 agent_online
holds "Given Weft built as a release and running"

# The corpus: each source fetched at its commit, and every folder below its path holding a vercel.json.
# An entry's repository is the folder its example is cloned from: the nearest workspace around it (a folder holding
# pnpm-workspace.yaml, nx.json, lerna.json or a package.json with workspaces), as the examples' own Deploy
# buttons clone a monorepo and set its app as the root directory, or else the entry's folder alone. Never the source's
# top: a repository of many examples is not one app's.
workspace_of() { # <source> <folder>: the folder the entry's repository holds
  local at=$2
  while [ "$at" != . ]; do
    for marker in pnpm-workspace.yaml nx.json lerna.json; do
      git -C "$1" cat-file -e "FETCH_HEAD:$at/$marker" 2> /dev/null && echo "$at" && return
    done
    git -C "$1" show "FETCH_HEAD:$at/package.json" 2> /dev/null | grep -q '"workspaces"' && echo "$at" && return
    at=$(dirname "$at")
  done
  echo "$2"
}
n=0
: > "$R/entries.tsv"
while IFS=$'\t' read -r url commit below; do
  case "$url" in '' | '#'*) continue ;; esac
  n=$((n + 1))
  src=$R/src/$n
  git init -q "$src"
  git -C "$src" fetch -q --depth 1 "$url" "$commit" || fail "$url could not be fetched at $commit"
  pinned=$(git -C "$src" rev-parse FETCH_HEAD)
  [ "$commit" = "$pinned" ] || say "  $url is not pinned: $commit is $pinned now; pin it in $(basename "$SOURCES")"
  name=${url#https://}
  git -C "$src" ls-tree -r --name-only FETCH_HEAD -- "$below" | grep -E '(^|/)vercel\.json$' |
    grep -vE '(^|/)node_modules/' | while read -r file; do
    folder=$(dirname "$file")
    printf '%s\t%s\t%s\t%s\n' "$name#$folder" "$src" "$(workspace_of "$src" "$folder")" "$folder"
  done >> "$R/entries.tsv"
done < "$SOURCES"
sort -o "$R/entries.tsv" "$R/entries.tsv"
TOTAL=$(wc -l < "$R/entries.tsv")
[ "$TOTAL" -gt 0 ] || fail "the corpus is empty: $(basename "$SOURCES") names no repository with a vercel.json"
awk -v part="$PART" -v parts="$PARTS" '(NR - 1) % parts == part' "$R/entries.tsv" > "$R/mine.tsv"
say "  the corpus holds $TOTAL entries; this run deploys $(wc -l < "$R/mine.tsv") of them (part $PART of $PARTS)"

# Each entry as a repository of its own: the folder its repository holds, at the source's commit.
i=0
while IFS=$'\t' read -r entry src top folder; do
  i=$((i + 1))
  bare=$R/git/corpus/c$i.git
  git init -q --bare "$bare"
  # At the repository's top, as a Deploy button's clone has it.
  if [ "$top" = . ]; then tree=$(git -C "$src" rev-parse 'FETCH_HEAD^{tree}'); else
    tree=$(git -C "$src" rev-parse "FETCH_HEAD:$top")
  fi
  made=$(git -C "$src" -c user.name=conformance -c user.email=conformance@example.com commit-tree "$tree" -m "$entry")
  # A shallow fetch has no history to negotiate with: a push that tries to says so on every entry.
  git -C "$src" -c push.negotiate=false push -q "$bare" "$made:refs/heads/main"
done < "$R/mine.tsv"
holds "And the corpus: every folder holding a vercel.json in the repositories it names, at the commits they pin"

# Each entry: a project at its folder, deployed as production, then asked for its root through the router.
status_of() { # <project>: the newest deployment's id and status, `going_live` while it is ready and production is still to move to it
  weft --json deployments list "$1" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(*((d[0]["id"], "going_live" if d[0].get("going_live") else d[0]["status"]) if d else ("-", "none")))'
}
last_line() { # <project> <deployment>: why its deployment failed, or else the build's last line, on one line and short
  # The build's last thousand lines are kept whole in the log folder (the run's artifact), as <project>.build.log.
  weft --json deployments logs "$1" "$2" --lines 1000 > "$R/said.json" 2> /dev/null || : > "$R/said.json"
  weft --json deployments list "$1" > "$R/listed.json" 2> /dev/null || : > "$R/listed.json"
  python3 - "$2" "$R/said.json" "$R/listed.json" "$LOG/$1.build.log" << 'PY'
import json, sys
def load(path):
    try:
        with open(path) as file:
            return json.load(file)
    except ValueError:
        return None
deployment, said, listed = sys.argv[1], load(sys.argv[2]), load(sys.argv[3]) or []
lines = [line.get("text", "").strip() for line in (said or {}).get("lines", [])]
with open(sys.argv[4], "w") as kept:
    kept.writelines(line.get("text", "").rstrip() + "\n" for line in (said or {}).get("lines", []))
lines = [line for line in lines if line]
why = next((d.get("error") for d in listed if d.get("id") == deployment), None)
fallback = "the build printed nothing" if said is not None else "its log could not be read"
# The reason the deployment carries says what ended it, which a build that passed does not print (an app that never
# answered); the build's last line stands in for a deployment that carries none.
print((why or (lines[-1] if lines else fallback)).replace("\t", " ").replace("\n", " ")[:200])
PY
}
explain() { # <source> <folder>: after last_line, the build's last lines and the entry's vercel.json, for the job's log alone
  git -C "$1" show "FETCH_HEAD:$2/vercel.json" > "$R/config.json" 2> /dev/null || : > "$R/config.json"
  python3 - "$R/said.json" "$R/config.json" << 'PY'
import json, re, sys
def load(path):
    try:
        with open(path) as file:
            return json.load(file)
    except (OSError, ValueError):
        return None
lines = [line.get("text", "").rstrip() for line in (load(sys.argv[1]) or {}).get("lines", [])]
# A stack trace's frames are folded to its first two, so the error a build ends on, printed above its frames, is
# among the lines shown rather than pushed out by them.
frame = re.compile(r"^\s*(\S+:\s+)?at\s")
shown, run = [], 0
for line in [line for line in lines if line.strip()]:
    run = run + 1 if frame.match(line) else 0
    if run <= 2:
        shown.append(line)
    elif run == 3:
        shown.append("        ... more frames")
for line in shown[-25:]:
    print("    | " + line[:200])
config = load(sys.argv[2])
if config is not None:
    print("    vercel.json: " + json.dumps(config, separators=(",", ":"))[:600])
PY
}
look() { # <project> <deployment> <source> <folder>: for an entry that failed or answered 4xx, what it holds and was told
  # A status under 500 counts as deployed (an app may answer 404 at its root, as one with a basePath does), so the job's
  # log says what each such entry is, to tell an app's own 404 from one with nothing to serve.
  weft --json deployments list "$1" > "$R/listed.json" 2> /dev/null || : > "$R/listed.json"
  git -C "$3" ls-tree --name-only FETCH_HEAD "$4/" > "$R/files.txt" 2> /dev/null || : > "$R/files.txt"
  git -C "$3" show "FETCH_HEAD:$4/package.json" > "$R/package.json" 2> /dev/null || : > "$R/package.json"
  git -C "$3" show "FETCH_HEAD:$4/vercel.json" > "$R/config.json" 2> /dev/null || : > "$R/config.json"
  python3 - "$2" "$R/listed.json" "$R/files.txt" "$R/package.json" "$R/answer" "$4" "$R/config.json" << 'PY'
import json, re, sys
def load(path):
    try:
        with open(path) as file:
            return json.load(file)
    except (OSError, ValueError):
        return None
deployment, listed, files, package, answer, folder, config = sys.argv[1:]
found = next((d for d in load(listed) or [] if d.get("id") == deployment), {})
for warning in found.get("warnings", []):
    print("    warned: " + warning[:200])
# What Weft found to run, beside what the entry asked for: an answer of 4xx from a deployment that runs nothing at its
# root reads apart from an app's own 404 by these two.
if found.get("running"):
    print("    runs: " + json.dumps(found["running"], separators=(",", ":"))[:600])
config = load(config)
# A failed build's vercel.json is printed with its log already (explain).
if config is not None and found.get("status") == "ready":
    print("    vercel.json: " + json.dumps(config, separators=(",", ":"))[:600])
names = [line.strip()[len(folder) + 1:] for line in open(files) if line.strip()]
print("    files: " + " ".join(names)[:400])
package = load(package) or {}
if package:
    print("    scripts: " + json.dumps(package.get("scripts", {}), separators=(",", ":"))[:400])
    wanted = {**package.get("dependencies", {}), **package.get("devDependencies", {})}
    print("    engines: " + json.dumps(package.get("engines", {})) + "; uses: " + " ".join(sorted(wanted))[:300])
try:
    text = open(answer, errors="replace").read()
except OSError:
    text = ""
if text:
    print("    answered: " + re.sub(r"\s+", " ", re.sub(r"<[^>]*>", " ", text)).strip()[:200])
PY
}
deploy_entry() { # <project>: deployed, and its outcome in outcome, code, why, status and id
  weft deploy "$1" > /dev/null
  : > "$R/answer"
  outcome="not deployed" code=- why="" status=none id=-
  for _ in $(seq 1 $((MINUTES * 12))); do
    read -r id status <<< "$(status_of "$1")"
    case "$status" in ready | failed | skipped) break ;; esac
    sleep 5
  done
  case "$status" in
    ready)
      host=$(weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py")
      if code=$(weft_ask_deployed "http://127.0.0.1:$ROUTER" "$host" "$R/answer"); then
        outcome=deployed
      else
        why="ready, and the router answered $code"
      fi ;;
    going_live) why="ready, and still to go live after $MINUTES minutes" ;;
    failed) why=$(last_line "$1" "$id") ;;
    skipped) why="its own vercel.json turned the deploy away" ;;
    *) why="not built within $MINUTES minutes" ;;
  esac
}
i=0
while IFS=$'\t' read -r entry src top folder; do
  i=$((i + 1))
  name=c$i
  root=()
  [ "$folder" = "$top" ] || root=(--root-directory "${folder#"$top"/}")
  weft projects create "$name" --repo "corpus/$name" "${root[@]}" --production-branch main > /dev/null
  weft projects update "$name" --freeze-production 1 > /dev/null
  deploy_entry "$name"
  first=""
  # An entry that deployed last time and not now is deployed once more, as a person would deploy again, before it
  # counts as dropped: an app whose own build fails now and then (one whose prerender once read its own cache file
  # empty) would otherwise stop a release at random. Each second try is named when the run is judged.
  if [ "$outcome" != deployed ] && grep -qxF "$entry" "$DEPLOYED"; then
    first=$why
    [ "$status" != failed ] || explain "$src" "$folder"
    say "  $entry did not deploy ($first): deploying it once more"
    deploy_entry "$name"
  fi
  printf '%s\t%s\t%s\t%s\t%s\n' "$entry" "$outcome" "$code" "$why" "$first" | tee -a "$U/results.tsv" | cut -c1-240
  [ "$status" != failed ] || { explain "$src" "$folder" && echo "    its build's whole log: log/$name.build.log"; }
  case "$status:$code" in failed:* | ready:4??) look "$name" "$id" "$src" "$folder" ;; esac
done < "$R/mine.tsv"
holds "When each entry of the corpus is deployed with no edits, as production"
if [ "$PARTS" = 1 ]; then
  judge "$U/results.tsv" || fail "an entry that deployed last time did not deploy now, or left the corpus"
  holds "Then every entry that deployed last time deploys again"
  holds "And the pass rate is reported against the target of 90 in 100"
fi
