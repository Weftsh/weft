#!/bin/bash
# A team at its account's limit uses every server it has (decisions 0246, 0247 and 0094; docs/e2e.md, flow 203):
# tools/e2e/up.sh's stack without srv_a, and three servers made in the Hetzner stand-in, each an agent and a router of
# this machine at 127.0.0.1, .2 and .3, with room for four productions each, and moto for the team's bucket.
#
#   tools/e2e/spread.sh evens    # two servers full and one empty, autoscaling on: apps move until the servers are even,
#                                # nothing moves for half an hour more, and then what `deploys` does
#   tools/e2e/spread.sh deploys  # three apps each on two servers and none on the third, autoscaling off: two new apps
#                                # deployed at once; an app deployed while its server is at a long build; and that again
#                                # without a bucket
#   tools/e2e/spread.sh labels   # as `evens`, with the empty server labelled `preview`: nothing moves in twelve minutes
#
# Each starts from nothing, prints each command and what came back, asks every app every second at the address Weft's
# DNS gives and says how each was answered, and exits 1 if something that must hold did not. `evens` takes about forty
# minutes, `labels` about thirteen, `deploys` about three: the waits are Weft's own, and none is shortened. As root, with
# iproute2 and Postgres; it wipes $WEFT_E2E first and stops what it started. KEEP=1 leaves it all up, and
# `tools/e2e/spread.sh down` then stops it. Another release's programs are walked from a folder in target/:
# WEFT_E2E_PROFILE=v0.1.11 takes target/v0.1.11/weft, weft-control-plane, weft-agent and weft-router.
set -u
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
export WEFT_E2E=${WEFT_E2E:-/tmp/weft-e2e}
E=$WEFT_E2E; BIN=$ROOT/target/${WEFT_E2E_PROFILE:-debug}
MOTO=${WALK_MOTO:-$HOME/.cache/weft-walk/moto}; S3=http://127.0.0.1:5056
APPS="alder birch cedar elm fir hazel"; FULL="larch maple"; NEW="oak pine"
LONG=60 SHORT=20 # how many seconds a long build takes, and a new app's: a wait for either is seen
WRONG=0
now() { date +%s; }
say() { printf '%s  %s\n' "$(date +%T)" "$*"; }
step() { echo; say "== $1"; }
weft() { echo "\$ weft $*"; "$BIN/weft" "$@" 2>&1 | sed 's/^/  /'; }
hold() { # <what must hold> <command...>
  local what=$1; shift
  if "$@"; then say "ok: $what"; else say "WRONG: $what"; WRONG=1; fi
}
within() { # <seconds> <command...>: whether it came true by then
  local by=$(($(now) + $1)); shift
  until "$@"; do [ "$(now)" -lt "$by" ] || return 1; sleep 0.5; done
}
throughout() { # <seconds> <command...>: whether it was true all the while
  local by=$(($(now) + $1)); shift
  while [ "$(now)" -lt "$by" ]; do "$@" || return 1; sleep 5; done
}

