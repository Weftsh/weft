#!/bin/bash
# Holds one run of container tests for `cargo xtask shake` (shake_containers.rs), as root, and takes away whatever is left
# of it once its stdin is closed. That happens too when `shake` is killed, so nothing has to outlive it to clean up.
#
# The run is known by a time namespace of its own. pasta and the containers have an environment, a session and process ids
# of their own, but none is given a time namespace, so they stay in the run's. Its clocks are the machine's, and
# process ids stay the machine's too: two runs at once never give their cgroups and folders the same names.
#
# It says the program that runs a test in the run, then answers each line it is sent with one of its own.
set -u
trap '' INT TERM HUP PIPE
cd /

dir=$(mktemp -d /tmp/weft-XXXXXX) || exit 1
# The containers' user has to get to what is in it, and a test that asks as the agent's user to write there, as in /tmp.
# Only there: root runs what is beside it.
chmod 755 "$dir"
mkdir -m 1777 "$dir/tmp" || exit 1
# It ends with this script, however that ends: its stdin is this one's.
coproc KEEPER { exec unshare --time --fork sh -c 'echo $$; read _'; }
if ! read -r keeper <&"${KEEPER[0]}"; then
  rm -r "$dir"
  echo "no time namespace could be made, by which what a run leaves is found (unshare --time)" >&2
  exit 1
fi
namespace=$(readlink "/proc/$keeper/ns/time")

# Every process of the run but the one that keeps its namespace.
running() {
  find /proc/[0-9]*/ns/time -maxdepth 0 -lname "time:?${namespace//[!0-9]/}?" 2>/dev/null |
    cut -d/ -f3 | grep -vx "$keeper"
}

# The tests' own cgroups: on cgroup v2, and in each hierarchy of v1.
cgroups() {
  find /sys/fs/cgroup/weft-tests /sys/fs/cgroup/*/weft-tests -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort
}

# Those that were not there before the run and are named after a process of it.
own_cgroups() {
  comm -13 <(echo "$before") <(cgroups) | while read -r one; do
    [[ ${one##*/} =~ ([0-9]+)(-[0-9]+)?$ ]] && grep -qx "${BASH_REMATCH[1]}" <<<"$ids" && echo "$one"
  done
}

before=$(cgroups)
: >"$dir/ids" >"$dir/pastas"
cat >"$dir/in" <<EOF
exec nsenter --time=/proc/$keeper/ns/time sh -c 'echo \$\$ >>$dir/ids; export TMPDIR=$dir/tmp; exec "\$@"' in "\$@"
EOF
echo "$dir/in"

while read -r _; do
  # A test can start itself again: that process says its id nowhere, and is stopped with the others at the limit.
  running >>"$dir/ids"
  echo noted
done

rm "$dir/in"
none=0
for _ in {1..100}; do
  left=$(running)
  # Twice, as one may just have been started.
  [ -n "$left" ] && none=0 || none=$((none + 1))
  [ "$none" -lt 2 ] || break
  if [ -n "$left" ]; then
    echo "$left" >>"$dir/ids"
    # A pasta still starting prints to a folder that is in /tmp whatever TMPDIR says, by a name of chance: `Errors` in
    # network.rs. Its own open file says which.
    sed 's|.*|/proc/&/fd/2|' <<<"$left" | xargs readlink 2>/dev/null |
      grep -oE '^/tmp/weft-pasta-[0-9a-f]{32}/' >>"$dir/pastas"
    xargs kill -KILL <<<"$left" 2>/dev/null
  fi
  sleep 0.1
done
ids=$(grep . "$dir/ids" | sort -u)

# What the tests make on the machine itself, each named after its process.
for id in $ids; do
  for unit in /run/systemd/system/weft-test-*-"$id".service; do
    [ -e "$unit" ] || continue
    # systemd started it, so it is in no namespace of the run's; its cgroup holds the container too.
    systemctl kill --signal=KILL "${unit##*/}"
    systemctl stop "${unit##*/}"
    rm "$unit"
    systemctl daemon-reload
    systemctl reset-failed "${unit##*/}"
  done
  [ ! -e "/run/netns/weft-lock-$id" ] || ip netns del "weft-lock-$id"
  [ ! -e "/sys/class/net/wl${id}a" ] || ip link del "wl${id}a"
done 2>/dev/null
if tables=$(nft list tables inet 2>/dev/null); then
  for id in $ids; do
    grep -qx "table inet weft_test_$id" <<<"$tables" && nft delete table inet "weft_test_$id"
  done
fi

# The kernel lets a cgroup go only when nothing runs in it, some time after the last process was killed.
for _ in {1..100}; do
  left=$(own_cgroups)
  [ -n "$left" ] || break
  while read -r one; do find "$one" -depth -type d -exec rmdir {} \; 2>/dev/null; done <<<"$left"
  sleep 0.1
done

# Never through a mount: what a test mounted in its folder may be the machine's own.
awk -v dir="$dir/" 'index($5, dir) == 1 { print $5 }' /proc/self/mountinfo | sort -r | xargs -r -n 1 umount -l
pastas=$(sort -u "$dir/pastas")
xargs -r rm -rf --one-file-system <<<"$pastas"
rm -rf --one-file-system "$dir"

left="$(running)$(own_cgroups)$(ls -d "$dir" 2>/dev/null)"
[ -z "$left" ] || { echo "the run left what does not go away: $left" >&2; exit 1; }
