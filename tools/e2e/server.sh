#!/bin/bash
# Another server in the stack tools/e2e/up.sh started: an agent and a router of this tree, with all that such a server needs.
#
#   tools/e2e/server.sh start b   # srv_b, at 127.0.0.2:8080; c is srv_c, at 127.0.0.3, and so on to z
#   tools/e2e/server.sh start 1   # the server with number 1 in the Hetzner stand-in, at 127.0.1.1:8080, with the id and the
#                                 # token `weft servers create hetzner` made it with
#   tools/e2e/server.sh stop b    # its agent, its router and its apps, and no other server's; down.sh stops them all
#   tools/e2e/server.sh runc b exec <container> <command>   # in a container of srv_b, whether its agent runs or not. All
#                                 # after the server's name goes to runc: `runc b list` names them. srv_a is a here
#
# It comes back once `weft servers list` says the server is online, and ends in 1 when that takes over 30 seconds. `start` on
# one that runs starts its agent and its router again, and leaves its apps running. Its data is in $WEFT_E2E/data-b, what it
# says in agent-b.log and router-b.log beside that. up.sh stops these servers too: start them again after it.
#
# What a caller may set:
#   WEFT_E2E_HTTPS=1         HTTPS on :8443 too, and WEFT_E2E_ACME=1 the ACME stand-in, as tools/e2e/router.sh has it
#   WEFT_E2E_ROUTER_PORT=80  port 80, and 443, for a stack without srv_a (WEFT_E2E_SRV_A=0): a router sends a request on to
#                            the port it listens on itself, so all servers of a stack have the same one
#   WEFT_RUNTIME=processes   how it runs apps; `containers` where this machine can (runc)
#   WEFT_MEMORY_MB=2048      what it says it has, and WEFT_CPUS, which is this machine's unless set
#   WEFT_GIT_BASE            where it takes repositories from: the GitHub stand-in
#   WEFT_E2E_PROXY=1         keeps HTTP_PROXY, HTTPS_PROXY and ALL_PROXY for a build that needs them (npm, a git host outside)
#   HCLOUD_TOKEN             the account a number is looked up in: e2e-hetzner
#   WEFT_TOKEN               for a number, a token of the team whose server it is: the operator's. Another team's is refused
# Any other variable of the agent's or the router's is handed on as it is.
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# By its real path, which is how the kernel names the folder an app runs in.
E=$(realpath -m "${WEFT_E2E:-/tmp/weft-e2e}")
BIN=$ROOT/target/${WEFT_E2E_PROFILE:-debug}
API=http://127.0.0.1:4700 CLOUD=http://127.0.0.1:4702 CGROUPS=/sys/fs/cgroup
WAIT=30
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
# shellcheck source=tools/lib/e2e-server.sh
. "$ROOT/tools/lib/e2e-server.sh"
usage() { sed -n '2,/^set -u/s/^# \{0,1\}//p' "$0"; exit 2; }
refuse() { echo "Not started: $1" >&2; exit 1; }

if [ "${1:-}" = runc ]; then [ $# -gt 2 ] || usage; else [ $# = 2 ] || usage; fi
NAME=$2
case $NAME in
  a) [ "$1" = runc ] || { echo "srv_a is the server up.sh starts, and tools/e2e/router.sh its router; this script starts the others" >&2; exit 2; } ;;
  [b-z]) ID=srv_$NAME ADDRESS=127.0.0.$(($(printf %d "'$NAME") - 96)) ;;
  [1-9] | [1-9][0-9] | 1[0-9][0-9] | 2[0-4][0-9]) ID="" ADDRESS=127.0.1.$NAME ;;
  *) usage ;;
esac
DATA=$E/data-$NAME GIVEN=$E/user-data-$NAME

if [ "$1" = runc ]; then
  shift 2
  [ -n "$(ls -A "$DATA/containers/state" 2>/dev/null)" ] ||
    { echo "Server $NAME has no containers: there is none in $DATA/containers/state" >&2; exit 1; }
  weft_e2e_runc "$DATA" "$@"
  exit
fi
if [ "$1" = stop ]; then
  weft_e2e_stop_server "$DATA"
  signal=TERM
  for i in $(seq 1 50); do
    weft_e2e_stop_apps "$DATA" $signal || break
    [ "$i" -lt 25 ] || signal=KILL
    sleep 0.2
  done
  weft_e2e_remove_cgroups "$E/cgroups-$NAME"
  rm -f "$GIVEN"
  left=$(runc --root "$DATA/containers/state" list -q 2>/dev/null)
  [ -z "$left" ] || { echo "Not all stopped: runc could not delete ${left//$'\n'/, }, and says why above" >&2; exit 1; }
  echo "stopped: server $NAME, its agent, router and apps; its data stays in $DATA"
  exit 0
fi
[ "$1" = start ] || usage

PORT=${WEFT_E2E_ROUTER_PORT:-8080}
case $PORT in
  8080) TLS=8443 ;;
  80) TLS=443 ;;
  *) refuse "WEFT_E2E_ROUTER_PORT is 8080 or 80, not \`$PORT\`" ;;