# ---- the servers, by their number in the stand-in ---------------------------------------------------------------------
background() { # <name> <command...>
  local name=$1; shift
  "$@" >> "$E/$name.log" 2>&1 < /dev/null &
  echo $! > "$E/pids/$name"
}
boot() { # <server>: as its first boot does, with the id and the key in the user data the cloud made it with
  local n=$1 data=$E/data-$1
  mkdir -p "$data" && chmod 0711 "$data"
  (umask 077; curl -s --noproxy '*' -H "Authorization: Bearer e2e-hetzner" "http://127.0.0.1:4702/stand-in/servers/$n/user-data" > "$E/user-data-$n")
  sed -n 's/^WEFT_SERVER_ID=//p' "$E/user-data-$n" | head -1 > "$E/id-$n"
  (
    WEFT_AGENT_TOKEN=$(sed -n 's/^WEFT_AGENT_TOKEN=//p' "$E/user-data-$n" | head -1); WEFT_SERVER_ID=$(cat "$E/id-$n")
    export WEFT_AGENT_TOKEN WEFT_SERVER_ID WEFT_CONTROL_PLANE=http://127.0.0.1:4700 WEFT_DATA_DIR=$data \
      WEFT_GIT_BASE=http://127.0.0.1:4701 WEFT_NODE_DIST='' WEFT_MEMORY_MB=2048 WEFT_RUNTIME=processes \
      WEFT_ROUTER_URL=http://127.0.0.$n WEFT_PUBLIC_ADDRESS=127.0.0.$n WEFT_ROUTER_LISTEN=127.0.0.$n:80 \
      WEFT_ROUTER_SCHEME=http WEFT_ACME_DIRECTORY=http://127.0.0.1:9/directory WEFT_DISK_FLOOR=${WEFT_DISK_FLOOR:-1}
    umask 022
    background "agent-$n" "$BIN/weft-agent"
    background "router-$n" "$BIN/weft-router"
  )
}
down() {
  local pid
  for pid in "$E"/pids/*; do [ -f "$pid" ] && kill "$(cat "$pid")" 2>/dev/null; done
  "$ROOT/tools/e2e/down.sh" --wipe
}

# ---- what is asked ----------------------------------------------------------------------------------------------------
rows() { "$BIN/weft" --json servers list | python3 -I -c "import json, sys
rows = json.load(sys.stdin); number = lambda r: r['address'].rsplit('.', 1)[1]
apps = lambda r: [a.split()[0].split('@')[0] for a in r.get('apps', [])]
$1" "${@:2}"; }
online() { rows 'sys.exit(sum(r["status"] == "online" for r in rows) != int(sys.argv[1]))' "$1"; }
runs_on() { rows 'print(next((number(r) for r in rows if sys.argv[1] in apps(r)), "none"))' "$1"; } # <app>
places() { rows 'print("; ".join(f"server {number(r)}: " + (" ".join(apps(r)) or "nothing") for r in sorted(rows, key=number)))'; }
newest() { "$BIN/weft" --json deployments list "$1" | python3 -I -c "import json, sys; print(json.load(sys.stdin)[0].get('$2') or '')"; } # <app> <field>
deployed() { [ "$(newest "$1" status)" = ready ]; }
began() { # <app>: when its newest build ran its build script, in milliseconds since 1970
  "$BIN/weft" deployments logs "$1" "$(newest "$1" id)" 2>/dev/null | sed -n 's/.*build began at \([0-9]*\).*/\1/p' | tail -1
}
has_begun() { [ -n "$(began "$1")" ]; }

# ---- the apps ---------------------------------------------------------------------------------------------------------
write() { # <app> <version> <seconds its build takes>
  local work=$E/work/$1
  mkdir -p "$work"
  [ -d "$work/.git" ] || { git init -q -b main "$work" && git init -q --bare "$E/git/acme/$1.git" && git -C "$work" remote add origin "$E/git/acme/$1.git"; }
  echo '{ "private": true, "scripts": { "build": "node build.js", "start": "node server.js" } }' > "$work/package.json"
  # shellcheck disable=SC2016
  echo 'console.log(`build began at ${Date.now()}`); setTimeout(() => {}, '"$3"' * 1000);' > "$work/build.js"
  echo "require('http').createServer((q, r) => r.end('$1 $2\\n')).listen(process.env.PORT);" > "$work/server.js"
  git -C "$work" add -A && git -C "$work" -c user.name=e2e -c user.email=e2e@example.com commit -qm "$1 $2" && git -C "$work" -c push.negotiate=false push -q origin main
}
reached() { timeout 1 python3 -I "$ROOT/tools/e2e/ask.py" "http://dns:80/" "$(cat "$E/host-$1")" 60 /dev/null | grep -q " 1 asked, 1 answered 200$"; } # <app>: asked once, as its visitor asks
visitor() { # <app>: asks it every second from its first answer on, which comes a moment after its deployment reads ready
  within 60 reached "$1" || { hold "$1 answers at its address" false; return; }
  background "visitor-$1" python3 -I "$ROOT/tools/e2e/ask.py" "http://dns:80/" "$(cat "$E/host-$1")" 1 "$E/asked-$1"
}
create() { # <app> <seconds its build takes>
  write "$1" v1 "$2"
  weft projects create "$1" --repo "acme/$1" | tee "$E/created" | head -2
  sed -n 's|.*url  *https*://||p' "$E/created" > "$E/host-$1"
}

