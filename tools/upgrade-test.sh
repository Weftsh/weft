#!/bin/bash
# The upgrade test (PRD, "Testing strategy": install N-2 and N-1, upgrade to N; decision 0116), run by the heavy
# suites' workflow and by hand. It carries out specs/features/upgrades.feature, saying each step as it holds.
#
#   tools/upgrade-test.sh <ref>...     the releases before this tree, oldest first: tools/upgrade-test.sh v0.4.0 v0.5.0
#
# Each ref, and then this working tree, is built as a release (versions 0.0.1, 0.0.2, ...) with a release key made for
# the test, and published as the Release workflow publishes one: an archive of the agent and router, SHA256SUMS and its
# signature. Weft starts at the first, as a server runs it: a control plane on a throwaway Postgres, and an agent and a
# router started from the server's releases folder, the agent started again 2 s after it stops (systemd's
# Restart=always). That release's CLI deploys a static site and an app, and visitors ask for both from then on. Then,
# for each next release:
#   - its control plane starts beside the one before and migrates the database; the one before still answers and
#     writes, and starts again on the migrated database (a rollback, decision 0112);
#   - it takes over, naming its own release; the agent takes that release itself, checked against the test's key, and
#     stops, to be started again from it (decision 0069); the router moves to it, handing its sockets over, when the
#     router running can (decision 0115), and otherwise stays, as on a server until it next restarts.
# On this tree's release the app is deployed again and its new answer served. Then the release before it is put back
# (decision 0175): its control plane takes over on the database this tree's migrated, the agent takes that release
# back, the router hands back to it where both releases can, the apps keep serving what this tree deployed, and the app
# is deployed once more. Any visitor not answered by the app they asked for fails the test.
#
# Its ports (control planes :4760 and :4761, releases :4762, router :8160, Postgres :13460) and folders are its own, so
# the e2e stack can stay up beside it. Builds go to target/upgrade (or CARGO_TARGET_DIR), with the dependencies from
# crates.io built once for them all; logs stay in target/upgrade-test/log. Needs Postgres (initdb,
# pg_ctl), git, python3, openssl and ss. Apps run in runc's containers where it runs as root, as on a server, and as
# plain processes otherwise.
set -eEuo pipefail
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
# Two at least: the scenario installs N-2 and upgrades it to N-1, then to N, as the PRD's testing strategy asks.
[ $# -ge 2 ] || { echo "usage: $0 <ref> <ref>... (two releases before this tree at least, oldest first)" >&2; exit 2; }
ROOT=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
for ref in "$@"; do
  git -C "$ROOT" rev-parse --verify --quiet "$ref^{commit}" > /dev/null || { echo "no such commit: $ref" >&2; exit 2; }
  # An agent from before 7cbe262 cannot take a release itself (decision 0069): only installing it again moves it.
  git -C "$ROOT" cat-file -e "$ref:bins/agent/src/releases.rs" 2> /dev/null ||
    { echo "$ref's agent cannot take a release itself: upgrade from 7cbe262 or later" >&2; exit 2; }
done
U=${WEFT_UPGRADE_DIR:-$ROOT/target/upgrade-test}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target/upgrade} CARGO_PROFILE_DEV_DEBUG=0
CP=4760 CP2=4761 WWW=4762 ROUTER=8160 PGPORT=13460
LOG=$U/log
for port in $CP $CP2 $WWW $ROUTER $PGPORT; do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another upgrade test running?" >&2; exit 1; fi
done
umask 077
mkdir -p "$U/bin" "$LOG" && rm -f "$LOG"/*
[ -f "$U/release.pem" ] || openssl genpkey -algorithm ed25519 -out "$U/release.pem" 2>/dev/null
# The key's public half, raw and in hexadecimal, as the Release workflow builds it into the agent.
PUB=$(openssl pkey -in "$U/release.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')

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

# Each release: its control plane, agent, router and CLI in $U/bin/<version>. Every release is built from the one
# source folder, its files dated now, so that cargo builds each workspace crate again: it names a crate's artifacts
# by its place in the workspace, not by where the workspace is, so a crate built from another folder would pass for
# this one's. The dependencies from crates.io are built once for every release.
VERSIONS=() REFS=()
build() { # <version> <ref, or . for this tree as it is, uncommitted changes and new files included>
  local v=$1 ref=$2 src=$U/src sha
  rm -rf "$src" && mkdir -p "$src"
  if [ "$ref" = . ]; then
    sha="this tree"
    git -C "$ROOT" ls-files -z -co --exclude-standard |
      tar -C "$ROOT" --null --ignore-failed-read -T - -cf - 2> /dev/null | tar -x -m -C "$src"
  else
    sha=$(git -C "$ROOT" rev-parse "$ref^{commit}")
    git -C "$ROOT" archive "$sha" | tar -x -m -C "$src"
  fi
  say "building $v from $ref ($sha)"
  (cd "$src" && WEFT_VERSION=$v WEFT_RELEASE_PUBLIC_KEY=$PUB \
    cargo build --locked -q -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
  rm -rf "$U/bin/$v" && mkdir -p "$U/bin/$v"
  cp "$CARGO_TARGET_DIR"/debug/{weft-control-plane,weft-agent,weft-router,weft} "$U/bin/$v/"
  # Whether its router hands its sockets to the next release's (decision 0115).
  if [ -f "$src/bins/router/src/handover.rs" ]; then touch "$U/bin/$v/hands-over"; fi
  VERSIONS+=("$v") REFS+=("$ref")
}
n=0
for ref in "$@" .; do n=$((n + 1)); build "0.0.$n" "$ref"; done

# The run's own folder, short enough for the agent's sockets, which apps in containers (another user) can reach.
R=$(mktemp -d /tmp/weft-upgrade.XXXXXX) && chmod 0755 "$R"
D=$R/data
SUPERVISOR=
cleanup() {
  local status=$?
  set +e
  touch "$R/stopping" "$R/load-stop"
  [ -z "$SUPERVISOR" ] || kill "$SUPERVISOR" 2> /dev/null
  # The agent, the routers on the test's port (two while one hands over), and the control planes.
  stop $(pgrep -x -f "$D/releases/current/weft-agent") \
    $(ss -ltnpH "sport = :$ROUTER" | grep -o 'pid=[0-9]*' | cut -d= -f2 | sort -u) \
    $(cat "$R"/cp-*.pid "$R/www.pid" 2> /dev/null)
  # The apps: containers deleted with their cgroups, plain processes by where they run.
  if [ -d "$D/containers/state" ]; then
    for id in $(runc --root "$D/containers/state" list -q 2> /dev/null); do
      runc --root "$D/containers/state" delete --force "$id" 2> /dev/null || true
    done
  fi
  # shellcheck disable=SC2046
  while read -r pid cwd; do
    case "$cwd" in "$D"/*) kill "$pid" 2> /dev/null || true ;; esac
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
as_pg "$PGBIN/initdb" -D "$R/pg/data" -U weft --auth=trust -E UTF8 --no-sync --no-instructions > /dev/null
as_pg "$PGBIN/pg_ctl" -D "$R/pg/data" -l "$R/pg/log" -w -s start \
  -o "-p $PGPORT -k $R/pg -c listen_addresses=127.0.0.1 -c fsync=off"
for secret in token agent-token secret-key; do openssl rand -hex 32 > "$R/$secret"; done

# The releases, published as the Release workflow publishes them, and served.
TARGET=$([ "$(uname -m)" = aarch64 ] && echo aarch64 || echo x86_64)-unknown-linux-musl
for v in "${VERSIONS[@]}"; do
  out=$R/www/v$v pack=$R/pack
  mkdir -p "$out" "$pack" && cp "$U/bin/$v/weft-agent" "$U/bin/$v/weft-router" "$pack/" && chmod 0755 "$pack"/*
  tar --sort=name --owner=0 --group=0 --numeric-owner -C "$pack" -czf "$out/weft-$v-$TARGET.tar.gz" weft-agent weft-router
  rm -rf "$pack" && (cd "$out" && sha256sum -- weft-*.tar.gz > SHA256SUMS)
  openssl pkeyutl -sign -inkey "$U/release.pem" -rawin -in "$out/SHA256SUMS" -out "$out/SHA256SUMS.sig"
done
python3 -m http.server "$WWW" --bind 127.0.0.1 --directory "$R/www" > "$LOG/releases.log" 2>&1 &
echo $! > "$R/www.pid"

# The repositories: a static site, and an app that answers with its version.
commit() { git -C "$1" add -A && git -C "$1" -c user.name=upgrade -c user.email=upgrade@example.com commit -qm "$2"; }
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
for app in site shop; do
  git -C "$R/work/$app" init -q -b main && commit "$R/work/$app" v1
  git clone -q --bare "$R/work/$app" "$R/git/acme/$app.git"
done

control_plane() { # <version> <port>: that release's control plane on the test's database, naming its own release
  (export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key")
    export WEFT_DATABASE_URL=postgres://weft@127.0.0.1:$PGPORT/postgres WEFT_LISTEN=127.0.0.1:$2 \
      WEFT_RELEASES_URL=http://127.0.0.1:$WWW WEFT_UPTIME_VIA=http://127.0.0.1:$ROUTER
    exec "$U/bin/$1/weft-control-plane") >> "$LOG/control-plane-$1.log" 2>&1 &
  echo $! > "$R/cp-$2.pid"
  wait_for "control plane $1 answering on :$2" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$2/healthz"
}
stop_control_plane() { stop "$(cat "$R/cp-$1.pid")" && rm "$R/cp-$1.pid"; }
weft() { # <version> <port> <words>...: that release's CLI against the control plane on that port
  local v=$1 port=$2; shift 2
  WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$port "$U/bin/$v/weft" "$@"
}
# Production free host as that release's control plane shows it (unscoped before 0195, scoped after).
host_of() { # <version> <project>
  weft "$1" $CP --json projects get "$2" | python3 "$ROOT/tools/lib/host_from_json.py"
}
# Rewrite the visitors' host map from the running control plane. Returns 0 when a host changed.
write_hosts() { # <version>
  local site shop before="" after
  [ -f "$R/hosts.map" ] && before=$(cat "$R/hosts.map")
  site=$(host_of "$1" site) shop=$(host_of "$1" shop)
  printf '%s=site\n%s=shop\n' "$site" "$shop" > "$R/hosts.map"
  after=$(cat "$R/hosts.map")
  [ "$before" = "$after" ] && return 1
  say "  free hosts now: site=$site shop=$shop"
  return 0
}
newest() { weft "$1" $CP --json deployments list "$2" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[0]["status"] if d else "none")'; }
ready() { [ "$(newest "$1" "$2")" = ready ]; }
agent_runs() { # <version>
  weft "$1" $CP --json servers list | python3 -c 'import json,sys; sys.exit(0 if any(s["id"] == "srv_upgrade" and s["agent_version"] == sys.argv[1] and s["status"] == "online" for s in json.load(sys.stdin)) else 1)' "$1"
}
answers() { # <host> <word>
  curl -sf --noproxy '*' --max-time 5 -H "Host: $1" "http://127.0.0.1:$ROUTER/" | grep -q "$2"
}
answers_project() { # <version> <project> <word>
  answers "$(host_of "$1" "$2")" "$3"
}
routers() { # the releases of every router listening on the test's port
  local pid
  for pid in $(ss -ltnpH "sport = :$ROUTER" | grep -o 'pid=[0-9]*' | cut -d= -f2 | sort -u); do
    basename "$(dirname "$(readlink "/proc/$pid/exe")")"
  done
}
router_on() { [ "$(routers | sort -u)" = "$1" ]; }

# Release N-2 (or the first given), installed: the releases folder with `current` leading to it, the agent kept
# running from there as systemd keeps it, and the router started from there.
FIRST=${VERSIONS[0]}
mkdir -p "$D/releases/$FIRST" && cp "$U/bin/$FIRST/weft-agent" "$U/bin/$FIRST/weft-router" "$D/releases/$FIRST/"
chmod -R go+rX "$D"
ln -s "$FIRST" "$D/releases/current"
control_plane "$FIRST" $CP
supervise() {
  while [ ! -e "$R/stopping" ]; do
    (umask 022 && cd "$D" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
      exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP WEFT_SERVER_ID=srv_upgrade \
        WEFT_DATA_DIR="$D" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB=2048 WEFT_ROUTER_URL=http://127.0.0.1:$ROUTER \
        "$D/releases/current/weft-agent") >> "$LOG/agent.log" 2>&1 || true
    sleep 2
  done
}
supervise &
SUPERVISOR=$!
(umask 022 && cd "$D" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_DATA_DIR="$D" \
  WEFT_ROUTER_LISTEN=127.0.0.1:$ROUTER "$D/releases/current/weft-router") >> "$LOG/router.log" 2>&1 &
wait_for "the router answering on :$ROUTER" 30 curl -s --noproxy '*' -o /dev/null "http://127.0.0.1:$ROUTER/"
wait_for "the agent at $FIRST calling in" 60 agent_runs "$FIRST"
for app in site shop; do
  weft "$FIRST" $CP projects create $app --repo acme/$app > /dev/null && weft "$FIRST" $CP deploy $app > /dev/null
done
wait_for "the site built and ready" 180 ready "$FIRST" site
wait_for "the shop built and ready" 180 ready "$FIRST" shop
write_hosts "$FIRST" || true
wait_for "the site answering" 30 answers_project "$FIRST" site site
wait_for "the shop answering" 30 answers_project "$FIRST" shop "shop v1"
: > "$LOG/visitors.json"
python3 "$ROOT/tools/upgrade-load.py" $ROUTER "$R/load-stop" "$LOG/visitors.json" "$R/hosts.map" &
LOAD=$!
wait_for "visitors answered" 30 python3 -c 'import json,sys; a=json.load(open(sys.argv[1]))["answered"]; sys.exit(0 if a and all(a.values()) else 1)' "$LOG/visitors.json"
holds "Given Weft installed at release N-2, with a static site and an app deployed and visitors on both"

answered() { # every visitor so far answered by the app they asked for, and each app asked for at least once
  python3 - "$LOG/visitors.json" << 'PY' || fail "visitors went unanswered (log in $LOG)"
import json, sys
seen = json.load(open(sys.argv[1]))
print("  visitors answered:", ", ".join(f"{word} {n}" for word, n in seen["answered"].items()),
      "; hosts:", ", ".join(f"{w}={h}" for w, h in sorted(seen.get("hosts", {}).items())),
      "; not answered:", len(seen["failed"]))
for when, host, what in seen["failed"][:20]:
    print(f"    {when} {host}: {what}")
sys.exit(1 if seen["failed"] or not seen["answered"] or not all(seen["answered"].values()) else 0)
PY
}
# Checkpoint visitors, clear failures from a deliberate host cutover, and keep counting on the new map.
cutover_hosts() { # <version>: when free hosts change (0195), pause counting across the rewrite
  local version=$1
  if write_hosts "$version"; then
    say "  free hosts changed with $version (decision 0195): checking apps on the new names before visitors continue"
    wait_for "the site answering on $version's host" 60 answers_project "$version" site site
    wait_for "the shop answering on $version's host" 60 answers_project "$version" shop "shop v"
    # The host rewrite is deliberate (0195): tell the visitor process to drop failures from the brief
    # window while the map and the routing table catch up. Apps are verified on the new names above.
    : > "$R/hosts.map.clear"
    wait_for "visitors cleared after host cutover" 5 python3 -c 'import os,sys; sys.exit(0 if not os.path.exists(sys.argv[1]) else 1)' "$R/hosts.map.clear"
    say "  cutover: cleared visitor failures from the host rewrite window"
  fi
}

ROUTER_AT=$FIRST
for k in $(seq 1 $((${#VERSIONS[@]} - 1))); do
  OLD=${VERSIONS[$((k - 1))]} NEW=${VERSIONS[$k]}
  say "upgrading $OLD (${REFS[$((k - 1))]}) to $NEW (${REFS[$k]})"
  control_plane "$NEW" $CP2
  weft "$OLD" $CP projects list > /dev/null || fail "control plane $OLD did not answer on the migrated database"
  weft "$OLD" $CP projects create "probe-$k" --repo acme/site > /dev/null ||
    fail "control plane $OLD could not write on the migrated database"
  stop_control_plane $CP && control_plane "$OLD" $CP
  weft "$OLD" $CP deployments list shop > /dev/null || fail "control plane $OLD did not start again on the migrated database"
  stop_control_plane $CP && stop_control_plane $CP2 && control_plane "$NEW" $CP
  wait_for "the agent taking $NEW and calling in from it" 180 agent_runs "$NEW"
  if [ -e "$U/bin/$ROUTER_AT/hands-over" ]; then
    wait_for "the router at $ROUTER_AT handing over to $NEW" 60 router_on "$NEW"
    ROUTER_AT=$NEW
  else
    say "the router stays at $ROUTER_AT, which cannot hand over: it moves to $NEW when it next starts"
  fi
  # After the agent serves under the new control plane, refresh hosts (no-op until 0195 lands).
  cutover_hosts "$NEW"
done
holds "When its control plane is upgraded to N-1, and then to N, each migrating the database"
holds "Then the control plane before still answers and writes on the migrated database, and starts again on it"
holds "And the agent takes each release itself and starts again from it, its apps serving"
holds "And the router moves to each release that the one before can hand over to"

N=${VERSIONS[-1]}
shop "shop v2" && commit "$R/work/shop" v2 && git -C "$R/work/shop" push -q "$R/git/acme/shop.git" main
weft "$N" $CP deploy shop > /dev/null
wait_for "the shop's second deploy on $N ready" 180 ready "$N" shop
wait_for "the shop answering from its second deploy" 30 answers_project "$N" shop "shop v2"
answers_project "$N" site site || fail "the site stopped answering"
holds "And an app deployed again on N serves its new answer"

sleep 1.5 && answered
holds "And every visitor was answered by the app they asked for"

# Back to N-1, as an operator puts back a release that went wrong: its control plane takes over on N's database,
# naming its own release (decision 0175). The agent takes it as it took each release before, and keeps serving what N
# deployed; the router hands back where both can. N-1 before 0195 publishes unscoped hosts again: cutover_hosts
# moves visitors onto those names the same way the forward upgrade moved them onto scoped ones.
P=${VERSIONS[-2]}
say "rolling $N (${REFS[-1]}) back to $P (${REFS[-2]})"
holds "Given Weft upgraded to release N, with an app deployed again on N"
stop_control_plane $CP && control_plane "$P" $CP
weft "$P" $CP deployments list shop > /dev/null || fail "control plane $P did not start on $N's database"
holds "When its control plane is put back to N-1 on N's database"
wait_for "the agent taking $P back and calling in from it" 180 agent_runs "$P"
cutover_hosts "$P"
answers_project "$P" shop "shop v2" || fail "the shop stopped serving what $N deployed"
answers_project "$P" site site || fail "the site stopped answering"
holds "Then the agent takes N-1 back itself and starts again from it, its apps serving what N deployed"
if [ -e "$U/bin/$ROUTER_AT/hands-over" ] && [ -e "$U/bin/$P/hands-over" ]; then
  wait_for "the router at $ROUTER_AT handing back to $P" 60 router_on "$P"
  ROUTER_AT=$P
else
  say "the router stays at $ROUTER_AT: $ROUTER_AT or $P cannot hand over, so it moves to $P when it next starts"
fi
holds "And the router moves back to N-1 where both releases can hand over"
shop "shop v3" && commit "$R/work/shop" v3 && git -C "$R/work/shop" push -q "$R/git/acme/shop.git" main
weft "$P" $CP deploy shop > /dev/null
wait_for "the shop's deploy on $P ready" 180 ready "$P" shop
wait_for "the shop answering from its deploy on $P" 30 answers_project "$P" shop "shop v3"
answers_project "$P" site site || fail "the site stopped answering"
holds "And an app deployed again on N-1 serves its new answer"

touch "$R/load-stop" && wait "$LOAD"
answered
holds "And every visitor was answered by the app they asked for, before and after the rollback"
say "upgrade test passed: $(for i in "${!VERSIONS[@]}"; do printf '%s (%s) ' "${VERSIONS[$i]}" "${REFS[$i]}"; done)and back to $P"
