#!/bin/bash
# The chaos suite (PRD, "Testing strategy": control plane down, S3 down, reboot, partition; decision 0121), run by the
# heavy suites' workflow and by hand. It carries out specs/features/chaos.feature, saying each step as it holds.
#
#   tools/chaos-test.sh
#
# This tree's control plane on a throwaway Postgres, its agent and router as a server runs them, and moto standing in
# for the team's bucket. The agent reaches the control plane, and both reach the bucket, through relays the test cuts
# (tools/chaos-relay.py), so each outage is one a server meets:
#   - the control plane stopped, then started again;
#   - the bucket out of reach, its connections taken and never answered, then back;
#   - the server cut off from the control plane, as a network that drops packets cuts it, then joined again, the
#     connections it had open never answered again, as the far end has forgotten them by then;
#   - the server restarting while the control plane is down: its agent, router and apps all killed at once, then its
#     router and agent started again, as systemd starts them after a reboot.
# Visitors ask for a static site and an app throughout. Until the restart, any visitor not answered by the app they
# asked for fails the test; after it, the apps must answer again from what the server kept.
#
# Its ports (control plane :4775 and its relay :4776, moto :4777 and its relay :4778, router :8175, Postgres :13475) and
# folders are its own, so the e2e stack can stay up beside it. Logs stay in target/chaos-test/log. Needs Postgres
# (initdb, pg_ctl), git, python3, openssl, curl, ss and moto's server, in a virtualenv (tools/lib/moto.sh finds it, or
# the one MOTO_SERVER names):
#   python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'
# Apps run in runc's containers where it runs as root, as on a server, and as plain processes otherwise.
set -eEuo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
C=${WEFT_CHAOS_DIR:-$ROOT/target/chaos-test}
CP=4775 CP_RELAY=4776 S3=4777 S3_RELAY=4778 ROUTER=8175 PGPORT=13475
LOG=$C/log
# shellcheck source=tools/lib/moto.sh
. "$ROOT/tools/lib/moto.sh"
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
MOTO=$(weft_moto_server) || exit 2
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
for port in $CP $CP_RELAY $S3 $S3_RELAY $ROUTER $PGPORT; do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another chaos test running?" >&2; exit 1; fi
done
umask 077
mkdir -p "$LOG" && rm -f "$LOG"/*

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
holds() { say "✓ $*"; }
fail() { say "FAILED: $*"; exit 1; }
wait_for() { # <what> <seconds> <command...>: until the command succeeds
  local what=$1 seconds=$2 started=$SECONDS; shift 2
  for _ in $(seq 1 $((seconds * 5))); do
    if "$@" > /dev/null 2>&1; then say "  $what: $((SECONDS - started)) s"; return 0; fi
    sleep 0.2
  done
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
listening() { ss -ltnH "sport = :$1" | grep -q .; }

say "building this tree"
(cd "$ROOT" && cargo build --locked -q -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
B=${CARGO_TARGET_DIR:-$ROOT/target}/debug

# The run's own folder, short enough for the agent's sockets, which apps in containers (another user) can reach.
R=$(mktemp -d /tmp/weft-chaos.XXXXXX) && chmod 0755 "$R"
D=$R/data && mkdir -p "$D" && chmod 0755 "$D"
apps_killed() { # everything of the server's apps, killed at once: containers' processes, then plain processes
  if [ -d "$D/containers/state" ]; then
    for id in $(runc --root "$D/containers/state" list -q 2> /dev/null); do
      runc --root "$D/containers/state" kill "$id" KILL 2> /dev/null || true
    done
  fi
  # shellcheck disable=SC2046
  while read -r pid cwd; do
    case "$cwd" in "$D"/*) kill -KILL "$pid" 2> /dev/null || true ;; esac
  done < <(weft_e2e_folders $(pgrep -u "$(id -u)" . 2> /dev/null) || true)
}
cleanup() {
  local status=$?
  set +e
  touch "$R/load-stop"
  stop $(for f in "$R"/*.pid; do [ -f "$f" ] && head -n1 "$f"; done)
  apps_killed
  if [ -d "$D/containers/state" ]; then
    for id in $(runc --root "$D/containers/state" list -q 2> /dev/null); do
      runc --root "$D/containers/state" delete --force "$id" 2> /dev/null || true
    done
  fi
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
as_pg "$PGBIN/initdb" -D "$R/pg/data" -U weft --auth=trust -E UTF8 --no-sync --no-instructions > /dev/null
as_pg "$PGBIN/pg_ctl" -D "$R/pg/data" -l "$R/pg/log" -w -s start \
  -o "-p $PGPORT -k $R/pg -c listen_addresses=127.0.0.1 -c fsync=off"
for secret in token agent-token secret-key; do openssl rand -hex 32 > "$R/$secret"; done

# The repositories: a static site, and an app that answers with its version, with a branch whose preview is protected.
commit() { git -C "$1" add -A && git -C "$1" -c user.name=chaos -c user.email=chaos@example.com commit -qm "$2"; }
mkdir -p "$R/git/acme" "$R/work/site/public" "$R/work/shop"
echo '{ "outputDirectory": "public" }' > "$R/work/site/vercel.json"
echo '<h1>site</h1>' > "$R/work/site/public/index.html"
echo 'web: python3 server.py' > "$R/work/shop/Procfile"
shop() { # <answer>
  cat > "$R/work/shop/server.py" << PY
import http.server, os
class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = ("$1 at " + self.path + "\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Answer).serve_forever()
PY
}
shop "shop v1"
for app in site shop; do git -C "$R/work/$app" init -q -b main && commit "$R/work/$app" v1; done
git -C "$R/work/shop" checkout -q -b feature && echo '# feature' >> "$R/work/shop/server.py" && commit "$R/work/shop" feature
git -C "$R/work/shop" checkout -q main
for app in site shop; do git clone -q --bare "$R/work/$app" "$R/git/acme/$app.git"; done
VERSION=1
shop_again() { # the app's next version, pushed: its answer, for a deploy to serve
  VERSION=$((VERSION + 1)) && shop "shop v$VERSION" && commit "$R/work/shop" "v$VERSION"
  git -C "$R/work/shop" push -q "$R/git/acme/shop.git" main
}

# Sign-in with GitHub is on (the stand-in's public client id and secret), so a preview sends a browser to sign in;
# GitHub itself is the closed port. The bucket is moto on this machine, a private address the control plane takes only
# with WEFT_STORAGE_PRIVATE_ENDPOINTS=1.
CLOSED=http://127.0.0.1:9
control_plane() {
  (export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key")
    exec env WEFT_DATABASE_URL=postgres://weft@127.0.0.1:$PGPORT/postgres WEFT_LISTEN=127.0.0.1:$CP \
      WEFT_PUBLIC_URL=http://127.0.0.1:$CP WEFT_STORAGE_PRIVATE_ENDPOINTS=1 WEFT_GITHUB_CLIENT_ID=stand-in WEFT_GITHUB_CLIENT_SECRET=stand-in \
      WEFT_GITHUB_URL=$CLOSED WEFT_GITHUB_API_URL=$CLOSED "$B/weft-control-plane") >> "$LOG/control-plane.log" 2>&1 &
  echo $! > "$R/cp.pid"
  wait_for "the control plane answering on :$CP" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$CP/healthz"
}
agent() { # the server's agent, which reaches the control plane through its relay
  (umask 022 && cd "$D" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
    exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP_RELAY WEFT_SERVER_ID=srv_chaos \
      WEFT_DATA_DIR="$D" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB=2048 \
      WEFT_ROUTER_URL=http://127.0.0.1:$ROUTER "$B/weft-agent") >> "$LOG/agent.log" 2>&1 &
  echo $! > "$R/agent.pid"
}
router() {
  (umask 022 && cd "$D" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_DATA_DIR="$D" \
    WEFT_ROUTER_LISTEN=127.0.0.1:$ROUTER "$B/weft-router") >> "$LOG/router.log" 2>&1 &
  echo $! > "$R/router.pid"
  wait_for "the router answering on :$ROUTER" 30 curl -s --noproxy '*' -o /dev/null "http://127.0.0.1:$ROUTER/"
}
relay() { # <name> <listen port> <target port>
  python3 "$ROOT/tools/chaos-relay.py" "$2" "$3" "$R/$1.pid" >> "$LOG/relay-$1.log" 2>&1 &
  wait_for "the $1 relay on :$2" 10 listening "$2"
}
weft() { WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$CP "$B/weft" "$@"; }
# Free hosts from the control plane (`<project>-<scope>.…`, decision 0195).
host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
preview_of() { weft --json deployments list "$1" | python3 "$ROOT/tools/lib/host_from_json.py" --branch "$2"; }
write_hosts() {
  printf '%s=site\n%s=shop\n' "$(host_of site)" "$(host_of shop)" > "$R/hosts.map"
}
newest() { # <project>: the newest deployment's id and status
  weft --json deployments list "$1" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[0]["id"], d[0]["status"]) if d else print("none none")'
}
ready() { # <project> <branch>
  weft --json deployments list "$1" | python3 -c 'import json,sys; sys.exit(0 if any(d["branch"] == sys.argv[1] and d["status"] == "ready" for d in json.load(sys.stdin)) else 1)' "$2"
}
server_is() { # <online or offline>
  weft --json servers list | python3 -c 'import json,sys; sys.exit(0 if any(s["id"] == "srv_chaos" and s["status"] == sys.argv[1] for s in json.load(sys.stdin)) else 1)' "$1"
}
status_of() { # <host>: what the router answers a browser on it
  curl -s --noproxy '*' --max-time 5 -o /dev/null -w '%{http_code}' -H "Host: $1" -H 'Accept: text/html' "http://127.0.0.1:$ROUTER/"
}
answers() { # <host> <word>
  curl -sf --noproxy '*' --max-time 5 -H "Host: $1" "http://127.0.0.1:$ROUTER/" | grep -q "$2"
}
asks_who() { [ "$(status_of "$PREVIEW_HOST")" = 303 ]; }
in_bucket() { # <revision>: whether the bucket holds its build, asked of moto itself
  curl -sf --noproxy '*' "http://127.0.0.1:$S3/chaos-weft?list-type=2&prefix=weft/images/" | grep -q "/$1.tar.gz<"
}
deploy_serves() { # a new version of the app deployed, and its answer served
  shop_again
  weft deploy shop > /dev/null
  wait_for "shop v$VERSION built and ready" 300 ready_version
  wait_for "shop v$VERSION answering" 60 answers "$(host_of shop)" "shop v$VERSION"
}
ready_version() { [ "$(newest shop | cut -d' ' -f2)" = ready ]; }

"$MOTO" -H 127.0.0.1 -p $S3 >> "$LOG/moto.log" 2>&1 &
echo $! > "$R/moto.pid"
wait_for "moto answering on :$S3" 30 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$S3/"
curl -sf --noproxy '*' -X PUT -o /dev/null "http://127.0.0.1:$S3/chaos-weft"
relay bucket $S3_RELAY $S3
relay control-plane $CP_RELAY $CP
control_plane
router
agent
wait_for "the agent calling in" 60 server_is online
# moto's key is its own public one; the bucket is reached through its relay.
AWS_SECRET_ACCESS_KEY=x weft storage connect --endpoint "http://127.0.0.1:$S3_RELAY" --region us-east-1 \
  --bucket chaos-weft --access-key-id x > /dev/null
for app in site shop; do weft projects create "$app" --repo "acme/$app" > /dev/null && weft deploy "$app" > /dev/null; done
weft deploy shop --branch feature > /dev/null
for app in site:main shop:main shop:feature; do wait_for "${app/:/ at } built and ready" 300 ready "${app%:*}" "${app#*:}"; done
SITE_HOST=$(host_of site) SHOP_HOST=$(host_of shop) PREVIEW_HOST=$(preview_of shop feature)
write_hosts
wait_for "the site answering" 60 answers "$SITE_HOST" site
wait_for "the app answering" 60 answers "$SHOP_HOST" "shop v1"
wait_for "the preview asking who you are" 60 asks_who
: > "$LOG/visitors.json"
python3 "$ROOT/tools/upgrade-load.py" $ROUTER "$R/load-stop" "$LOG/visitors.json" "$R/hosts.map" &
LOAD=$!
wait_for "visitors answered" 30 python3 -c 'import json,sys; a=json.load(open(sys.argv[1]))["answered"]; sys.exit(0 if a and all(a.values()) else 1)' "$LOG/visitors.json"
holds "Given Weft running with the team's bucket, a static site, an app and its protected preview, and visitors on the site and the app"

unanswered() { # whether any visitor so far was not answered by the app they asked for
  python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["failed"] else 1)' "$LOG/visitors.json"
}
still_serving() { # <seconds>: visitors keep being answered for that long, and the preview asks who you are
  local until=$((SECONDS + $1))
  while [ $SECONDS -lt "$until" ]; do
    ! unanswered || fail "visitors went unanswered (log in $LOG/visitors.json)"
    asks_who || fail "the preview answered without asking who you are: $(status_of "$PREVIEW_HOST")"
    sleep 1
  done
}

stop "$(cat "$R/cp.pid")" && rm "$R/cp.pid"
holds "When the control plane stops"
still_serving 20
holds "Then the site and the app answer every visitor, and the preview still asks who you are"
control_plane
holds "When the control plane starts again"
wait_for "the agent calling in again" 90 server_is online
deploy_serves
holds "Then the server calls in again, and a deploy of the app serves its new answer"

kill -USR1 "$(cat "$R/bucket.pid")"
holds "When the team's bucket stops answering"
deploy_serves
WAITING=$(newest shop | cut -d' ' -f1)
waiting_here() { ls "$D"/keeping/*/"$WAITING.json"; }
wait_for "its build waiting on the server for the bucket" 120 waiting_here
in_bucket "$WAITING" && fail "the bucket holds a build it never answered for"
holds "Then a deploy of the app still builds and serves, its build waiting on the server"
kill -USR2 "$(cat "$R/bucket.pid")"
holds "When the bucket answers again"
wait_for "the build made while the bucket was away reaching it" 180 in_bucket "$WAITING"
holds "Then the build made while it was away reaches it"

