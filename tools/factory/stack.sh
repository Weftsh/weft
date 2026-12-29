#!/usr/bin/env bash
help() {
  cat <<'HELP'
Takes a machine to a running test stack (tools/e2e/), to use a change by hand.

  stack.sh up              install what is missing, build the programs and the dashboard, and start them on an empty
                           database, with the repositories of tools/e2e/repos.sh. It comes back when the control plane
                           answers and the agent is online
  stack.sh up --keep-data  the same on the database, the keys and the repositories that are there. A stack that runs has
                           its programs replaced. For a migration: `up` on main, check out the change, then this
  stack.sh down            stop the programs, the stand-ins and the apps. Postgres goes on, with its data

Run it as root, anywhere in the checkout whose programs it is to start, and in the background: a first build takes
minutes. What tools/e2e/up.sh reads from the environment (WEFT_E2E_HTTPS=1, for example) it reads here too. With
WEFT_E2E_SRV_A=0 it starts no agent and no router, for a flow that starts its own servers, and is up once the control
plane answers. The agent says it has 65536 MB, so a walk never fills it, and a new project goes to the server with the
most free memory. To try a full server, or a second one that new projects should land on and that says more (8192, for
example), WEFT_E2E_MEMORY_MB=2048.
WEFT_E2E_PROFILE=release, or another profile of Cargo.toml's, builds the programs with that. WEFT_E2E_PROFILE=<folder>, any
other name, builds none: it starts the weft, weft-control-plane, weft-agent and weft-router that are in target/<folder>, of
a release or of another commit, as they are. The dashboard is this checkout's all the same.
Once built, the stack gets 180 seconds to start and answer (WEFT_STACK_WAIT=<seconds> gives it another limit).
The last line says what happened and what to do next. Exit code 0: it is up, or down. 1: it failed, and the end of the
log that says why stands above. 2: it could not begin, and changed nothing.
HELP
}

set -uo pipefail
umask 022
API=http://127.0.0.1:4700
APT=(buildah passt iproute2 nftables uidmap runc)
refuse() { echo "Not begun, and nothing changed: $1"; exit 2; }
fail() { echo "Failed: $1"; exit 1; }

keep=0
case "$*" in
  up | down) ;;
  'up --keep-data') keep=1 ;;
  -h | --help) help; exit 0 ;;
  *) help; refuse "it does not know \`$*\`. Next: one of the three commands above" ;;
esac
[ "$(uname -s)" = Linux ] || refuse "the stack runs on Linux alone, and this is $(uname -s). Next: run it on a Linux machine"
limit=${WEFT_STACK_WAIT:-180}
[[ $limit =~ ^[1-9][0-9]*$ ]] || refuse "WEFT_STACK_WAIT is a number of seconds, not \`$limit\`"
profile=${WEFT_E2E_PROFILE:-debug}
# What runs from deeper, or from a name of two words, neither `running` below nor down.sh would find to stop.
[[ $profile != *[/[:space:]]* ]] || refuse "WEFT_E2E_PROFILE is the name of one folder in target/, without a / or a space, not \`$profile\`"
# srv_a, the server up.sh starts unless told not to.
srv_a=1; [ "${WEFT_E2E_SRV_A:-1}" != 0 ] || srv_a=0
builds="$([ $srv_a = 1 ] || echo 'WEFT_E2E_SRV_A=0 ')bash $(realpath "$0")"
me="$([ "$profile" = debug ] || printf 'WEFT_E2E_PROFILE=%q ' "$profile")$builds"
root=$(git rev-parse --show-toplevel 2>/dev/null) && cd "$root" && [ -f tools/e2e/up.sh ] && [ -f tools/lib/e2e-stop.sh ] ||
  refuse "this is no checkout of Weft. Next: cd into one, and run it again"
[ "$(id -u)" = 0 ] || refuse "Postgres and the agent's containers take root. Next: sudo $me $*"
for tool in cargo node pnpm python3 curl openssl pgrep flock; do
  type -P "$tool" >/dev/null || refuse "$tool is not installed. Next: install it, and run it again"
done
E=$(realpath -m "${WEFT_E2E:-/tmp/weft-e2e}"); export WEFT_E2E=$E
# A profile of cargo's is built. Any other name is a folder of programs made before, as to every script in tools/e2e/.
made_before=0
[ "$profile" = debug ] || [ "$profile" = release ] || grep -qxF "[profile.$profile]" Cargo.toml || made_before=1
if [ $made_before = 1 ] && [ "$1" = up ]; then
  for program in weft weft-control-plane weft-agent weft-router; do
    [ -f "target/$profile/$program" ] && [ -x "target/$profile/$program" ] ||
      refuse "there is no program $program in $root/target/$profile, and WEFT_E2E_PROFILE=$profile is no profile of Cargo.toml's to build it with. Next: put weft, weft-control-plane, weft-agent and weft-router there, or unset WEFT_E2E_PROFILE and, in a \`git worktree\` of the commit they are of, run \`$builds up --keep-data\`"
  done