esac
for program in agent router; do
  [ -x "$BIN/weft-$program" ] || refuse "there is no $BIN/weft-$program. Next: cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli"
done
curl -fs --noproxy '*' --max-time 5 -o /dev/null $API/healthz && [ -s "$E/token" ] ||
  refuse "no control plane answers at $API with its token in $E. Next: tools/e2e/up.sh"
cd "$E" || exit 1

# A proxy to the internet refuses to call this machine's own addresses, as the agent does all day.
if [ "${WEFT_E2E_PROXY:-0}" = 1 ]; then
  NO_PROXY="${NO_PROXY:-${no_proxy:-}},127.0.0.1,localhost,$ADDRESS"
  export NO_PROXY=${NO_PROXY#,}; export no_proxy=$NO_PROXY
else
  unset HTTP_PROXY HTTPS_PROXY ALL_PROXY http_proxy https_proxy all_proxy
fi

# ---- who it is ---------------------------------------------------------------------------------------------------------
: >"server-$NAME.log"
weft() { WEFT_API_URL=$API WEFT_TOKEN=$ASKS "$BIN/weft" "$@" 2>>"$E/server-$NAME.log"; }
if [ -n "$ID" ]; then
  ASKS=$(cat token) KEY=$(cat agent-token)
else
  # It holds the agent's token. No file of before, which others may be let read, is written into.
  rm -f "$GIVEN"
  answer=$(umask 077; curl -s --noproxy '*' --max-time 10 -o "$GIVEN" -w '%{http_code}' \
    -H @<(printf 'Authorization: Bearer %s\n' "${HCLOUD_TOKEN:-e2e-hetzner}") "$CLOUD/stand-in/servers/$NAME/user-data")
  if [ "$answer" != 200 ]; then
    rm -f "$GIVEN"
    case $answer in
      404) refuse "the Hetzner stand-in has no server $NAME in this account (HCLOUD_TOKEN says which, e2e-hetzner unless set). Next: \`\$W servers create hetzner\`, and $E/cloud.json has the numbers" ;;
      401) refuse "the Hetzner stand-in does not take this HCLOUD_TOKEN" ;;
      *) refuse "the cloud stand-in does not answer at $CLOUD ($answer). Next: tools/e2e/up.sh" ;;
    esac
  fi
  ID=$(weft_e2e_given "$GIVEN" WEFT_SERVER_ID) KEY=$(weft_e2e_given "$GIVEN" WEFT_AGENT_TOKEN)
  [ -n "$ID" ] && [ -n "$KEY" ] || refuse "the user data of server $NAME, in $GIVEN, names no server and token"
  ASKS=${WEFT_TOKEN:-$(cat token)}
  # Only its own team's list ever names it, and that from the moment it is made: another's would be waited for in vain.
  listed=$(weft servers list --json) || {
    rm -f "$GIVEN"
    refuse "the control plane does not list the servers of the team whose token this asks with (WEFT_TOKEN, the operator's unless set). \`weft servers list\` says: $(cat "server-$NAME.log")"
  }
  grep -qF "\"$ID\"" <<<"$listed" || {
    rm -f "$GIVEN"
    refuse "$ID is another team's server, not one of the team whose token this asks with (WEFT_TOKEN, the operator's unless set). Next, with HCLOUD_TOKEN as it is now: WEFT_TOKEN=<a token of the team that made it> $0 start $NAME"
  }
  weft_e2e_put_edge_tool "$GIVEN" ||
    echo "Edge mode will refuse this server: there is no $WEFT_E2E_EDGE_TOOL, and it could not be put there (that takes root)"
fi

