#!/bin/bash
# Every app stays reachable while the edge address moves (decision 0086; docs/e2e.md, flow 200): tools/e2e/up.sh's stack
# without srv_a, and three servers made in the Hetzner stand-in, each this build's agent and router in a network of its
# own, with one app on each and its certificate from the ACME stand-in. A visitor asks each app every second at the edge
# address, which this machine routes to the server the stand-in says holds it.
#
#   tools/e2e/edge.sh cut    # the agents of the holder and the standby are cut off, then the third's as it takes over
#   tools/e2e/edge.sh stop   # the holder and the standby stop altogether
#
# Each starts from nothing, prints each command and what came back, says how long each app was not answered, and exits 1
# if something that must hold did not. `cut` takes about fourteen minutes, `stop` about four: the waits are Weft's own.
# As root, with iproute2 and Postgres; it wipes $WEFT_E2E first and stops what it started. KEEP=1 leaves it all up, and
# `tools/e2e/edge.sh down` then stops it. 95.217.0.0/24 is this machine's own meanwhile: Weft asks no router at an
# address that is not public (decision 0177), so the servers have addresses that look it.
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
export WEFT_E2E=${WEFT_E2E:-/tmp/weft-e2e}
E=$WEFT_E2E; BIN=$ROOT/target/${WEFT_E2E_PROFILE:-debug}
NET=95.217.0; HERE=$NET.250; VISITOR=$NET.251; DOMAIN=apps.example; TOOL=/usr/local/lib/weft/edge-addresses
APPS="site shop front"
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
  sed -n 's/^WEFT_SERVER_ID=//p' "$E/user-data-$n" | head -1 > "$E/id-$n"
  [ -x $TOOL ] || { mkdir -p "${TOOL%/*}" && touch "$E/tool-made" &&
    sed -n "/^cat > ${TOOL//\//\\/} <<'WEFT_EDGE'/,/^WEFT_EDGE/p" "$E/user-data-$n" | sed '1d;$d' > $TOOL && chmod 0755 $TOOL; }
  mend "$n"
  background "$n" orders node "$ROOT/tools/e2e/relay.mjs" 14000 "$E/14000.sock"
  # What weft-edge.path does on a server: the unit's own program, whenever the agent has changed the list.
  # shellcheck disable=SC2016
  background "$n" addresses bash -c 'while sleep 0.5; do "$1" "$2" || true; done' addresses $TOOL "$data/edge/addresses"
  (
    WEFT_AGENT_TOKEN=$(sed -n 's/^WEFT_AGENT_TOKEN=//p' "$E/user-data-$n" | head -1); export WEFT_AGENT_TOKEN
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
  local n proc
  for n; do end "$n" agent router addresses calls orders; done
  for proc in /proc/[0-9]*; do
    for n; do case "$(readlink "$proc/cwd")" in "$E/data-$n"/*) kill -KILL "${proc#/proc/}" 2>/dev/null ;; esac; done
  done
}
down() {
  local pid n
  for pid in "$E"/pids/*; do [ -f "$pid" ] && kill "$(cat "$pid")" 2>/dev/null; done
  [ -e "$E/tool-made" ] && rm -f $TOOL && rmdir "${TOOL%/*}" 2>/dev/null
  for n in 1 2 3; do ip link del "wv$n" 2>/dev/null; ip netns del "weft-$n" 2>/dev/null; done
  ip link del weft-br 2>/dev/null
  "$ROOT/tools/e2e/down.sh" --wipe
}

# ---- what is asked ----------------------------------------------------------------------------------------------------
address() { cloud /v1/floating_ips | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["floating_ips"][0]["ip"])'; }
routed() { cloud /v1/floating_ips | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["floating_ips"][0]["server"])'; }
routed_to() { [ "$(routed)" = "$1" ]; }
host() { cat "$E/host-$1"; } # <app>: production's, as `weft projects create` said it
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
    case "$said" in *"$app v1"*" 200, 0") ;; *) bad=1 ;; esac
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
served_at() { visit "$(host "$1")" "$2" | grep -q "$1 v1"; } # <app> <address>
started() { # <app> <server>: whether its router has the app, which it serves over HTTP until it has a certificate for it
  case "$(curl -s --noproxy '*' -o /dev/null -w '%{http_code}' -H "Host: $(host "$1")" "http://$NET.$2/")" in 200 | 308) ;; *) return 1 ;; esac
}
all_served() { local app; for app; do served_at "$app" "$EDGE" || return 1; done; } # <app>...
runs_on() { # <app>: the server that has it
  "$BIN/weft" servers list --json | python3 -I -c 'import json, sys
print(next((r["address"].rsplit(".", 1)[1] for r in json.load(sys.stdin) if any(a.split()[0].split("@")[0] == sys.argv[1] for a in r["apps"])), "none"))' "$1"
}
number() { grep -lx "$1" "$E"/id-* | sed 's/.*-//'; } # <a server's id>
step() { echo; say "== $1"; echo "$(date +%s%3N) $1" >> "$E/steps"; }
told() { # <server>: whether the control plane knows that its router passes for the edge address
  [ "$(psql -qAt "postgres://weft@127.0.0.1:55432/postgres" -c "SELECT count(*) FROM servers WHERE id = '$(cat "$E/id-$1")' AND edge_address = '$EDGE'")" = 1 ]
}

start() {
  down > /dev/null 2>&1
  mkdir -p "$E/pids"
  ip link add weft-br type bridge && ip address add $HERE/24 dev weft-br && ip address add $VISITOR/32 dev weft-br && ip link set weft-br up
  "$ROOT/tools/e2e/repos.sh"
  export WEFT_PLATFORM_DOMAIN=$DOMAIN WEFT_PREVIEWS_DOMAIN=preview.$DOMAIN
  WEFT_E2E_SRV_A=0 WEFT_E2E_ACME=1 WEFT_E2E_ACME_ROUTER=dns:80 \
    WEFT_E2E_UPTIME_VIA=http://$NET.54:80 WEFT_E2E_CLOUD_NET=$NET WEFT_E2E_CLOUD_ROUTES=1 "$ROOT/tools/e2e/up.sh"
  WEFT_TOKEN=$(cat "$E/token"); export WEFT_TOKEN WEFT_API_URL=http://127.0.0.1:4700
  local port n app
  for port in 4700 14000; do
    node "$ROOT/tools/e2e/relay.mjs" "$E/$port.sock" "$port" >> "$E/relay.log" 2>&1 < /dev/null & echo $! > "$E/pids/$port"
  done
  HCLOUD_TOKEN=e2e-hetzner weft clouds connect hetzner --region fsn1 --max-servers 3
  weft clouds scaling hetzner off
  for n in 1 2 3; do weft servers create hetzner; network $n; boot $n; done
  within 60 online 3 || { say "the servers did not call in"; exit 1; }
  for app in $APPS; do
    weft projects create "$app" --repo "acme/$app" | tee "$E/created" | head -2; weft deploy "$app"
    sed -n 's|.*url  *https://||p' "$E/created" > "$E/host-$app"
    within 120 deployed "$app" || { say "$app was not deployed"; exit 1; }
  done
  weft servers list
  for app in $APPS; do
    n=$(runs_on "$app"); echo "$app runs on server $n"
    hold "$app answers over HTTPS at its own server" within 90 served_at "$app" "$NET.$n"
  done
}
deployed() { "$BIN/weft" deployments list "$1" --json | grep -q '"status": "ready"'; }

one() { # everything as it should be, and a visitor who asks every second from here on
  step "1. edge mode on, all three agents calling"
  weft edge enable --cloud hetzner
  EDGE=$(address); local n app
  A=$(number "$("$BIN/weft" edge --json | sed -n 's/.*"holder": "\(.*\)".*/\1/p')")
  B=$(number "$("$BIN/weft" edge --json | sed -n 's/.*"standby": "\(.*\)".*/\1/p')")
  C=$((6 - A - B)); echo "server $A holds $EDGE, server $B stands by, server $C is the third"
  for n in 1 2 3; do hold "server $n has its part in the edge" within 60 told $n; done
  for n in 1 2 3; do hold "server $n has $EDGE on its interface" within 5 sh -c "ip netns exec weft-$n ip -o address | grep -q '$EDGE/32'"; done
  hold "the names point at it" within 60 names_at "$EDGE"
  for app in $APPS; do
    python3 -I "$ROOT/tools/e2e/ask.py" "https://$EDGE/" "$(host "$app")" 1 "$E/asked-$app" "$E/ca/ca.pem" $VISITOR > "$E/said-$app" &
    echo $! > "$E/pids/visitor-$app"
  done
  hold "all three answer" all_answer
  for n in 1 2 3; do echo "  server $n has the certificates of: $(cd "$E/data-$n/certs" && echo *.json | sed 's/\.json//g')"; done
  sleep 20
}
summary() { # how each app was answered, step by step
  local app
  for app in $APPS; do kill "$(cat "$E/pids/visitor-$app")"; done
  wait_for_visitors
  echo; say "== a request for each app every second, by step"
  python3 -I - "$E" $APPS <<'P'
import sys
folder, *apps = sys.argv[1:]
steps = [(int(at), title.strip()) for at, title in (line.split(" ", 1) for line in open(f"{folder}/steps"))]
for i, (begun, title) in enumerate(steps):
    ended = steps[i + 1][0] if i + 1 < len(steps) else float("inf")
    print(f"  {title}")
    for app in apps:
        rows = [line.rstrip("\n").split(" ", 2) for line in open(f"{folder}/asked-{app}")]
        rows = [(int(at), int(took), said) for at, took, said in rows if begun <= int(at) < ended]
        missed = [row for row in rows if not row[2].startswith("200 ")]
        line = f"    {app}: {len(rows) - len(missed)} of {len(rows)} answered 200"
        if rows:
            line += f", the slowest in {max(took for _, took, _ in rows)} ms"
        if missed:
            after = [at for at, _, said in rows if at > missed[-1][0]]
            until = f"to {(after[0] - begun) / 1000:.0f} s" if after else "to its end"
            line += f"; not from {(missed[0][0] - begun) / 1000:.0f} s {until}: " + "; ".join(sorted({said for _, _, said in missed}))
        print(line)
P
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
  for app in $APPS; do echo "  $(preview "$app"): $(visit "$(preview "$app")" "$EDGE" -o /dev/null -w '%{http_code}')"; done
  hold "for six minutes, all three agents cut off, the address stays there and the names point at it" throughout 360 as_it_was "$C"
  hold "all three answer" all_answer
  step "4. all three agents are back"
  mend "$A"; mend "$B"; mend "$C"
  hold "all three are online" within 60 online 3
  hold "for two minutes nothing moves" throughout 120 as_it_was "$C"
  hold "all three answer" all_answer
  for app in $APPS; do hold "$app's access log shows the visitor, $VISITOR" seen "$app"; done
  weft edge; weft activity
}
seen() { "$BIN/weft" logs "$1" --lines 1000 | grep "$VISITOR"; }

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

case "${1:-}" in
  cut | stop) ;;
  down) down; exit ;;
  *) sed -n '2,17s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
[ "${KEEP:-0}" = 1 ] || trap down EXIT
trap 'exit 143' INT TERM
start
if [ "$1" = cut ]; then cut; else halted; fi
summary
[ $WRONG = 0 ] && echo "everything held" || echo "something did not hold: see WRONG above"
exit $WRONG
