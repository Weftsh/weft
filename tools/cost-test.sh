#!/bin/bash
# The control plane's cost for each server connected to it (PRD, "Success metrics": under $0.25 a month; decision
# 0162), run by the heavy suites' workflow and by hand. It carries out specs/features/cost.feature, saying each step as
# it holds.
#
#   tools/cost-test.sh
#
# This tree is built as a release and run as the hosted control plane runs it, on Postgres (a throwaway server), with
# $COST_SERVERS servers connected (40), each an agent and a router as a server runs them, each serving an app of its own
# that prints a line for every request. Once every app answers, a visitor asks each app once a second; after
# $COST_SETTLE_SECONDS (90) to settle, for $COST_MINUTES minutes (10), it measures what the control plane and Postgres
# used: processor time (from /proc: the control plane's own, and the postmaster's with every child's, ended ones
# included), the control plane's peak resident memory, Postgres's proportional share of memory (PSS) at the end, and the
# database's size. Every server sends its minutes and its log lines on each turn, as a busy server does; an idle one
# sends less.
#
# It prices them as if the control plane ran alone on a DigitalOcean Basic droplet ($24 a month for 2 vCPUs and 4 GB)
# and Postgres on a high-availability pair of DigitalOcean's managed Postgres ($60 a month for 1 vCPU and 2 GiB with its
# standby, storage $0.21 a GiB a month): each machine charged in full for the share of its processors used plus, again
# in full, for the share of its memory used, which is pessimistic; and the memory both hold whatever the number of
# servers is shared among only these, where at more servers each pays less of it. What it measured goes to
# target/cost-test/results.json.
#
# Its ports (control plane :4785, routers from :8401, Postgres :13485) and folders are its own. Builds go to
# target/release (or CARGO_TARGET_DIR); logs to target/cost-test/log. Needs Postgres (initdb, pg_ctl, psql), git,
# python3, openssl, curl and ss.
set -eEuo pipefail
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=${WEFT_COST_DIR:-$ROOT/target/cost-test}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
CP=4785 ROUTERS=8400 PGPORT=13485
SERVERS=${COST_SERVERS:-40} MINUTES=${COST_MINUTES:-10} SETTLE=${COST_SETTLE_SECONDS:-90}
LOG=$U/log
for port in $CP $PGPORT $(seq $((ROUTERS + 1)) $((ROUTERS + SERVERS))); do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another cost test running?" >&2; exit 1; fi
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
B=$(weft_release_bins weft-control-plane weft-agent weft-router weft)

# The run's own folder, short enough for each agent's sockets, which apps in containers (another user) can reach.
R=$(mktemp -d /tmp/weft-cost.XXXXXX) && chmod 0755 "$R"
PIDS=()
cleanup() {
  local status=$?
  set +e
  stop "${PIDS[@]}"
  for state in "$R"/s*/containers/state; do
    [ -d "$state" ] || continue
    for id in $(runc --root "$state" list -q 2> /dev/null); do runc --root "$state" delete --force "$id" 2> /dev/null; done
  done
  # shellcheck disable=SC2046
  while read -r pid cwd; do
    case "$cwd" in "$R"/s*) kill "$pid" 2> /dev/null || true ;; esac
  done < <(weft_e2e_folders $(pgrep -u "$(id -u)" . 2> /dev/null) || true)
  if [ -d "$R/pg/data" ]; then as_pg "$PGBIN/pg_ctl" -D "$R/pg/data" -m fast -w -s stop 2> /dev/null || true; fi
  cp "$R/pg/log" "$LOG/postgres.log" 2> /dev/null || true
  if [ "$status" = 0 ]; then rm -rf "$R"; else echo "the run's folder is kept for reading: $R" >&2; fi
}
trap cleanup EXIT