fi
# Where up.sh keeps Postgres is up.sh's to say: another place here would have it remove a database that was to be kept.
PG=$(sed -n 's/^PG=\(\/[^ ]*\)$/\1/p' tools/e2e/up.sh)
[ -n "$PG" ] || refuse "tools/e2e/up.sh no longer says where Postgres is on a line \`PG=/...\`. Next: put that right in stack.sh"
# As up.sh finds its programs: another version would be asked about, and started on, the same data.
PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}

# One at a time: the ports and Postgres are the machine's. What it starts does not hold the lock (`9>&-`).
exec 9>"$PG.lock"
flock -n 9 || refuse "another stack.sh is at work on this machine. Next: wait for it to end, and run this again"

# What runs of the stack, whichever checkout it is from: `<pid> <checkout> <folder of its programs> <name>`. up.sh starts
# everything in $E and by its full path, which stays the same when a build puts a new file there. Of this process namespace
# alone: tools/e2e/edge.sh runs a stack in one of its own.
running() {
  local pids pid cwd path args
  mapfile -t pids < <(pgrep --ns=$$ --nslist=pid -f '^(node )?/[^ ]*/(target/[^ /]+/weft-(control-plane|agent|router)|tools/e2e/[a-z0-9-]+\.mjs)( |$)')
  [ ${#pids[@]} != 0 ] || return 0
  # One `find` for the folders of them all. A `readlink` for each, at every look, took most of a minute beside other
  # stacks on a busy machine (issue 1406).
  while read -r pid cwd; do
    [ "${cwd% (deleted)}" = "$E" ] && mapfile -d '' args <"/proc/$pid/cmdline" || continue
    path=${args[0]:-}
    case $path in
      node) path=${args[1]}; echo "$pid ${path%/tools/e2e/*} ${path%/tools/e2e/*}/target/$profile ${path##*/}" ;;
      */target/*) echo "$pid ${path%/target/*} ${path%/*} ${path##*/}" ;;
    esac
  done 2>/dev/null < <(cd /proc && find "${pids[@]/%//cwd}" -maxdepth 0 -printf '%h %l\n' 2>/dev/null)
}
programs() { running | grep ' weft-[a-z-]*$'; }
runs() { programs | grep -q " weft-$1\$"; }

# Programs and stand-ins, not the apps: a stopped agent hands those to the next one (decision 0034).
stop_programs() {
  local ROOT BIN
  while read -r ROOT BIN; do
    # shellcheck source=tools/lib/e2e-stop.sh
    (. "$root/tools/lib/e2e-stop.sh"; weft_e2e_stop_programs; weft_e2e_stop_stand_ins)
  done < <(running | cut -d' ' -f2,3 | sort -u)
  # An agent finishes what it holds first, and would write in a folder that is being removed.
  for _ in $(seq 150); do [ -n "$(programs)" ] || return 0; sleep 0.2; done
  programs | cut -d' ' -f1 | xargs -r kill -KILL
}

answers() { curl -fs --noproxy '*' --max-time 5 -o /dev/null "$API/healthz"; }
# Whether srv_a is online and has called since then (milliseconds): the last agent passes for online for a minute.
online() {
  curl -fs --noproxy '*' --max-time 5 -H @<(printf 'Authorization: Bearer %s\n' "$(cat "$E/token")") "$API/v1/servers" |
    python3 -I -c 'import json, sys
sys.exit(not any(s["id"] == "srv_a" and s["status"] == "online" and s["last_seen"] >= int(sys.argv[1]) for s in json.load(sys.stdin)))' "$1"
} 2>/dev/null
# Whether all that was asked for is up, srv_a online since then.
whole() { answers && { [ $srv_a = 0 ] || { online "$1" && runs agent && runs router; }; }; }
postgres() { (cd / && runuser -u postgres -- "$PGBIN/pg_ctl" -D "$PG/data" "$@"); }
environment() { # <checkout> <profile>
  [ "$E" = /tmp/weft-e2e ] || printf 'export WEFT_E2E=%q; ' "$E"
  [ "$2" = debug ] || printf 'export WEFT_E2E_PROFILE=%q; ' "$2"
  printf 'source %q' "$1/tools/e2e/env.sh"
}