kill -USR1 "$(cat "$R/control-plane.pid")"
holds "When the server is cut off from the control plane"
wait_for "the server shown offline" 180 server_is offline
still_serving 5
holds "Then the server is shown offline, and the site and the app answer every visitor"
kill -USR2 "$(cat "$R/control-plane.pid")"
holds "When the network between them is whole again"
wait_for "the agent calling in again" 120 server_is online
deploy_serves
holds "Then the server calls in again, and a deploy of the app serves its new answer"

touch "$R/load-stop" && wait "$LOAD"
python3 - "$LOG/visitors.json" << 'PY' || fail "visitors went unanswered (log in $LOG)"
import json, sys
seen = json.load(open(sys.argv[1]))
print("  visitors answered:", ", ".join(f"{word} {n}" for word, n in seen["answered"].items()), "; not answered:", len(seen["failed"]))
for when, host, what in seen["failed"][:20]:
    print(f"    {when} {host}: {what}")
sys.exit(1 if seen["failed"] or not seen["answered"] or not all(seen["answered"].values()) else 0)
PY
holds "And every visitor until then was answered by the app they asked for"

stop "$(cat "$R/cp.pid")" && rm "$R/cp.pid"
kill -KILL "$(cat "$R/agent.pid")" "$(cat "$R/router.pid")" 2> /dev/null || true
apps_killed
for pid in $(cat "$R/agent.pid" "$R/router.pid"); do for _ in $(seq 1 50); do gone "$pid" && break; sleep 0.1; done; done
router
agent
holds "When the server restarts while the control plane is down, everything on it killed at once"
# Hosts come from routes.json while the control plane is down (projects get needs it).
SITE_HOST=$(python3 -c 'import json,sys; print(next(r["host"] for r in json.load(open(sys.argv[1]+"/routes.json"))["routes"] if r["environment"]=="production" and r["host"].startswith("site")) )' "$D")
SHOP_HOST=$(python3 -c 'import json,sys; print(next(r["host"] for r in json.load(open(sys.argv[1]+"/routes.json"))["routes"] if r["environment"]=="production" and r["host"].startswith("shop")) )' "$D")
PREVIEW_HOST=$(python3 -c 'import json,sys; print(next(r["host"] for r in json.load(open(sys.argv[1]+"/routes.json"))["routes"] if r["environment"]=="preview"))' "$D")
wait_for "the site answering again" 30 answers "$SITE_HOST" site
wait_for "the app answering again" 60 answers "$SHOP_HOST" "shop v$VERSION"
asks_who || fail "the preview answered without asking who you are: $(status_of "$PREVIEW_HOST")"
holds "Then the site and the app answer again, and the preview still asks who you are"
control_plane
wait_for "the agent calling in again" 90 server_is online
deploy_serves
holds "And once the control plane is back, the server calls in, and a deploy of the app serves its new answer"
say "chaos test passed"