# Postgres, thrown away with the run; as the postgres user when this runs as root (CLAUDE.md, Known fixes).
PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}
[ -x "${PGBIN:-}/initdb" ] || PGBIN=$(dirname "$(command -v initdb)")
as_pg() { if [ "$(id -u)" = 0 ]; then runuser -u postgres -- "$@"; else "$@"; fi; }
mkdir -p "$R/pg" && { [ "$(id -u)" != 0 ] || chown postgres "$R/pg"; }
as_pg "$PGBIN/initdb" -D "$R/pg/data" -U weft --auth=trust -E UTF8 --no-instructions > /dev/null
# pg_stat_statements, where the system has it, says what the database spent its time on.
STATEMENTS=()
[ ! -f "$PGBIN/../lib/pg_stat_statements.so" ] || STATEMENTS=(-c shared_preload_libraries=pg_stat_statements)
as_pg "$PGBIN/pg_ctl" -D "$R/pg/data" -l "$R/pg/log" -w -s start \
  -o "-p $PGPORT -k $R/pg -c listen_addresses=127.0.0.1 ${STATEMENTS[*]}"
PG=$(head -n1 "$R/pg/data/postmaster.pid")
psql() { "$PGBIN/psql" -h 127.0.0.1 -p $PGPORT -U weft -d postgres -Atq "$@"; }
[ ${#STATEMENTS[@]} = 0 ] || psql -c 'CREATE EXTENSION pg_stat_statements'
for secret in token agent-token secret-key; do openssl rand -hex 32 > "$R/$secret"; done

# The repository every app is built from: a server that answers with its name and prints a line for each request.
mkdir -p "$R/git/acme" "$R/work/app"
echo 'web: python3 server.py' > "$R/work/app/Procfile"
cat > "$R/work/app/server.py" << 'PY'
import http.server, os, sys
class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = (os.environ.get("VERCEL_PROJECT_PRODUCTION_URL", "app") + "\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, format, *args):
        print("%s %s" % (self.command, format % args), flush=True)
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Answer).serve_forever()
PY
git -C "$R/work/app" init -q -b main && git -C "$R/work/app" add -A
git -C "$R/work/app" -c user.name=cost -c user.email=cost@example.com commit -qm v1
git clone -q --bare "$R/work/app" "$R/git/acme/app.git"

weft() { WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$CP "$B/weft" "$@"; }
ready() { [ "$(weft --json deployments list "$1" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[0]["status"] if d else "none")')" = ready ]; }
online() { [ "$(weft --json servers list | python3 -c 'import json,sys; print(sum(s["id"].startswith("srv_cost_") and s["status"] == "online" for s in json.load(sys.stdin)))')" = "$SERVERS" ]; }

(export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key")
  exec env WEFT_DATABASE_URL=postgres://weft@127.0.0.1:$PGPORT/postgres WEFT_LISTEN=127.0.0.1:$CP \
    "$B/weft-control-plane") >> "$LOG/control-plane.log" 2>&1 &
CONTROL=$!
PIDS+=($CONTROL)
wait_for "the control plane answering on :$CP" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$CP/healthz"
holds "Given Weft built as a release and running on Postgres"
for i in $(seq 1 "$SERVERS"); do
  D=$R/s$i
  mkdir -p "$D" && chmod 0755 "$D"
  (umask 022 && cd "$D" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
    exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP WEFT_SERVER_ID=srv_cost_$i \
      WEFT_DATA_DIR="$D" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB=1024 \
      WEFT_ROUTER_URL=http://127.0.0.1:$((ROUTERS + i)) "$B/weft-agent") >> "$LOG/agent-$i.log" 2>&1 &
  PIDS+=($!)
  (umask 022 && cd "$D" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_DATA_DIR="$D" \
    WEFT_ROUTER_LISTEN=127.0.0.1:$((ROUTERS + i)) "$B/weft-router") >> "$LOG/router-$i.log" 2>&1 &
  PIDS+=($!)
done
wait_for "all $SERVERS servers calling in" 120 online
for i in $(seq 1 "$SERVERS"); do weft projects create "app$i" --repo acme/app > /dev/null && weft deploy "app$i" > /dev/null; done
for i in $(seq 1 "$SERVERS"); do wait_for "app$i built and ready" 600 ready "app$i"; done
# Each app's name and the router of the server it was placed on, from each server's routing table, which has the app a
# moment after its deployment reads ready (specs/tla/GoingLive.tla).
python3 - "$R" "$SERVERS" "$ROUTERS" > "$R/apps.txt" << 'PY' || fail "the apps were not spread one to a server"
import json, sys, time
r, servers, routers = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
def routes_of(i):
    try:
        return json.load(open(f"{r}/s{i}/routes.json"))["routes"]
    except FileNotFoundError:
        return []
by = time.monotonic() + 60
while True:
    tables = [routes_of(i) for i in range(1, servers + 1)]
    if all(any(route["environment"] == "production" for route in routes) for routes in tables) or time.monotonic() >= by:
        break
    time.sleep(0.5)
placed = {}
for i, routes in enumerate(tables, 1):
    hosts = {route["host"] for route in routes if route["environment"] == "production"}
    if len(hosts) != 1 or len({route["project"] for route in routes}) != 1:
        sys.exit(f"server {i} serves {sorted(route['host'] for route in routes)}")
    placed[hosts.pop()] = routers + i
for host, port in sorted(placed.items()):
    print(port, host)
sys.exit(0 if len(placed) == servers else f"{len(placed)} apps placed")
PY
answers() { curl -sf --noproxy '*' --max-time 5 -H "Host: $2" "http://127.0.0.1:$1/" > /dev/null; }
while read -r port host; do wait_for "$host answering through its router" 60 answers "$port" "$host"; done < "$R/apps.txt"
holds "And forty servers connected, each an agent and a router serving an app of its own"

# The visitor: each app asked once a second until told to stop, what it was answered counted by app ("200" only where
# the answer names the app asked for, which answers with its own production name).
cat > "$R/visit.py" << 'PY'
import http.client, json, os, sys, threading, time
apps, done, out = sys.argv[1], sys.argv[2], sys.argv[3]
counts, lock = {}, threading.Lock()
def visit(port, host):
    tick = time.monotonic()
    while not os.path.exists(done):
        try:
            conn = http.client.HTTPConnection("127.0.0.1", int(port), timeout=5)
            conn.request("GET", "/", headers={"Host": host})
            answer = conn.getresponse()
            body = answer.read().decode(errors="replace").strip()
            status = answer.status if answer.status != 200 or body == host else "another app"
            conn.close()
        except OSError:
            status = 0
        with lock:
            counts.setdefault(host, {}).setdefault(str(status), 0)
            counts[host][str(status)] += 1
        tick += 1
        time.sleep(max(0.0, tick - time.monotonic()))
threads = [threading.Thread(target=visit, args=line.split()) for line in open(apps) if line.strip()]
for thread in threads:
    thread.start()
for thread in threads:
    thread.join()
json.dump(counts, open(out, "w"), indent=1)
PY
python3 "$R/visit.py" "$R/apps.txt" "$R/visits.done" "$U/visits.json" >> "$LOG/visitor.log" 2>&1 &
VISITOR=$!
PIDS+=($VISITOR)
sleep "$SETTLE"
# What the control plane and Postgres had used so far: processor ticks (the postmaster's ended children included),
# and the database's size and transactions.
ticks() {
  local total=0 child
  total=$(awk '{print $14 + $15}' "/proc/$CONTROL/stat")
  echo "control $total"
  total=$(awk '{print $14 + $15 + $16 + $17}' "/proc/$PG/stat")
  for child in $(pgrep -P "$PG"); do total=$((total + $(awk '{print $14 + $15}' "/proc/$child/stat" 2> /dev/null || echo 0))); done
  echo "postgres $total"
  echo "database $(psql -c 'SELECT pg_database_size(current_database()) || chr(32) || xact_commit FROM pg_stat_database WHERE datname = current_database()')"
  echo "at $(date +%s.%N)"
}
[ ${#STATEMENTS[@]} = 0 ] || psql -c 'SELECT pg_stat_statements_reset()' > /dev/null
ticks > "$R/before.txt"
sleep $((MINUTES * 60))
ticks > "$R/after.txt"
# The statements the window's time went to, most first, for the results.
[ ${#STATEMENTS[@]} = 0 ] || psql -F $'\t' -c "SELECT calls, round(total_exec_time::numeric, 1), \
  regexp_replace(query, '\s+', ' ', 'g') FROM pg_stat_statements ORDER BY total_exec_time DESC LIMIT 25" \
  > "$U/statements.tsv"
pss=0
for pid in "$PG" $(pgrep -P "$PG"); do
  pss=$((pss + $(awk '/^Pss:/ {print $2}' "/proc/$pid/smaps_rollup" 2> /dev/null || echo 0)))
done
peak=$(awk '/^VmHWM:/ {print $2}' "/proc/$CONTROL/status")
touch "$R/visits.done" && wait "$VISITOR"
holds "When each app is asked once a second for ten minutes, once they have settled"

python3 - "$R" "$U" "$SERVERS" "$(getconf CLK_TCK)" "$pss" "$peak" << 'PY' || fail "the control plane costs more than its target"
import json, sys
r, u, servers, hz, pss_kb, peak_kb = sys.argv[1], sys.argv[2], *map(int, sys.argv[3:])
def read(name):
    said = dict(line.split(" ", 1) for line in open(f"{r}/{name}.txt").read().splitlines())
    size, commits = map(int, said["database"].split())
    return int(said["control"]), int(said["postgres"]), size, commits, float(said["at"])
c0, p0, _, x0, t0 = read("before")
c1, p1, size, x1, t1 = read("after")
window, month, gb = t1 - t0, 30.44 * 86400, 1024 ** 3
control_cores, postgres_cores = (c1 - c0) / hz / window, (p1 - p0) / hz / window
control_gb, postgres_gb = peak_kb * 1024 / gb, pss_kb * 1024 / gb
# DigitalOcean (decision 0162): a Basic droplet, 2 vCPUs and 4 GB, $24 a month, for the control plane; a high-availability
# pair of managed Postgres, 1 vCPU and 2 GiB, $60 a month, its storage $0.21 a GiB.
control = 24 * (control_cores / 2 + control_gb / 4)
postgres = 60 * (postgres_cores / 1 + postgres_gb / 2) + 0.21 * size / gb
each = (control + postgres) / servers
results = {
    "servers": servers, "window_s": round(window, 1),
    "control_plane": {"cores": round(control_cores, 5), "cpu_s_per_server_month": round(control_cores * month / servers),
                      "peak_mb": round(peak_kb / 1024, 1), "usd_month": round(control, 3)},
    "postgres": {"cores": round(postgres_cores, 5), "cpu_s_per_server_month": round(postgres_cores * month / servers),
                 "pss_mb": round(pss_kb / 1024, 1), "database_mb": round(size / 1024 ** 2, 1),
                 "transactions_per_server_minute": round((x1 - x0) / servers / (window / 60), 1),
                 "usd_month": round(postgres, 3)},
    "usd_per_server_month": round(each, 4), "target_usd": 0.25,
}
json.dump(results, open(f"{u}/results.json", "w"), indent=2)
print(f"  control plane: {control_cores * 100:.2f}% of a core, peak {peak_kb / 1024:.0f} MB, ${control:.2f} a month")
print(f"  Postgres: {postgres_cores * 100:.2f}% of a core, {pss_kb / 1024:.0f} MB, {size / 1024 ** 2:.0f} MB stored, "
      f"{results['postgres']['transactions_per_server_minute']} transactions a minute for each server, ${postgres:.2f} a month")
print(f"  for each of {servers} servers: ${each:.4f} a month, against $0.25")
sys.exit(0 if each < 0.25 else 1)
PY
holds 'Then the control plane and its database cost under $0.25 a month for each server, priced on DigitalOcean'
python3 - "$U/visits.json" << 'PY' || fail "not every visit was answered"
import json, sys
counts = json.load(open(sys.argv[1]))
asked = sum(n for host in counts.values() for n in host.values())
missed = {host: said for host, said in counts.items() if set(said) != {"200"}}
print(f"  {asked} visits to {len(counts)} apps" + (f"; not answered 200: {missed}" if missed else ", every one answered"))
sys.exit(1 if missed else 0)
PY
holds "And every visit was answered by its app"
say "cost test passed: results in $U/results.json"
