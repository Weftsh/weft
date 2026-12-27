#!/bin/bash
# Production goes on being served while its server builds the preview that was promoted (decision 0248; docs/e2e.md,
# flow 197): one control plane, srv_a for production and srv_b for previews, each with a router, and shop, whose build
# takes a while. A visitor asks production ten times a second through a promote, a rollback, a promote whose build
# fails on srv_a, and a project made private while its build runs; each line says what was asked and answered.
#
#   BIN=target/debug W=/tmp/w-prom PORT=4830 tools/e2e/promoted.sh
#
# Everything it starts listens on 127.0.0.1 from PORT up, keeps its files under W and is stopped by its own pid at the
# end, the apps with it. The control plane keeps its data in memory, or in Postgres where WEFT_DATABASE_URL and
# WEFT_SECRET_KEY are set.
# AGENTS=<folder> takes the agents and routers from another build, to try a release beside the one before.
set -u
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
BIN=$(cd "${BIN:-$ROOT/target/debug}" && pwd) || exit 1
AGENTS=$(cd "${AGENTS:-$BIN}" && pwd) || exit 1
W=${W:-/tmp/w-prom}; P=${PORT:-4830}; BUILD=${BUILD_SECONDS:-10}
CP=127.0.0.1:$P; A=127.0.0.1:$((P + 1)); B=127.0.0.1:$((P + 2))
[ -e "$W" ] && { echo "$W is there: remove it, or name another W" >&2; exit 1; }
mkdir -p "$W" && chmod 0755 "$W" && cd "$W" || exit 1
export WEFT_TOKEN WEFT_AGENT_TOKEN WEFT_API_URL=http://$CP NO_PROXY=127.0.0.1 no_proxy=127.0.0.1
WEFT_TOKEN=$(openssl rand -hex 32); WEFT_AGENT_TOKEN=$(openssl rand -hex 32)
PIDS=()
finish() {
  kill "${PIDS[@]}" 2>/dev/null
  for pid in "${PIDS[@]}"; do timeout 60 tail --pid="$pid" -f /dev/null; done
  # The apps outlive their agents (decision 0034): those that run in W's own builds.
  all=(/proc/[0-9]*)
  while read -r pid cwd; do
    case "$cwd" in "$W"/[ab]/builds/*) kill "$pid" 2>/dev/null ;; esac
  done < <(weft_e2e_folders "${all[@]#/proc/}")
}
trap finish EXIT
trap 'exit 143' INT TERM
weft() { echo "\$ weft $*"; "$BIN/weft" "$@" 2>&1 | sed 's/^/  /'; }
quiet() { "$BIN/weft" "$@" 2>&1; }

# The control plane, then each server's agent and router.
WEFT_LISTEN=$CP WEFT_DNS_PRIVATE_ADDRESSES=1 "$BIN/weft-control-plane" > cp.log 2>&1 & PIDS+=($!)
for _ in $(seq 100); do curl -s -o /dev/null "http://$CP/healthz" && break; sleep 0.2; done
serve() { # <id> <router's address> <public address>
  mkdir -p "$W/$1"
  WEFT_CONTROL_PLANE=http://$CP WEFT_SERVER_ID=srv_$1 WEFT_DATA_DIR=$W/$1 WEFT_GIT_BASE=file://$W/git WEFT_NODE_DIST='' \
    WEFT_MEMORY_MB=2048 WEFT_RUNTIME=${WEFT_RUNTIME:-processes} WEFT_ROUTER_URL=http://$2 WEFT_PUBLIC_ADDRESS=$3 \
    WEFT_DISK_FLOOR=${WEFT_DISK_FLOOR:-10} "$AGENTS/weft-agent" > "agent-$1.log" 2>&1 & PIDS+=($!)
  WEFT_DATA_DIR=$W/$1 WEFT_ROUTER_LISTEN=$2 "$AGENTS/weft-router" > "router-$1.log" 2>&1 & PIDS+=($!)
}

# shop: a page that says its version, a worker that writes down every fifth of a second that it runs, and a build that
# takes BUILD seconds, and fails on the server production runs on while `refuse` is there.
mkdir -p git/acme work && git init -q -b main work/shop
cat > work/shop/package.json <<'J'
{ "name": "shop", "private": true, "scripts": { "build": "sh build.sh", "start": "node server.js" } }
J
cat > work/shop/build.sh <<J
sleep $BUILD
case "\$PWD" in $W/a/*) if [ -e $W/refuse ]; then echo "the registry refused shop's packages" >&2; exit 1; fi ;; esac
J
cat > work/shop/server.js <<'J'
const version = require("./version.json");
require("http").createServer((_, res) => res.end(`shop ${version}\n`)).listen(process.env.PORT);
J
cat > work/shop/worker.js <<J
const version = require("./version.json");
setInterval(() => require("fs").appendFileSync("$W/workers.log", \`\${Date.now()} \${version} \${process.cwd()}\n\`), 200);
J
printf 'web: node server.js\nworker: node worker.js\n' > work/shop/Procfile
: > workers.log && chmod 0666 workers.log
push() { # <version> <branch>
  git -C work/shop checkout -q -B "$2" && echo "\"$1\"" > work/shop/version.json && git -C work/shop add -A &&
    git -C work/shop -c user.name=e2e -c user.email=e2e@example.com commit -qm "$1" &&
    git -C work/shop -c push.negotiate=false push -q -f "$W/git/acme/shop.git" "$2"
}
git init -q --bare -b main git/acme/shop.git && push v1 main

field() { # <deployment's id, or `production`> <field>: from `weft deployments list`
  quiet deployments list shop --json | python3 -I -c '
import json, sys
for row in json.load(sys.stdin):
    if row["id"] == sys.argv[1] or (sys.argv[1] == "production" and row["production"]):
        print(row.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null
}
newest() { quiet deployments list shop --json | python3 -I -c 'import json, sys; print(json.load(sys.stdin)[0]["id"])'; }
until_true() { # <seconds> <command...>: how long it took, or that it did not come
  local from=$EPOCHREALTIME most=$1; shift
  while ! "$@" > /dev/null 2>&1; do
    [ "$(python3 -c "print(int($EPOCHREALTIME - $from > $most))")" = 1 ] && { echo "not within $most s"; return 1; }
    sleep 0.1
  done
  python3 -c "print(f'after {$EPOCHREALTIME - $from:.1f} s')"
}
ready() { [ "$(field "$1" status)" != building ]; }
says() { curl -s -H "host: $HOST" "http://$A/" | grep -q "$1"; }
answers() { [ "$(curl -s -o /dev/null -w '%{http_code}' -H "host: $HOST" "http://$A/")" = "$1" ]; }
refused() { quiet deployments list shop | grep -q "refused shop's packages"; }
visit() { python3 -I "$ROOT/tools/e2e/ask.py" "http://$A/" "$HOST" 0.1 "$W/visits-$1" > "$W/said-$1" & VISITOR=$!; sleep 2; }
leave() { kill "$VISITOR"; wait "$VISITOR"; echo "asked of production ten times a second meanwhile:"; cat "$W/said-$1"; }
preview() { # <version>: built on srv_b from a branch of its own; its id is in $ID
  push "$1" "$1" && quiet deploy shop --branch "$1" > /dev/null; ID=$(newest)
  echo "$1, a preview, is $ID: built on srv_b $(until_true 180 ready "$ID"), $(field "$ID" status)"
}
workers() { # when each version's worker ran on srv_a: v1's all along, as main's newest build keeps main's own address
  python3 -I - "$W/workers.log" "$W/a/" <<'P'
import sys
ran = {}
for line in open(sys.argv[1]):
    at, version, where = line.split(" ", 2)
    if where.startswith(sys.argv[2]) and "/" in where:
        ran.setdefault(version, []).append(int(at))
spans = sorted((min(ats), max(ats), version) for version, ats in ran.items())
print("workers on srv_a, by when each first and last wrote:", ", ".join(
    f"{version} {(first - spans[0][0]) / 1000:.1f} to {(last - spans[0][0]) / 1000:.1f} s" for first, last, version in spans))
P
}

if [ -n "${WEFT_DATABASE_URL:-}" ]; then echo "the control plane keeps its data in Postgres"; fi
serve a "$A" 127.0.0.1
quiet projects create shop --repo acme/shop > /dev/null
for _ in $(seq 100); do quiet servers list | grep -q srv_a && break; sleep 0.2; done
quiet servers label srv_a prod > /dev/null
quiet deploy shop > /dev/null; V1=$(newest)
echo "v1, production's, is $V1: built on srv_a $(until_true 180 ready "$V1")"
[ "$(field "$V1" status)" = ready ] || { field "$V1" error; exit 1; }
HOST=$(field "$V1" url); HOST=${HOST#*://}; HOST=${HOST%%[:/]*}
until_true 30 says v1 > /dev/null
serve b "$B" 127.0.0.2
for _ in $(seq 100); do quiet servers list | grep -q srv_b && break; sleep 0.2; done
quiet servers label srv_b preview > /dev/null
weft servers list

echo; echo "== a preview built on srv_b is promoted; production runs on srv_a"
preview v2
visit promote
weft promote shop "$ID"
sleep 3; weft deployments list shop
echo "production says v2 $(until_true 120 says v2)"
sleep 3; leave promote
weft deployments list shop

echo; echo "== a rollback to v1, whose build is on srv_a"
visit rollback
weft rollback shop
echo "production says v1 $(until_true 30 says v1)"
sleep 2; leave rollback

echo; echo "== v3 is promoted, and srv_a cannot build it"
preview v3
touch refuse; visit fails
weft promote shop "$ID"
echo "srv_a's build failed $(until_true 45 refused)"
sleep $((BUILD + 5)); weft deployments list shop; weft activity | head -8
rm refuse
weft promote shop "$ID"
echo "srv_a can build it now, asked again: production says v3 $(until_true 120 says v3)"; sleep 2
leave fails
quiet promote shop "$V1" > /dev/null; until_true 30 says v1 > /dev/null

echo; echo "== v4 is promoted, and shop made private while srv_a builds it"
preview v4
visit private
weft promote shop "$ID"
sleep 2; weft access private shop on
echo "production answers visitors 404 $(until_true 60 answers 404)"
sleep $((BUILD + 8)); leave private
echo; workers; echo "(v1's goes on: main's newest build is served at main's own address, whatever production serves)"
