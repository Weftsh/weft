#!/bin/bash
# own-view.sh <command...>: runs the command with a view of this machine's files of its own (a mount namespace, so
# nothing outside it sees any of this), in which:
# - `inside.walk.example` is a name for 127.0.0.1, as a name someone points at a server's own network would be;
# - pasta makes its networks with IPv4 alone where the kernel has no IPv6 (Weft's cloud sandbox): there it refuses the
#   IPv6 address Weft gives every app's network, and the agent would run apps as plain processes, not in containers.
set -eu
if [ -z "${WALK_MOUNTS:-}" ]; then WALK_MOUNTS=1 exec unshare --mount --propagation private "$0" "$@"; fi
unset WALK_MOUNTS
mount -t tmpfs -o mode=0755 walk-view /media
{ cat /etc/hosts; echo "127.0.0.1 inside.walk.example"; } > /media/hosts
chmod 0644 /media/hosts
mount --bind /media/hosts /etc/hosts
[ ! -e /proc/net/if_inet6 ] || exec "$@"
cp /usr/bin/pasta /media/pasta
cat > /media/given <<'SH'
#!/bin/bash
# pasta, with each IPv6 `--address` left out.
kept=()
while [ $# -gt 0 ]; do
  if [ "$1" = -- ]; then kept+=("$@"); break; fi
  if [ "$1" = --address ] && [[ "${2:-}" == *:* ]]; then shift 2; continue; fi
  kept+=("$1"); shift
done
exec /media/pasta "${kept[@]}"
SH
chmod 0755 /media/given /media/pasta
mount --bind /media/given /usr/bin/pasta
export WALK_NO_IPV6=1
exec "$@"
