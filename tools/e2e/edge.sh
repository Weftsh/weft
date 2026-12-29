#!/bin/bash
# Every app stays reachable while the edge address moves (decision 0086; docs/e2e.md, flow 200), and while an app moves
# (decision 0071; flow 214): tools/e2e/up.sh's stack without srv_a, and three servers made in the Hetzner stand-in, each
# this build's agent and router in a network of its own, with its apps' certificates from the ACME stand-in. A visitor
# asks each app at the edge address, which this machine routes to the server the stand-in says holds it.
#
#   tools/e2e/edge.sh cut    # the agents of the holder and the standby are cut off, then the third's as it takes over
#   tools/e2e/edge.sh stop   # the holder and the standby stop altogether
#   tools/e2e/edge.sh moves  # apps move: onto the holder, off it, between the other two, and while no certificate is had
#   tools/e2e/edge.sh moves 1   # the first of those moves alone
#
# Each starts from nothing, prints each command and what came back, says how long each app was not answered, and exits 1
# if something that must hold did not. `cut` takes about fourteen minutes, `stop` about four, `moves` about an hour and
# `moves 1` a quarter of one: the waits are Weft's own. WEFT_E2E_PROFILE=<folder> takes the programs in target/<folder>.
# As root, with iproute2 and Postgres. Two may run at once, and one beside a stack of up.sh: each has a view of the
# machine of its own (`own_view`), with its stack in the /tmp/weft-e2e there, and all of it goes as the script ends.
# KEEP=1 runs it on the machine itself, one at a time, wipes $WEFT_E2E there first and leaves it all up, and
# `tools/e2e/edge.sh down` then stops it. 95.217.0.0/24 is its own meanwhile: Weft asks no router at an address that is
# not public (decision 0177), so the servers have addresses that look it.
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
export WEFT_E2E=${WEFT_E2E:-/tmp/weft-e2e}
E=$WEFT_E2E; BIN=$ROOT/target/${WEFT_E2E_PROFILE:-debug}
NET=95.217.0; HERE=$NET.250; VISITOR=$NET.251; DOMAIN=apps.example
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
# shellcheck source=tools/lib/e2e-server.sh
. "$ROOT/tools/lib/e2e-server.sh"
APPS="site shop front"
OWN=www.shop.example.com # shop's custom domain, in `moves`
EVERY=1                  # how many seconds from one request for an app to the next
WRONG=0
now() { date +%s; }
say() { printf '%s  %s\n' "$(date +%T)" "$*"; }
weft() { echo "\$ weft $*"; "$BIN/weft" "$@" 2>&1 | sed 's/^/  /'; }
hold() { # <what must hold> <command...>
  local what=$1; shift
  if "$@"; then say "ok: $what"; else say "WRONG: $what"; WRONG=1; fi
}
within() { # <seconds> <command...>: whether it came true by then
  local by=$(($(now) + $1)); shift
  until "$@"; do [ "$(now)" -lt "$by" ] || return 1; sleep 0.2; done
}
throughout() { # <seconds> <command...>: whether it was true all the while
  local by=$(($(now) + $1)); shift
  while [ "$(now)" -lt "$by" ]; do "$@" || return 1; sleep 1; done
}

