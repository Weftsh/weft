#!/bin/bash
# The load suite (PRD, "Success metrics" and "Testing strategy": load and benches; decision 0118), run by the heavy
# suites' workflow and by hand. It carries out specs/features/targets.feature, saying each step as it holds.
#
#   tools/load-test.sh
#
# This tree is built as a release, optimised as servers run it, and run as a server runs it: a control plane with its
# data in memory, an agent and a router. Its CLI deploys a static site, an app (a Python server that keeps its
# connections alive) and $LOAD_APPS more apps beside it. Then, timed with weft-load (crates/load):
#   - the router's overhead: the app asked at its own address and through the router by its name, $LOAD_REQUESTS
#     requests one at a time and as many sixteen at a time, on kept-alive connections after 200 untimed; the 95th
#     percentile through the router less the 95th asked directly is under 10 ms at both, and the static site's 95th
#     percentile is under 10 ms itself;
#   - a wake storm: the app set to freeze after a minute; each time the router has it frozen, fifty visitors at once,
#     each on a connection of its own, $LOAD_ROUNDS times; every one is answered by the app, 95 in 100 within 2 s;
#   - the agent's memory: its peak resident set (VmHWM) over the whole run, its builds included, under 50 MB.
# What it measured goes to target/load-test/results.json, with every run's own numbers beside it.
#
# Its ports (control plane :4770, router :8170) and folders are its own, so the e2e stack can stay up beside it.
# Builds go to target/release (or CARGO_TARGET_DIR); logs to target/load-test/log. Needs git, python3, openssl, curl
# and ss. Apps run in runc's containers where it runs as root, as on a server, and as plain processes otherwise.
set -eEuo pipefail
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=${WEFT_LOAD_DIR:-$ROOT/target/load-test}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
CP=4770 ROUTER=8170
APPS=${LOAD_APPS:-8} ROUNDS=${LOAD_ROUNDS:-3} REQUESTS=${LOAD_REQUESTS:-2000}
OVERHEAD_MS=10 STATIC_MS=10 WAKE_MS=2000 AGENT_MB=50
LOG=$U/log
for port in $CP $ROUTER; do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another load test running?" >&2; exit 1; fi
done
umask 077
mkdir -p "$LOG" && rm -f "$LOG"/* "$U"/*.json

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
holds() { say "✓ $*"; }
fail() { say "FAILED: $*"; exit 1; }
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
B=$(weft_release_bins --also weft-load -- weft-control-plane weft-agent weft-router weft)

# The run's own folder, short enough for the agent's sockets, which apps in containers (another user) can reach.
R=$(mktemp -d /tmp/weft-load.XXXXXX) && chmod 0755 "$R"
D=$R/data
mkdir -p "$D" && chmod 0755 "$D"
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

# The repositories: a static site, and apps that answer with their name on connections they keep alive.
commit() { git -C "$1" add -A && git -C "$1" -c user.name=load -c user.email=load@example.com commit -qm "$2"; }
NAMES=(shop $(for i in $(seq 1 "$APPS"); do echo "app$i"; done))
mkdir -p "$R/git/acme" "$R/work/site/public"
echo '{ "outputDirectory": "public" }' > "$R/work/site/vercel.json"
echo '<h1>site</h1>' > "$R/work/site/public/index.html"
for name in "${NAMES[@]}"; do
  mkdir -p "$R/work/$name"
  echo 'web: python3 server.py' > "$R/work/$name/Procfile"
  cat > "$R/work/$name/server.py" << PY
import http.server, os
class Answer(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    # Headers and body are two writes: without this, Nagle holds the body for the client's delayed ACK, 40 ms.
    disable_nagle_algorithm = True
    def do_GET(self):
        body = b"$name\n"
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Answer).serve_forever()
PY
done
for app in site "${NAMES[@]}"; do
  git -C "$R/work/$app" init -q -b main && commit "$R/work/$app" v1
  git clone -q --bare "$R/work/$app" "$R/git/acme/$app.git"
done

weft() { WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$CP "$B/weft" "$@"; }
# Production free host from the control plane (`<project>-<scope>.…`, decision 0195).
host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
ready() { [ "$(weft --json deployments list "$1" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[0]["status"] if d else "none")')" = ready ]; }
answers() { # <project> <word in body>
  curl -sf --noproxy '*' --max-time 5 -H "Host: $(host_of "$1")" "http://127.0.0.1:$ROUTER/" | grep -q "$2"
}
agent_online() { weft --json servers list | python3 -c 'import json,sys; sys.exit(0 if any(s["id"] == "srv_load" and s["status"] == "online" for s in json.load(sys.stdin)) else 1)'; }
# `<project>/<revision>` of the app the router answers on <host>, and its replicas' addresses.
app_of() { python3 - "$D" "$1" << 'PY'
import json, sys
data, host = sys.argv[1:]
route = next(r for r in json.load(open(f"{data}/routes.json"))["routes"] if r["host"] == host)
key = f'{route["project"]}/{route["revision"]}'
up = json.load(open(f"{data}/upstreams.json"))["upstreams"].get(key, [])
print(key, *([up] if isinstance(up, str) else up))
PY
}
mode_of() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("apps", {}).get(sys.argv[2], {}).get("mode", "unseen"))' "$D/load.json" "$1"; }
frozen() { [ "$(mode_of "$1")" = frozen ]; }
open_again() { [ "$(mode_of "$1")" = open ]; }
storm_said() { # <wake-N.json>: one line for the round
  python3 - "$1" << 'PY'
import json, sys
r = json.load(open(sys.argv[1]))
print(f"{r['expected']} of {r['requests']} answered by the app, p50 {r['p50_ms']} ms, p95 {r['p95_ms']} ms, slowest {r['max_ms']} ms")
PY
}

(export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key")
  export WEFT_LISTEN=127.0.0.1:$CP
  exec "$B/weft-control-plane") >> "$LOG/control-plane.log" 2>&1 &
PIDS+=($!)
wait_for "the control plane answering on :$CP" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$CP/healthz"
(umask 022 && cd "$D" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
  exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP WEFT_SERVER_ID=srv_load \
    WEFT_DATA_DIR="$D" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB=$(((${#NAMES[@]} + 2) * 512)) \
    WEFT_ROUTER_URL=http://127.0.0.1:$ROUTER "$B/weft-agent") >> "$LOG/agent.log" 2>&1 &
AGENT=$!
PIDS+=($AGENT)
(umask 022 && cd "$D" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_DATA_DIR="$D" \
  WEFT_ROUTER_LISTEN=127.0.0.1:$ROUTER "$B/weft-router") >> "$LOG/router.log" 2>&1 &
ROUTER_PID=$!
PIDS+=($ROUTER_PID)
# $AGENT is its subshell until that execs the agent, which it may not have done yet.
is_agent() { [ "$(ps -o comm= -p "$1")" = weft-agent ]; }
wait_for "the agent's pid to be the agent's" 10 is_agent "$AGENT"
wait_for "the router answering on :$ROUTER" 30 curl -s --noproxy '*' -o /dev/null "http://127.0.0.1:$ROUTER/"
wait_for "the agent calling in" 60 agent_online
for app in site "${NAMES[@]}"; do weft projects create "$app" --repo "acme/$app" > /dev/null && weft deploy "$app" > /dev/null; done
for app in site "${NAMES[@]}"; do wait_for "$app built and ready" 300 ready "$app"; done
for app in site "${NAMES[@]}"; do wait_for "$app answering" 60 answers "$app" "$app"; done
SHOP_HOST=$(host_of shop) SITE_HOST=$(host_of site)
holds "Given Weft built as a release and running, with a static site and several apps deployed"

read -r SHOP DIRECT _ <<< "$(app_of "$SHOP_HOST")"
[ -n "${DIRECT:-}" ] || fail "the shop has no replica to ask directly"
time_it() { # <name> <url> <host or -> <concurrency> <expected text>
  local host=()
  [ "$3" = - ] || host=(--host "$3")
  "$B/weft-load" latency "$2" "${host[@]}" --expect "$5" --requests "$REQUESTS" --concurrency "$4" --warmup 200 > "$U/$1.json"
  python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); sys.exit(0 if r["expected"] == r["requests"] else 1)' \
    "$U/$1.json" || fail "$1: not every request was answered as expected ($(cat "$U/$1.json"))"
}
for c in 1 16; do
  time_it "direct-$c" "http://$DIRECT/" - $c shop
  time_it "routed-$c" "http://127.0.0.1:$ROUTER/" "$SHOP_HOST" $c shop
done
holds "When an app is asked directly and through the router, one request at a time and sixteen at a time"
time_it static-1 "http://127.0.0.1:$ROUTER/" "$SITE_HOST" 1 site
python3 - "$U" $OVERHEAD_MS << 'PY' || fail "the router's overhead is over its target"
import json, sys
u, target = sys.argv[1], float(sys.argv[2])
worst = 0
for c in (1, 16):
    d, r = (json.load(open(f"{u}/{k}-{c}.json")) for k in ("direct", "routed"))
    over = r["p95_ms"] - d["p95_ms"]
    worst = max(worst, over)
    print(f"  {c:>2} at a time: direct p50 {d['p50_ms']} ms p95 {d['p95_ms']} ms; routed p50 {r['p50_ms']} ms p95 {r['p95_ms']} ms; overhead at p95 {over:.3f} ms")
sys.exit(0 if worst < target else 1)
PY
holds "Then the router adds under 10 ms to its answers at the 95th percentile, at both"
python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); print("  static site: p50 %s ms p95 %s ms" % (r["p50_ms"], r["p95_ms"])); sys.exit(0 if r["p95_ms"] < float(sys.argv[2]) else 1)' \
  "$U/static-1.json" $STATIC_MS || fail "the static site is over its target"
holds "And the static site answers in under 10 ms at the 95th percentile"

weft projects update shop --freeze-production 1 > /dev/null
for round in $(seq 1 "$ROUNDS"); do
  wait_for "the shop frozen (round $round)" 300 frozen "$SHOP"
  "$B/weft-load" storm "http://127.0.0.1:$ROUTER/" --host "$SHOP_HOST" --expect shop --requests 50 \
    --limit-ms 30000 --every > "$U/wake-$round.json"
  say "  round $round: $(storm_said "$U/wake-$round.json")"
  # load.json is written now and then: see the router's word that the app woke before waiting for it to freeze again.
  wait_for "the shop awake again (round $round)" 60 open_again "$SHOP"
done
holds "When the app freezes and fifty visitors arrive at once, three times over"
python3 - "$U" "$ROUNDS" $WAKE_MS << 'PY' || fail "the wake storm missed its target"
import json, math, sys
u, rounds, target = sys.argv[1], int(sys.argv[2]), float(sys.argv[3])
runs = [json.load(open(f"{u}/wake-{n}.json")) for n in range(1, rounds + 1)]
took = sorted(t for r in runs for t in r["took_ms"])
p95 = took[max(1, math.ceil(0.95 * len(took))) - 1]
unanswered = sum(r["requests"] - r["expected"] for r in runs)
print(f"  {len(took)} visitors to a frozen app: p95 {p95} ms, slowest {took[-1]} ms, {unanswered} not answered by it")
json.dump({"visitors": len(took), "p95_ms": p95, "unanswered": unanswered}, open(f"{u}/wake.json", "w"))
sys.exit(0 if unanswered == 0 and p95 < target else 1)
PY
holds "Then every visitor is answered by the app, 95 in 100 of them within 2 s"

peak_kb=$(awk '/^VmHWM:/ {print $2}' "/proc/$AGENT/status")
now_kb=$(awk '/^VmRSS:/ {print $2}' "/proc/$AGENT/status")
router_kb=$(awk '/^VmHWM:/ {print $2}' "/proc/$ROUTER_PID/status")
say "  agent: peak $((peak_kb / 1024)) MB, now $((now_kb / 1024)) MB, serving ${#NAMES[@]} apps and a site; router: peak $((router_kb / 1024)) MB"
python3 - "$U" "$peak_kb" "$now_kb" "$router_kb" "${#NAMES[@]}" << 'PY'
import json, sys
u, peak, now, router, apps = sys.argv[1], *map(int, sys.argv[2:])
runs = {k: json.load(open(f"{u}/{k}.json")) for k in ("direct-1", "routed-1", "direct-16", "routed-16", "static-1", "wake")}
runs["memory"] = {"agent_peak_mb": round(peak / 1024, 1), "agent_now_mb": round(now / 1024, 1),
                  "router_peak_mb": round(router / 1024, 1), "apps": apps}
json.dump(runs, open(f"{u}/results.json", "w"), indent=2)
PY
[ "$peak_kb" -lt $((AGENT_MB * 1024)) ] || fail "the agent's peak memory, $((peak_kb / 1024)) MB, is over $AGENT_MB MB"
holds "And the agent's resident memory stayed under 50 MB all through, its builds included"
say "load test passed: results in $U/results.json"