start() { # the stack, and two servers with the same number of apps each
  local n app
  down > /dev/null 2>&1
  mkdir -p "$E/pids" "$E/git/acme"; chmod 0711 "$E"
  [ -x "$MOTO/bin/moto_server" ] || { mkdir -p "$(dirname "$MOTO")"; python3 -m venv "$MOTO" && "$MOTO/bin/pip" install -q 'moto[server]' || exit 2; }
  background moto "$MOTO/bin/moto_server" -H 127.0.0.1 -p 5056
  # Weft's own uptime checks all go to one address: server 1's router, whose 404 for an app elsewhere is an answer to them.
  WEFT_E2E_SRV_A=0 WEFT_E2E_CLOUD_NET=127.0.0 WEFT_E2E_UPTIME_VIA=http://127.0.0.1:80 WEFT_STORAGE_PRIVATE_ENDPOINTS=1 \
    "$ROOT/tools/e2e/up.sh"
  WEFT_TOKEN=$(cat "$E/token"); export WEFT_TOKEN WEFT_API_URL=http://127.0.0.1:4700
  "$BIN/weft" --version
  within 30 curl -fs --noproxy '*' -o /dev/null -X PUT "$S3/e2e-bucket" || { say "no bucket"; exit 2; }
  connect_bucket
  HCLOUD_TOKEN=e2e-hetzner weft clouds connect hetzner --region fsn1 --max-servers 3
  weft clouds scaling hetzner off
  for n in 1 2; do weft servers create hetzner; boot "$n"; done
  within 60 online 2 || { say "the servers did not call in"; exit 2; }
  for app in $APPS; do create "$app" 0; weft deploy "$app"; within 90 deployed "$app" || { say "$app was not deployed"; exit 2; }; done
  for app in $APPS; do visitor "$app"; done
  say "$(places)"
}
connect_bucket() { echo stand-in | weft storage connect --endpoint "$S3" --region us-east-1 --bucket e2e-bucket --access-key-id stand-in; }

