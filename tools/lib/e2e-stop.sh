# Shared by tools/e2e/up.sh, down.sh, server.sh, router.sh and route53.sh: stops the test stack's own programs, and never
# the shell that asked for it. `pkill -f` looks for its pattern anywhere in a command line, and an agent's shell is
# `bash -c "<all it was told to run>"`: one that names target/debug/weft-agent beside down.sh was ended by it, with
# nothing said but exit code 143. So each pattern here starts where the program's own command line does.
#
# Usage (after ROOT is set):
#   # shellcheck source=tools/lib/e2e-stop.sh
#   . "$ROOT/tools/lib/e2e-stop.sh"

# weft_e2e_here <pkill|pgrep> <arguments>...: of the processes of this process namespace alone. One sees those of every
# namespace below it too, and so ended a stack that ran in a view of its own (tools/e2e/edge.sh). A Mac has no such
# namespaces, and its pkill refuses the option.
WEFT_E2E_HERE=()
case "$(pgrep --help 2>&1)" in *--nslist*) WEFT_E2E_HERE=(--ns=$$ --nslist=pid) ;; esac
weft_e2e_here() {
  local tool=$1
  shift
  "$tool" ${WEFT_E2E_HERE[@]+"${WEFT_E2E_HERE[@]}"} "$@"
}

# Weft's programs of this tree, whatever profile they were built with and whichever server they are of. Fails when none was
# running.
weft_e2e_stop_programs() { weft_e2e_here pkill -f "^$ROOT/target/[^/ ]+/weft-" 2>/dev/null; }
# Whether one of them still runs: the control plane, asked to stop, first finishes what its loops hold.
weft_e2e_programs_run() { weft_e2e_here pgrep -f "^$ROOT/target/[^/ ]+/weft-" >/dev/null 2>&1; }

# weft_e2e_programs_of <data folder> <agent|router>...: the process ids of this tree's programs that one server alone runs,
# the one whose data is in that folder.
weft_e2e_programs_of() {
  local of=$1 name pid data
  shift
  for name; do
    for pid in $(weft_e2e_here pgrep -f "^$ROOT/target/[^/ ]+/weft-$name( |\$)" 2>/dev/null); do
      data=$(tr '\0' '\n' 2>/dev/null <"/proc/$pid/environ" | sed -n 's/^WEFT_DATA_DIR=//p')
      if [ "$data" = "$of" ] || [ "$data" -ef "$of" ]; then echo "$pid"; fi
    done
  done 2>/dev/null
}