if [ "$1" = down ]; then
  stop_programs
  said=$(tools/e2e/down.sh 2>&1 9>&-) || { echo "$said"; fail "tools/e2e/down.sh did not end well. Next: put right what it says above"; }
  data="Postgres does not run"
  postgres status >/dev/null 2>&1 && data="Postgres goes on, with its data"
  echo "Down: the programs, stand-ins and apps of the stack are stopped. $data. Next: nothing, or \`$me up --keep-data\` to go on with that data, or \`$me up\` to start on an empty database"
  exit 0
fi

read -r _ tree bin _ < <(programs) || tree=
if [ -z "$tree" ]; then
  ! answers || refuse "another program answers at $API, and is not of the stack in $E. Next: stop it (\`ss -ltnp 'sport = :4700'\` names it), and run this again"
elif [ $keep = 0 ]; then
  [ $srv_a = 1 ] || ! runs agent ||
    refuse "the stack of $tree is up with an agent, and WEFT_E2E_SRV_A=0 asks for none. Next: \`$me up --keep-data\` to start it again without, on its data, or \`$me down\` and then \`$me up\` to start on an empty database"
  asked_for="what this checkout holds now"; [ $made_before = 0 ] || asked_for="those in $root/target/$profile"
  whole 0 && {
    echo "Already up, and nothing changed: the programs in $bin, as they were when it started. To run ${asked_for}: \`$me up --keep-data\`, or \`$me down\` and then \`$me up\`. To use it as it is: dashboard $API. Next: $(environment "$tree" "${bin##*/}")"
    exit 0
  }
  refuse "the stack of $tree is only partly up. Next: \`$me up --keep-data\` to start it again on its data, or \`$me down\` and then \`$me up\` to start on an empty database"
fi
if [ $keep = 1 ]; then
  [ -s "$PG/data/PG_VERSION" ] && [ -s "$E/secret-key" ] || refuse "there is no database to keep in $PG with its key in $E. Next: $me up"
fi
installed() { [ "$(dpkg-query -W -f '${db:Status-Status}' "$1" 2>/dev/null)" = installed ]; }
[ -x "$PGBIN/initdb" ] && [ -x "$PGBIN/pg_ctl" ] ||
  refuse "no Postgres here: no initdb and pg_ctl in \`${PGBIN:-/usr/lib/postgresql}\`. Next: apt-get install -y postgresql, or set WEFT_POSTGRES_BIN to the folder they are in, and run it again"

# ---- what it needs, all at once ------------------------------------------------------------------------------------
logs=$(mktemp -d "${TMPDIR:-/tmp}/weft-stack-XXXXXX") || refuse "no folder for its logs"
declare -A job again
start() { # <name> <command>
  again[$1]=$2
  # In a group of its own, so that all of it can be stopped.
  setsid bash -c "$2" >"$logs/$1" 2>&1 </dev/null 9>&- &
  job[$!]=$1
}
stop_jobs() {
  local pid
  for pid in "${!job[@]}"; do
    # Not apt: stopped halfway, it leaves packages nobody can install before `dpkg --configure -a`.
    [ "${job[$pid]}" = packages ] || kill -- "-$pid" 2>/dev/null || kill "$pid" 2>/dev/null
  done
}
trap stop_jobs EXIT
trap 'echo "Failed: it was stopped from outside. Next: run it again"; exit 1' INT TERM

missing=()
for package in "${APT[@]}"; do installed "$package" || missing+=("$package"); done
what=; [ $made_before = 0 ] || what=", its dashboard alone, for the programs in target/$profile as they are"
echo "Building $(git log -1 --format=%h 2>/dev/null) in $root$what${missing[*]:+, and installing ${missing[*]}}"
# A source of apt's that does not answer is no reason to stop: the packages may come from another.
[ ${#missing[@]} = 0 ] ||
  start packages "export DEBIAN_FRONTEND=noninteractive; apt-get update -qq; apt-get -o DPkg::Lock::Timeout=300 install -y -qq ${missing[*]}"
[ $made_before = 1 ] ||
  start programs "CARGO_TERM_COLOR=never CARGO_TARGET_DIR=target cargo build --profile ${profile/#debug/dev} -p weft-control-plane -p weft-agent -p weft-router -p weft-cli"
start dashboard "CI=true pnpm --dir web install --frozen-lockfile && NO_COLOR=1 pnpm --dir web/dashboard build"
while [ ${#job[@]} -gt 0 ]; do
  pid=; wait -n -p pid "${!job[@]}"; status=$?
  # Now and then bash 5.2 names none, though one has ended. Its own `wait` still knows how.
  [ -n "${pid:-}" ] || {
    for pid in "${!job[@]}" ""; do [ -z "$pid" ] || kill -0 "$pid" 2>/dev/null || break; done
    [ -n "$pid" ] || { sleep 0.2; continue; }
    wait "$pid"; status=$?
  }
  name=${job[$pid]}; unset "job[$pid]"
  [ $status != 0 ] || { echo "  $name: ready after ${SECONDS}s"; continue; }
  # Leaving stops the others (the trap above).
  tail -n 40 "$logs/$name"
  fail "$name, with exit code $status, as said above; nothing of the stack was touched. Next: put it right (it ran \`${again[$name]}\`), and run this again. The whole log: $logs/$name"
done

# ---- the stack -----------------------------------------------------------------------------------------------------
repos() {
  tools/e2e/repos.sh >"$logs/repos" 2>&1 9>&- ||
    { tail -n 20 "$logs/repos"; fail "tools/e2e/repos.sh could not make the repositories. Next: put right what it says above, and run this again"; }
}
stop_programs
if [ $keep = 1 ]; then
  # Before up.sh, which removes the data of a Postgres that does not run.
  postgres status >/dev/null 2>&1 ||
    postgres -o "-p 13432 -k $PG -c listen_addresses=127.0.0.1" -l "$PG/log" -w -s start >"$logs/postgres" 2>&1 9>&- ||
    { tail -n 20 "$logs/postgres" "$PG/log"; fail "Postgres did not start on the data in $PG/data, which is as it was. Next: put right what it says above, or \`$me up\` to start on an empty database"; }
  [ -d "$E/git" ] || repos
else
  tools/e2e/down.sh --wipe >"$logs/wipe" 2>&1 9>&-
  [ ! -e "$PG/data" ] || { cat "$logs/wipe"; fail "the last stack's database in $PG could not be removed. Next: tools/e2e/down.sh --wipe, and run this again"; }
  repos
fi
# In milliseconds, and not by `%3N`: Ubuntu 26.04's date prints 7 of them as 700.
since=$(date +%s%N); since=${since%??????}
touch "$logs/started"

gave_up() { # <log> <what happened>
  tail -n 25 "$1"
  stop_programs
  tools/e2e/down.sh >/dev/null 2>&1 9>&-
  fail "$2. The end of its log stands above, all of it is in $1. What had started is stopped again, and the database is as it left it. Next: put it right, and run this again"
}
# The limit covers up.sh too, which waits for as long as something listens and does not answer.
end=$((SECONDS + limit))
# up.sh by itself has room for four productions, which a walk by hand soon fills.
export WEFT_E2E_MEMORY_MB=${WEFT_E2E_MEMORY_MB:-65536}
start up "WEFT_E2E_SRV_A=$srv_a exec bash tools/e2e/up.sh"
up=$!
while kill -0 "$up" 2>/dev/null; do
  [ $SECONDS -lt $end ] || {
    log=$logs/up what="tools/e2e/up.sh did not end within $limit seconds"
    ! runs control-plane || answers || { log=$E/cp.log what="the control plane did not answer within $limit seconds"; }
    # First up.sh: with the control plane gone it would go on, and start the agent.
    stop_jobs
    gave_up "$log" "$what"
  }
  sleep 0.2
done
# What it started runs in its group, and is no job to stop on leaving.
unset "job[$up]"
wait "$up" || gave_up "$logs/up" "tools/e2e/up.sh did not start the stack, for the reason it gives"
until whole "$since"; do
  runs control-plane || { tail -n 5 "$logs/up"; gave_up "$E/cp.log" "the control plane ended"; }
  [ $srv_a = 0 ] || runs agent || gave_up "$E/agent-a.log" "the agent ended"
  [ $srv_a = 0 ] || runs router || gave_up "$E/router-a.log" "the router ended"
  if [ $SECONDS -ge $end ]; then
    answers || gave_up "$E/cp.log" "the control plane did not answer within $limit seconds"
    gave_up "$E/agent-a.log" "the agent did not come online within $limit seconds"
  fi
  sleep 0.5
done
# A stand-in that found its port taken is gone, and what answers there is another program's.
taken=$(find "$E" -maxdepth 1 -name '*.log' ! -name 'agent-*' -newer "$logs/started" -exec grep -l EADDRINUSE {} + | head -1)
[ -z "$taken" ] || gave_up "$taken" "another program holds the port of the stand-in $(basename "$taken" .log) (\`pgrep -af tools/e2e\` may name it)"

plain=; [ $srv_a = 0 ] || plain=$(grep -m1 "^ *[A-Z]* apps run as plain processes" "$E/agent-a.log")
[ -z "$plain" ] || echo "No containers on this machine: apps run as plain processes (${plain#* error=})" | cut -c1-400
grep '^/dev/net/tun \|^A second team: \|^Next: ' "$logs/up"
rm -rf "$logs"
echo "Up after ${SECONDS}s, on $([ $keep = 1 ] && echo "the database that was there" || echo "an empty database"). Dashboard: $API. Next: $(environment "$root" "$profile")"