# ---- the steps --------------------------------------------------------------------------------------------------------
shares() { rows 'print(" ".join("%s/%s" % (r["reserved_mb"], r["memory_mb"]) for r in sorted(rows, key=number)))'; }
far_apart() { rows 'full = [100 * r["reserved_mb"] / r["memory_mb"] for r in rows]; sys.exit(max(full) - min(full) < 30)'; }
under_way() { rows 'print(len({m["id"] for r in rows for m in r.get("moving", []) if m["phase"] in ("booked", "staged", "switched")}))'; }
evened() { "$BIN/weft" activity | grep -c "evens them out"; }
unmoved() { [ "$(places)" = "$PLACES" ] && [ "$(under_way)" = 0 ]; }
third() { # [<labels>]: a third server, empty
  step "a third server, empty"
  weft servers create hetzner; boot 3
  within 60 online 3 || { say "the third server did not call in"; exit 2; }
  [ $# -eq 0 ] || weft servers label "$(cat "$E/id-3")" "$1"
  PLACES=$(places); say "$PLACES ($(shares) MB)"
}
evens() {
  third
  weft clouds scaling hetzner on
  step "1. apps move until no two servers are 30 points apart"
  local most=0 moving said="" at by=$(($(now) + 2400))
  while far_apart || [ "$moving" != 0 ]; do
    [ "$(now)" -lt "$by" ] || break
    moving=$(under_way); [ "$moving" -le "$most" ] || most=$moving
    at="$(places) ($(shares) MB)"; [ "$at" = "$said" ] || say "$at"; said=$at
    sleep 2
  done
  hold "no two servers are 30 points apart" eval '! far_apart'
  hold "one app moved at a time" [ "$most" = 1 ]
  hold "weft activity has a line for each move" [ "$(evened)" = "$(rows 'print(sum(len(apps(r)) for r in rows if number(r) == "3"))')" ]
  weft servers list; weft activity
  step "3. half an hour more"
  PLACES=$(places); local lines; lines=$(evened)
  hold "nothing moves" throughout 1800 unmoved
  hold "weft activity has no other move" [ "$(evened)" = "$lines" ]
  say "$PLACES ($(shares) MB)"
}
labels() {
  third preview
  weft clouds scaling hetzner on
  step "7. the empty server takes previews alone"
  hold "nothing moves in twelve minutes, over twice the cooldown" throughout 720 unmoved
  hold "weft activity has no move" [ "$(evened)" = 0 ]
  weft servers list; weft activity
}
after() { python3 -I -c 'import sys; print("%.1f" % ((int(sys.argv[2]) - int(sys.argv[1])) / 1000))' "$1" "$2"; } # <ms> <ms>: seconds
deploy() { local now; now=$(date +%s%N); echo "${now%??????}" > "$E/deployed-$1"; weft deploy "$1"; } # <app>
starts() { # <app>: says how long after its deploy its build began
  within "${2:-120}" has_begun "$1" && say "$1's build began $(after "$(cat "$E/deployed-$1")" "$(began "$1")") s after weft deploy" || say "$1's build did not begin"
}
answers() { curl -s --noproxy '*' --max-time 10 -H "Host: $(cat "$E/host-$1")" "http://127.0.0.$(runs_on "$1")/" | grep -q "^$1 $2$"; } # <app> <version>
twice() {
  step "4. two new apps deployed at the same moment"
  local app one two both=""
  for app in $NEW; do create "$app" $SHORT; done
  for app in $NEW; do deploy "$app" > "$E/said-$app" & both="$both $!"; done
  # shellcheck disable=SC2086
  wait $both
  for app in $NEW; do within 120 deployed "$app"; cat "$E/said-$app"; starts "$app"; visitor "$app"; done
  say "$(places)"
  read -r one two <<< "$NEW"
  hold "they start on two servers" [ "$(runs_on "$one")" != "$(runs_on "$two")" ]
}
behind() { # <version>: a long build on one server, and a second app of that server deployed meanwhile
  read -r HOME_OF LONGER OTHER <<< "$(rows 'r = min((r for r in rows if len(apps(r)) > 1), key=number); print(number(r), *apps(r)[:2])')"
  say "server $HOME_OF runs $LONGER, whose build now takes $LONG s, and $OTHER"
  write "$LONGER" "$1" $LONG; write "$OTHER" "$1" 0
  deploy "$LONGER"; starts "$LONGER"
  deploy "$OTHER"; sleep 3; weft deployments list "$OTHER" | head -4
  starts "$OTHER" $((LONG + 120))
  hold "both are live" within $((LONG + 120)) eval 'deployed "$LONGER" && deployed "$OTHER"'
  hold "server $HOME_OF runs both, and they answer $1" within 30 eval "[ \$(runs_on $LONGER)\$(runs_on $OTHER) = $HOME_OF$HOME_OF ] && answers $LONGER $1 && answers $OTHER $1"
  weft deployments logs "$OTHER" "$(newest "$OTHER" id)"
}
gap() { echo $(($(began "$OTHER") - $(began "$LONGER"))); } # how long after the long build the other began, in ms
deploys() {
  [ "$(cat "$E/id-3" 2>/dev/null)" ] || third
  twice
  step "5. an app deployed while its server is at a long build"
  behind v2
  hold "it was built meanwhile" [ "$(gap)" -lt $((LONG * 1000)) ]
  hold "server $HOME_OF built nothing of it" grep -q "took the build from the team's bucket" <("$BIN/weft" deployments logs "$OTHER" "$(newest "$OTHER" id)")
  step "6. and that without a bucket"
  weft storage disconnect
  behind v3
  hold "it waited, and was built after the long one" [ "$(gap)" -ge $((LONG * 1000)) ]
}
summary() { # 2. how every app was answered, from its first answer on
  local app
  step "2. every app asked every second"
  for app in $APPS $NEW; do [ -f "$E/pids/visitor-$app" ] && kill "$(cat "$E/pids/visitor-$app")"; done
  for app in $APPS $NEW; do
    [ -f "$E/pids/visitor-$app" ] || continue
    within 40 grep -q " asked, " "$E/visitor-$app.log"; echo "  $app:"; cat "$E/visitor-$app.log"
    hold "every request for $app was answered" grep -qE '^  ([0-9]+) asked, \1 answered 200$' "$E/visitor-$app.log"
  done
  [ $WRONG = 0 ] && echo "everything held" || echo "something did not hold: see WRONG above"
}

case "${1:-}" in
  evens | labels | deploys) ;;
  down) down; exit ;;
  *) sed -n '1d;/^#/!q;s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
[ "$(id -u)" = 0 ] || { echo "tools/e2e/spread.sh needs root: its routers listen on port 80"; exit 2; }
[ "${KEEP:-0}" = 1 ] || trap down EXIT
trap 'exit 143' INT TERM
[ "$1" = deploys ] || APPS="$APPS $FULL"
start
"$1"
[ "$1" != evens ] || deploys
summary
exit $WRONG