# ---- the servers, by their number in the stand-in ---------------------------------------------------------------------
in_server() { local n=$1; shift; ip netns exec "weft-$n" "$@"; }
cloud() { curl -s --noproxy '*' -H "Authorization: Bearer e2e-hetzner" "http://127.0.0.1:4702$1"; }
background() { # <server> <name> <command...>: in the server's network, its pid kept
  local n=$1 name=$2; shift 2
  exec ip netns exec "weft-$n" "$@" >> "$E/$name-$n.log" 2>&1 < /dev/null &
  echo $! > "$E/pids/$name-$n"
}
end() { # <server> <name>...
  local n=$1 name; shift
  for name; do kill "$(cat "$E/pids/$name-$n")" 2>/dev/null; done
}
mend() { background "$1" calls node "$ROOT/tools/e2e/relay.mjs" 4700 "$E/4700.sock"; }
cut_off() { end "$1" calls; }
network() { # <server>: its own interface, address and default route
  local n=$1
  ip netns add "weft-$n" && ip link add "wv$n" type veth peer name eth0 netns "weft-$n"
  ip link set "wv$n" master weft-br up
  in_server "$n" sh -c "ip link set lo up; ip address add $NET.$n/24 dev eth0; ip link set eth0 up; ip route add default via $HERE"
}
boot() { # <server>: as its first boot does, by the user data the cloud made it with
  local n=$1 data=$E/data-$1
  mkdir -p "$data" && chmod 0711 "$data"
  (umask 077; cloud "/stand-in/servers/$n/user-data" > "$E/user-data-$n")
  weft_e2e_given "$E/user-data-$n" WEFT_SERVER_ID > "$E/id-$n"
  weft_e2e_put_edge_tool "$E/user-data-$n"
  mend "$n"
  background "$n" orders node "$ROOT/tools/e2e/relay.mjs" 14000 "$E/14000.sock"
  # What weft-edge.path does on a server: the unit's own program, whenever the agent has changed the list.
  # shellcheck disable=SC2016
  background "$n" addresses bash -c 'while sleep 0.5; do "$1" "$2" || true; done' addresses $WEFT_E2E_EDGE_TOOL "$data/edge/addresses"
  (
    WEFT_AGENT_TOKEN=$(weft_e2e_given "$E/user-data-$n" WEFT_AGENT_TOKEN); export WEFT_AGENT_TOKEN
    export WEFT_CONTROL_PLANE=http://127.0.0.1:4700 WEFT_DATA_DIR=$data WEFT_GIT_BASE=file://$E/git WEFT_NODE_DIST='' \
      WEFT_MEMORY_MB=2048 WEFT_RUNTIME=processes WEFT_ROUTER_URL=http://127.0.0.1:80 WEFT_PUBLIC_ADDRESS=$NET.$n \
      WEFT_DISK_FLOOR=${WEFT_DISK_FLOOR:-10} WEFT_ROUTER_LISTEN=0.0.0.0:80 WEFT_ROUTER_TLS_LISTEN=0.0.0.0:443 \
      WEFT_ACME_DIRECTORY=https://localhost:14000/directory WEFT_ACME_ROOT=$E/ca/ca.pem
    WEFT_SERVER_ID=$(cat "$E/id-$n"); export WEFT_SERVER_ID
    umask 022
    background "$n" agent "$BIN/weft-agent"
    background "$n" router "$BIN/weft-router"
  )
}
halt() { # <server>...: all of each at once, its apps too, as when a machine goes
  local n pid cwd all
  for n; do end "$n" agent router addresses calls orders; done
  all=(/proc/[0-9]*)
  while read -r pid cwd; do
    for n; do case "$cwd" in "$E/data-$n"/*) kill -KILL "$pid" 2>/dev/null ;; esac; done
  done < <(weft_e2e_folders "${all[@]#/proc/}")
}
down() {
  local pid n
  for pid in "$E"/pids/*; do [ -f "$pid" ] && kill "$(cat "$pid")" 2>/dev/null; done
  for n in 1 2 3; do ip link del "wv$n" 2>/dev/null; ip netns del "weft-$n" 2>/dev/null; done
  ip link del weft-br 2>/dev/null
  "$ROOT/tools/e2e/down.sh" --wipe
}

# ---- what is asked ----------------------------------------------------------------------------------------------------
address() { cloud /v1/floating_ips | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["floating_ips"][0]["ip"])'; }
routed() { cloud /v1/floating_ips | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["floating_ips"][0]["server"])'; }
routed_to() { [ "$(routed)" = "$1" ]; }
host() { cat "$E/host-$1"; } # <app, or a name of its own>: production's, as `weft projects create` said it
page() { case "$1" in back) echo front ;; "$OWN") echo shop ;; *) echo "$1" ;; esac; } # <the same>: whose page it shows
preview() { echo "main--$(sed 's/[.].*//' "$E/host-$1").preview.$DOMAIN"; } # <app>: main's own, which asks for sign-in
visit() { # <host> <address> <curl's options>...
  local host=$1 at=$2; shift 2
  curl -s --noproxy '*' --max-time 10 --interface $VISITOR --cacert "$E/ca/ca.pem" --resolve "$host:443:$at" "$@" "https://$host/"
}
all_answer() { # at the edge address, each with its own certificate
  local app said bad=0
  for app in $APPS; do
    said=$(visit "$(host "$app")" "$EDGE" -w ' %{http_code}, %{ssl_verify_result}' | tr -d '\n')
    echo "  $app at $EDGE, on server $(routed): $said"
    case "$said" in *"$(page "$app") v1"*" 200, 0") ;; *) bad=1 ;; esac
  done
  return $bad
}
names_at() { # <address>
  local app
  for app in $APPS; do [ "$(node "$ROOT/tools/e2e/resolve.mjs" "$(host "$app")")" = "$1" ] || return 1; done
}
as_it_was() { routed_to "$1" && names_at "$EDGE"; }
online() { # <how many>
  "$BIN/weft" servers list --json | python3 -I -c 'import json, sys
rows = json.load(sys.stdin); sys.exit(sum(r["status"] == "online" for r in rows) != int(sys.argv[1]))' "$1"
}
served_at() { visit "$(host "$1")" "$2" | grep -q "$(page "$1") v1"; } # <app> <address>
started() { # <app> <server>: whether its router has the app, which it serves over HTTP until it has a certificate for it
  case "$(curl -s --noproxy '*' -o /dev/null -w '%{http_code}' -H "Host: $(host "$1")" "http://$NET.$2/")" in 200 | 308) ;; *) return 1 ;; esac
}
all_served() { local app; for app; do served_at "$app" "$EDGE" || return 1; done; } # <app>...
runs_on() { # <app>: the server that has it
  "$BIN/weft" servers list --json | python3 -I -c 'import json, sys
print(next((r["address"].rsplit(".", 1)[1] for r in json.load(sys.stdin) if any(a.split()[0].split("@")[0] == sys.argv[1] for a in r.get("apps", []))), "none"))' "$1"
}
number() { grep -lx "$1" "$E"/id-* | sed 's/.*-//'; } # <a server's id>
step() { local now; now=$(date +%s%N); echo; say "== $1"; echo "${now%??????} $1" >> "$E/steps"; }
told() { # <server>: whether the control plane knows that its router passes for the edge address
  [ "$(psql -qAt "postgres://weft@127.0.0.1:13432/postgres" -c "SELECT count(*) FROM servers WHERE id = '$(cat "$E/id-$1")' AND edge_address = '$EDGE'")" = 1 ]
}

relay() { node "$ROOT/tools/e2e/relay.mjs" "$E/$1.sock" "$1" >> "$E/relay.log" 2>&1 < /dev/null & echo $! > "$E/pids/$1"; } # <port>
authority() { relay 14000; } # the servers' way to it: it runs on while that is cut, as it keeps their accounts in memory
start() { # cut | stop | moves
  down > /dev/null 2>&1
  mkdir -p "$E/pids"
  ip link add weft-br type bridge && ip address add $HERE/24 dev weft-br && ip address add $VISITOR/32 dev weft-br && ip link set weft-br up
  "$ROOT/tools/e2e/repos.sh"
  export WEFT_PLATFORM_DOMAIN=$DOMAIN WEFT_PREVIEWS_DOMAIN=preview.$DOMAIN
  WEFT_E2E_SRV_A=0 WEFT_E2E_ACME=1 WEFT_E2E_ACME_ROUTER=dns:80 \
    WEFT_E2E_UPTIME_VIA=http://$NET.54:80 WEFT_E2E_CLOUD_NET=$NET WEFT_E2E_CLOUD_ROUTES=$E/routes "$ROOT/tools/e2e/up.sh"
  WEFT_TOKEN=$(cat "$E/token"); export WEFT_TOKEN WEFT_API_URL=http://127.0.0.1:4700
  local n app
  relay 4700; authority
  HCLOUD_TOKEN=e2e-hetzner weft clouds connect hetzner --region fsn1 --max-servers 3
  weft clouds scaling hetzner off
  if [ "$1" = moves ]; then # three apps on the first server, one on the second, none on the third
    add 1; for app in $APPS; do create "$app"; done
    add 2; create back; APPS="$APPS back"
    add 3
  else
    for n in 1 2 3; do add $n; done
    for app in $APPS; do create "$app"; done
  fi
  weft servers list
  for app in $APPS; do
    n=$(runs_on "$app"); echo "$app runs on server $n"
    hold "$app answers over HTTPS at its own server" within 90 served_at "$app" "$NET.$n"
  done
}
add() { # <server>: the next one
  weft servers create hetzner; network "$1"; boot "$1"
  within 60 online "$1" || { say "server $1 did not call in"; exit 1; }
}
create() { # <app>
  weft projects create "$1" --repo "acme/$(page "$1")" > "$E/created"; head -2 "$E/created"; weft deploy "$1"
  sed -n 's|.*url  *https://||p' "$E/created" > "$E/host-$1"
  within 120 deployed "$1" || { say "$1 was not deployed"; exit 1; }
}
deployed() { "$BIN/weft" deployments list "$1" --json | grep -q '"status": "ready"'; }

visitor() { # <app, or a name of its own>: asks for it at the edge address from now on
  python3 -I "$ROOT/tools/e2e/ask.py" "https://$EDGE/" "$(host "$1")" $EVERY "$E/asked-$1" "$E/ca/ca.pem" $VISITOR > "$E/said-$1" &
  echo $! > "$E/pids/visitor-$1"
}
one() { # [<the step's number>]: everything as it should be, and a visitor for each app from here on
  step "${1:-1}. edge mode on, all three agents calling"
  weft edge enable --cloud hetzner
  EDGE=$(address); local n app
  A=$(number "$("$BIN/weft" edge --json | sed -n 's/.*"holder": "\(.*\)".*/\1/p')")
  B=$(number "$("$BIN/weft" edge --json | sed -n 's/.*"standby": "\(.*\)".*/\1/p')")
  C=$((6 - A - B)); echo "server $A holds $EDGE, server $B stands by, server $C is the third"
  for n in 1 2 3; do hold "server $n has its part in the edge" within 60 told $n; done
  for n in 1 2 3; do hold "server $n has $EDGE on its interface" within 5 sh -c "ip netns exec weft-$n ip -o address | grep -q '$EDGE/32'"; done
  hold "the names point at it" within 60 names_at "$EDGE"
  for app in $APPS; do visitor "$app"; done
  hold "every app answers" all_answer
  for n in 1 2 3; do echo "  server $n has the certificates of: $(cd "$E/data-$n/certs" 2>/dev/null && echo *.json | sed 's/\.json//g')"; done
  sleep 20
}
summary() { # how each app was answered, step by step: a request missed outside step 5 is WRONG, unless the address's move cut it
  local app asked=""
  for app in $APPS; do kill "$(cat "$E/pids/visitor-$app")"; asked="$asked $app=$(page "$app")"; done
  wait_for_visitors
  echo; say "== a request for each app every $EVERY s, by step"
  # shellcheck disable=SC2086
  python3 -I "$ROOT/tools/lib/edge_requests.py" "$E" $asked || WRONG=1
}
wait_for_visitors() { local app; for app in $APPS; do tail --pid="$(cat "$E/pids/visitor-$app")" -f /dev/null; done; }
moved() { # as soon as the third has it: the first request for each app
  hold "the third server takes the address" within "$1" routed_to "$C"
}

cut() {
  one
  step "2. the agents of the holder and the standby are cut off, their routers run on"
  cut_off "$A"; cut_off "$B"
  hold "for four minutes the address does not move and the names point at it" throughout 240 as_it_was "$A"
  hold "all three answer" all_answer
  step "3. they stay cut off, and the third is cut off as soon as it has the address"
  moved 180; cut_off "$C"
  hold "all three answer, from the first request after the move" all_answer
  weft edge
  for app in $APPS; do hold "$app's preview refuses a visitor who is not signed in, 401" refused "$app"; done
  hold "for six minutes, all three agents cut off, the address stays there and the names point at it" throughout 360 as_it_was "$C"
  hold "all three answer" all_answer
  step "4. all three agents are back"
  mend "$A"; mend "$B"; mend "$C"
  hold "all three are online" within 60 online 3
  hold "for two minutes nothing moves" throughout 120 as_it_was "$C"
  hold "all three answer" all_answer
  for app in $APPS; do hold "$app's access log shows that refusal, and the visitor's own address" seen "$app"; done
  weft edge; weft activity
}
refused() { # <app>: whether its preview, asked at the edge address, says 401
  local code; code=$(visit "$(preview "$1")" "$EDGE" -o /dev/null -w '%{http_code}')
  echo "  $(preview "$1"): $code"; [ "$code" = 401 ]
}
seen() { "$BIN/weft" logs "$1" --lines 1000 | grep -F "refused a request with no session or token from $VISITOR at "; } # <app>

halted() {
  one
  local own=none others="" app
  for app in $APPS; do if [ "$(runs_on "$app")" = "$C" ]; then own=$app; else others="$others $app"; fi; done
  step "5. the holder's and the standby's agents and routers stop together"
  halt "$A" "$B"
  moved 180; echo "  $own runs on server $C: $(visit "$(host "$own")" "$EDGE")"
  hold "$own answers, from the first request after the move" served_at "$own" "$EDGE"
  for app in $others; do hold "failover has started $app on server $C" within 180 started "$app" "$C"; done
  # shellcheck disable=SC2086
  hold "both answer over HTTPS within 20 seconds of running where the address is (issue 477)" within 20 all_served $others
  for app in $others; do hold "$app answers over HTTPS in the end" within 600 served_at "$app" "$EDGE"; done
  sleep 20
  hold "all three answer" all_answer
  weft servers list; weft edge; weft activity
}

# ---- apps that move (flow 214) ----------------------------------------------------------------------------------------
moving() { # each move that is not over: its app, from where to where, and how far it is
  "$BIN/weft" servers list --json | python3 -I -c 'import json, sys
rows = json.load(sys.stdin); number = {r["id"]: r["address"].rsplit(".", 1)[1] for r in rows}
print("; ".join(sorted({"%s from %s to %s: %s" % (m["app"], number[m["from"]], number[m["to"]], m["phase"]) for r in rows for m in r.get("moving", [])})))'
}
places() { local app said=""; for app in $APPS; do [ "$app" = $OWN ] || said="$said$app $(runs_on "$app"), "; done; echo "${said%, }"; }
on() { local app; for app in $APPS; do [ "$app" = $OWN ] || [ "$(runs_on "$app")" != "$1" ] || echo "$app"; done; } # <server>: its apps
over() { # whether no app is moving, and says each thing that has changed since it was last asked
  local at; at=$(moving); [ "$at" = "$SAID" ] || say "moving: ${at:-nothing more}"; SAID=$at; [ -z "$at" ]
}
began() { ! over; }
has_none() { [ ! -e "$E/data-$1/certs/$(host "$2").json" ]; } # <server> <app>: whether it has no certificate for the app
lacks() { local on=$1 app; shift; for app; do hold "server $on has no certificate for $app" has_none "$on" "$app"; done; } # <server> <app>...
drained() { weft servers drain "$(cat "$E/id-$1")"; } # <server>
all_on() { local to=$1 app; shift; for app; do [ "$(runs_on "$app")" = "$to" ] || return 1; done; } # <server> <app>...
arrive() { # <server> <seconds> <app>...: the apps move there, each until the server it left forwards no more
  local to=$1 by=$2; shift 2
  hold "a move has begun" within 120 began
  hold "$* moved to server $to, and every move is over" within "$by" eval "over && all_on $to $*"
  say "$(places); the address is at server $(routed)"
  hold "every name answers" all_answer
}
custom_domain() { # shop's, by a CNAME to its name, as its owner makes it
  echo $OWN > "$E/host-$OWN"
  curl -s --noproxy '*' -o /dev/null -d "{\"name\": \"$OWN\", \"cname\": \"$(host shop)\"}" http://127.0.0.1:4708/_stand-in/records
  weft domains add shop $OWN
  hold "$OWN answers over HTTPS" within 120 served_at $OWN "$EDGE"
  visitor $OWN; APPS="$APPS $OWN"
}
moves() { # [1]: the first move alone
  local of
  EVERY=0.5 SAID=""
  one 0
  custom_domain; sleep 20
  say "$(places)"
  hold "the empty server, 3, holds the address" [ "$A" = 3 ]
  step "1. the autoscaler moves an app onto the holder, to even the servers out"
  weft clouds scaling hetzner on
  hold "a move has begun" within 120 began
  of=$(moving); of=${of%% *}; weft clouds scaling hetzner off
  lacks "$A" "$of"
  arrive "$A" 1500 "$of"
  [ "${1:-}" != 1 ] || return
  step "2. a person drains the holder, server $A, and the app moves to a third server"
  lacks "$B" "$of"; drained "$A"
  arrive "$B" 1500 "$of"
  hold "server $B has the address now" routed_to "$B"
  step "3. server $C is drained, and its apps move to server $A, neither of which has the address"
  weft servers undrain "$(cat "$E/id-$A")"
  of=$(on "$C" | xargs)
  # shellcheck disable=SC2086
  lacks "$A" $of
  drained "$C"
  # shellcheck disable=SC2086
  arrive "$A" 2400 $of
  hold "server $B has the address still" routed_to "$B"
  step "4. the authority cannot be reached for ten minutes, and server $A's apps move to the holder, server $B"
  kill "$(cat "$E/pids/14000")"; local back=$(($(now) + 600))
  # shellcheck disable=SC2086
  lacks "$B" $of
  drained "$A"
  while [ "$(now)" -lt $back ]; do over; sleep 1; done
  say "$(places)"
  # shellcheck disable=SC2086
  hold "$of moved to server $B" all_on "$B" $of
  # shellcheck disable=SC2086
  lacks "$B" $of
  hold "every name answers" all_answer
  authority; say "the authority can be reached again"
  # shellcheck disable=SC2086
  arrive "$B" 3000 $of
  weft servers list; weft edge; weft activity
}

# ---- a view of the machine of its own ---------------------------------------------------------------------------------
own_view() { # <argument>...: runs this script in one: networks, processes, shared memory and mounts, all gone with its first program
  local kinds=(--net --mount --pid --ipc --fork --mount-proc --kill-child --propagation private) why
  why=$(unshare "${kinds[@]}" true 2>&1) || { no_view "$why"; exit 2; }
  # The first program there takes no signal but this from outside, and `unshare` none at all while it waits for it.
  trap 'for view in $(jobs -p); do pkill -KILL -P "$view" || kill -KILL "$view"; wait "$view"; done 2>/dev/null' EXIT
  # `unshare` complains of itself when what it waits for is killed: only the script there says its errors.
  WEFT_E2E_OWN_VIEW=1 unshare "${kinds[@]}" "$ROOT/tools/e2e/edge.sh" "$@" 3>&2 2>/dev/null &
  wait $!; exit
}
no_view() { echo "tools/e2e/edge.sh makes a view of the machine of its own, and cannot here, so nothing was started: $1"; } # <why>
furnish() { # what is this run's alone there: /tmp but for the programs, /dev/shm, and the folders the loop below names
  local keep=("$ROOT") held=() programs at one
  programs=$(readlink -f "$BIN") && case $programs in "$ROOT"/*) ;; /tmp/*) [ ! -d "$programs" ] || keep+=("$programs") ;; esac
  # Held open, they are still there to be mounted once the new /tmp is over them.
  for at in "${!keep[@]}"; do exec {one}<"${keep[at]}" && held[at]=$one || return; done
  mount -t tmpfs tmpfs /dev/shm && mount -t tmpfs -o mode=1777 tmpfs /tmp || return
  for at in "${!keep[@]}"; do
    case ${keep[at]} in /tmp/*) mkdir -p "${keep[at]}" && mount -c --bind "/proc/self/fd/${held[at]}" "${keep[at]}" || return ;; esac
    one=${held[at]}; exec {one}<&-
  done
  # The networks' names, the edge's program, and the units an agent of root's writes to. The folder may not be there, and
  # nothing is to be made on the machine: what is beside it shows through.
  for at in /run/netns /usr/local/lib/weft /etc/systemd/system; do
    [ -d "${at%/*}" ] || continue
    one=/tmp/.view$at; mkdir -p "$one/upper" "$one/work" &&
      mount -t overlay -o "lowerdir=${at%/*},upperdir=$one/upper,workdir=$one/work" overlay "${at%/*}" &&
      mkdir -p "$at" && mount -t tmpfs -o mode=0755 tmpfs "$at" || return
  done
  ip link set lo up
}

case "${1:-}" in
  cut | stop | moves) ;;
  down) down; exit ;;
  *) sed -n '2,20s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
[ "$(id -u)" = 0 ] || { echo "tools/e2e/edge.sh needs root: it makes networks for the servers"; exit 2; }
trap 'exit 143' INT TERM
if [ "${KEEP:-0}" != 1 ]; then
  [ "$$ ${WEFT_E2E_OWN_VIEW:-}" = "1 1" ] || { ROOT=$(cd "$ROOT" && pwd -P); own_view "$@"; }
  exec 2>&3 3>&-
  unset WEFT_E2E_OWN_VIEW TMPDIR
  # The machine's own settings for git may name a program in its /tmp, as a cloud session's do to sign commits.
  export WEFT_E2E=/tmp/weft-e2e GIT_CONFIG_GLOBAL=/dev/null; E=$WEFT_E2E
  why=$( (furnish) 2>&1) || { no_view "$why"; exit 2; }
fi
start "$1"
case "$1" in cut) cut ;; stop) halted ;; moves) moves "${2:-}" ;; esac
summary
[ $WRONG = 0 ] && echo "everything held" || echo "something did not hold: see WRONG above"
exit $WRONG