# ---- its programs ------------------------------------------------------------------------------------------------------
# On cgroup v1 it has cgroups of its own, in place of this machine's in a view that is its alone: two agents that ran one
# deployment in containers would else make one cgroup between them, which runc refuses (`cgroupsOf` in tools/walk/team.mjs).
# In every hierarchy, systemd's and v2's too: runc cannot delete a container while another's processes are in one it had.
VIEW=()
own_cgroups() {
  local at own
  [ ! -e $CGROUPS/cgroup.controllers ] || return 0
  for at in $CGROUPS/*; do
    [ ! -L "$at" ] && [ -w "$at/cgroup.procs" ] || continue
    own=$at/weft-e2e-$NAME
    grep -qxsF "$own" "$E/cgroups-$NAME" || echo "$own" >>"$E/cgroups-$NAME"
    mkdir -p "$own" || return 1
    if [ -e "$at/cpuset.cpus" ]; then
      cat "$at/cpuset.cpus" >"$own/cpuset.cpus" && cat "$at/cpuset.mems" >"$own/cpuset.mems" || return 1
    fi
  done
  weft_e2e_view "$DATA"
}
run() { # <agent|router>
  (umask 077 && : >>"$E/$1-$NAME.log")
  (umask 022 && exec nohup ${VIEW[@]+"${VIEW[@]}"} "$BIN/weft-$1") >>"$E/$1-$NAME.log" 2>&1 </dev/null &
  # Each of these becomes the next, so this is the program's own.
  echo $! >"$E/$1-$NAME.pid"
}
weft_e2e_stop_server "$DATA"
# Another program there would answer in the router's place, and pass for it.
ports=$PORT; [ "${WEFT_E2E_HTTPS:-0}" = 1 ] || [ "${WEFT_E2E_ACME:-0}" = 1 ] && ports+=" $TLS"
for port in $ports; do
  ! (exec 3<>"/dev/tcp/$ADDRESS/$port") 2>/dev/null ||
    refuse "something else listens on $ADDRESS:$port, where its router goes. Next: stop that; \`ss -ltnp\` as root names it"
done
mkdir -p "$DATA" && chmod 0711 "$DATA" || exit 1
[ "${WEFT_RUNTIME:-processes}" = processes ] || weft_e2e_open_tun
# In milliseconds, and not by `%3N`: Ubuntu 26.04's date prints 7 of them as 700.
since=$(date +%s%N) began=$SECONDS
since=${since%??????}
# Where in each log this start begins.
said() { stat -c %s "$E/$1-$NAME.log" 2>/dev/null || echo 0; }
declare -A from=([agent]=$(said agent) [router]=$(said router))
(
  # Whoever has sourced env.sh has the operator's token, which is none of a server's business.
  unset WEFT_TOKEN
  export WEFT_DATA_DIR=$DATA
  (
    export WEFT_ROUTER_LISTEN=$ADDRESS:$PORT
    weft_e2e_https "$ADDRESS:$TLS"
    run router
  )
  own_cgroups || {
    echo "It has no cgroups of its own: it and another server cannot run one deployment in containers"
    # `stop` takes that file for the sign that its containers were made in them.
    weft_e2e_remove_cgroups "$E/cgroups-$NAME"; VIEW=()
  }
  export WEFT_CONTROL_PLANE=$API WEFT_SERVER_ID=$ID WEFT_AGENT_TOKEN=$KEY WEFT_PUBLIC_ADDRESS=$ADDRESS \
    WEFT_ROUTER_URL=http://$ADDRESS:$PORT WEFT_RUNTIME=${WEFT_RUNTIME:-processes} WEFT_MEMORY_MB=${WEFT_MEMORY_MB:-2048} \
    WEFT_GIT_BASE=${WEFT_GIT_BASE:-http://127.0.0.1:4701}
  run agent
)

# ---- until it is there -------------------------------------------------------------------------------------------------
# Online, and called since then (milliseconds): the agent before it passes for online for a minute.
online() {
  weft servers list --json | python3 -I -c 'import json, sys
sys.exit(not any(s["id"] == sys.argv[1] and s["status"] == "online" and s["last_seen"] >= int(sys.argv[2]) for s in json.load(sys.stdin)))' "$ID" "$since"
} 2>/dev/null
# Whether it has ended, one nobody has waited for yet too (Z). A slow machine is no end, and neither is a command line that
# reads empty, as it does for a moment in every `exec`.
ended() {
  local pid
  pid=$(cat "$E/agent-$NAME.pid")
  [ ! -e "/proc/$pid" ] || [ "$(cut -d' ' -f3 "/proc/$pid/stat" 2>/dev/null)" = Z ]
}
serves() { curl -s --noproxy '*' --max-time 5 -o /dev/null "http://$ADDRESS:$PORT/"; }
gave_up() { # <agent|router> <what happened>
  tail -c "+$((from[$1] + 1))" "$E/$1-$NAME.log" | tail -n 25 >&2
  [ "$1" = router ] || tail -n 3 "$E/server-$NAME.log" >&2
  refuse "$2. The end of its log stands above, all of it is in $E/$1-$NAME.log. Next: put it right and run this again, or \`$0 stop $NAME\`"
}
until online; do
  [ $((SECONDS - began)) -lt $WAIT ] || gave_up agent "$ID did not come online within $WAIT seconds"
  ! ended || gave_up agent "the agent of $ID ended"
  sleep 0.3
done
until serves; do
  [ $((SECONDS - began)) -lt $WAIT ] || gave_up router "$ID is online, and its router does not answer at $ADDRESS:$PORT"
  sleep 0.3
done
if [ -f "$GIVEN" ] && weft clouds list --json | python3 -I -c 'import json, sys
sys.exit(not any(c["provider"] == "hetzner" and c["scaling"] == "on" for c in json.load(sys.stdin)))' 2>/dev/null; then
  echo "Its account scales by itself, which removes a server that stays idle. To keep it: \`\$W clouds scaling hetzner off\`"
fi
https=""; [ "${WEFT_E2E_HTTPS:-0}" = 1 ] || [ "${WEFT_E2E_ACME:-0}" = 1 ] && https=" and :$TLS"
inside=""; [ "${WEFT_RUNTIME:-processes}" != containers ] ||
  inside=". In a container of its apps: $0 runc $NAME exec <container> <command>, and $0 runc $NAME list names them"
echo "up: $ID, its router at $ADDRESS:$PORT$https. Its logs: $E/agent-$NAME.log and router-$NAME.log. To stop it: $0 stop $NAME$inside"