# weft_e2e_stop_server <data folder>: stops its agent and its router, and comes back when they have ended. An agent asked once
# first waits for the control plane's next answer, up to 20 seconds; asked again, here after three, it leaves at once. What still runs ten
# seconds later is killed: a router gives what it answers five.
weft_e2e_stop_server() {
  local asked pids until
  for asked in "TERM 3" "TERM 10" "KILL 5"; do
    pids=$(weft_e2e_programs_of "$1" agent router)
    [ -n "$pids" ] || return 0
    # shellcheck disable=SC2086
    kill "-${asked% *}" $pids 2>/dev/null
    until=$((SECONDS + ${asked#* }))
    while [ $SECONDS -lt $until ] && [ -n "$(weft_e2e_programs_of "$1" agent router)" ]; do sleep 0.2; done
  done
}

# What `sh -c` runs a program with where the cgroups a file lists (`cgroups-b`, of server.sh) stand in place of this machine's,
# in a view of its own: unshare --mount --propagation private sh -c "$WEFT_E2E_VIEW" <file> <program> [argument]...
# shellcheck disable=SC2016
WEFT_E2E_VIEW='while read -r own; do [ ! -d "$own" ] || mount --bind "$own" "${own%/*}" || exit 1; done <"$0"; exec "$@"'
# weft_e2e_view <data folder>: sets VIEW to what runs a program where that server sees its cgroups; to nothing where it has none
# of its own, as srv_a.
weft_e2e_view() {
  local list=${1%/*}/cgroups-${1##*/data-}
  VIEW=()
  [ ! -s "$list" ] || VIEW=(unshare --mount --propagation private sh -c "$WEFT_E2E_VIEW" "$list")
}
# weft_e2e_runc <data folder> <argument>...: runc on that server's containers, in its view: runc wrote down the paths of their
# cgroups as that server saw them. In this machine's own view the same paths are those of srv_a's copy of the app.
weft_e2e_runc() {
  local VIEW state=$1/containers/state
  weft_e2e_view "$1"
  shift
  ${VIEW[@]+"${VIEW[@]}"} runc --root "$state" "$@"
}

# weft_e2e_folders <pid>...: `<pid> <the folder it runs in>` of each that runs, on a line of its own. One `find` for them all:
# a `readlink` for each process of a busy machine took ten seconds and more (issue 1406).
weft_e2e_folders() {
  [ $# = 0 ] || (cd /proc && find "${@/%//cwd}" -maxdepth 0 -printf '%h %l\n') 2>/dev/null
}

# weft_e2e_stop_apps <data folder> [signal]: the apps whose files are there; the folder may be a pattern. Fails when it found
# none. Stop the agent first, which starts them again otherwise.
weft_e2e_stop_apps() {
  local state id pid cwd found=1
  # In containers (decision 0047): deleted with their cgroups.
  for state in $1/containers/state; do
    [ -d "$state" ] || continue
    for id in $(runc --root "$state" list -q 2>/dev/null); do
      weft_e2e_runc "${state%/containers/state}" delete --force "$id"
    done
  done
  # As plain processes.
  # shellcheck disable=SC2046
  while read -r pid cwd; do
    # shellcheck disable=SC2254
    case "$cwd/" in $1/*) kill "-${2:-TERM}" "$pid" 2>/dev/null && found=0 ;; esac
  done < <(weft_e2e_folders $(weft_e2e_here pgrep -u "$(id -u)" . 2>/dev/null))
  return $found
}

# weft_e2e_remove_cgroups <file>...: takes away the cgroups server.sh made for a server, which that file lists, with
# whatever still runs in them.
weft_e2e_remove_cgroups() {
  local list at until
  for list; do
    [ -f "$list" ] || continue
    until=$((SECONDS + 5))
    while read -r at; do
      while [ -d "$at" ]; do
        find "$at" -name cgroup.procs -exec cat {} + 2>/dev/null | xargs kill -KILL 2>/dev/null
        find "$at" -depth -type d -exec rmdir {} \; 2>/dev/null
        [ -d "$at" ] || break
        [ $SECONDS -lt $until ] || { echo "Left as it is, something still holds it: $at" >&2; break; }
        sleep 0.2
      done
    done <"$list"
    rm -f "$list"
  done
}

# The program an agent takes for the sign that its server can be in the edge (`ready` in bins/agent/src/edge.rs), and, once
# tools/lib/e2e-server.sh has put one there, the copy that says so.
WEFT_E2E_EDGE_TOOL=/usr/local/lib/weft/edge-addresses
# weft_e2e_take_edge_tool: takes away the one that was put there from $E, and no other.
weft_e2e_take_edge_tool() {
  [ -f "$E/edge-addresses" ] || return 0
  if cmp -s "$E/edge-addresses" "$WEFT_E2E_EDGE_TOOL"; then
    rm -f "$WEFT_E2E_EDGE_TOOL" && rmdir "${WEFT_E2E_EDGE_TOOL%/*}" 2>/dev/null
  fi
  rm -f "$E/edge-addresses"
}

# Moto, which plays Route 53: a Python script, so its command line starts with the Python that runs it.
weft_e2e_stop_moto() { weft_e2e_here pkill -f "^[^ ]*python[^ ]* [^ ]*moto_server -H 127.0.0.1 -p 4705" 2>/dev/null; }

# Every stand-in up.sh may have started, by one pkill: each goes through every process of the machine, and ten in a row took
# ten seconds on a busy one (issue 1406). The others in tools/e2e/ are started and stopped by hand.
weft_e2e_stop_stand_ins() {
  local names='github|cloud|vercel|cloudflare|stripe|webrisk|dns|smtp|acme|far-database'
  weft_e2e_here pkill -f "^node $ROOT/tools/e2e/($names)\.mjs" 2>/dev/null
  weft_e2e_stop_moto
}
