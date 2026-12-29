#!/bin/bash
# own-view.sh <command...>: runs the command with a view of this machine's files of its own (a mount namespace, so
# nothing outside it sees any of this), in which:
# - `inside.walk.example` is a name for 127.0.0.1, as a name someone points at a server's own network would be, and
#   `told.walk.example` one for 95.217.0.15, which run.sh gives this machine: an address Weft takes for a public one;
# - pasta is given no IPv6 address where the kernel has no IPv6 (Weft's cloud sandbox), as it would refuse one there. The
#   agent leaves it out by itself, and runs apps in containers there without this too: a step of areas/servers.mjs shows it;
# - /dev/net/tun is open to every user, as udev makes it on a server: pasta gives root up before it opens it, and a
#   sandbox may hold it for root alone.
set -eu
if [ -z "${WALK_MOUNTS:-}" ]; then WALK_MOUNTS=1 exec unshare --mount --propagation private "$0" "$@"; fi
unset WALK_MOUNTS
mount -t tmpfs -o mode=0755 walk-view /media
{ cat /etc/hosts; echo "127.0.0.1 inside.walk.example"; echo "95.217.0.15 told.walk.example"; } > /media/hosts
chmod 0644 /media/hosts
mount --bind /media/hosts /etc/hosts
mknod -m 0666 /media/tun c 10 200
mount --bind /media/tun /dev/net/tun
[ ! -e /proc/net/if_inet6 ] || exec "$@"
# With its build for newer processors, which it starts by its own name and place, and without which it says only that.
cp /usr/bin/pasta* /media/
cp "$(dirname "$0")/pasta.sh" /media/given
chmod 0755 /media/given /media/pasta
mount --bind /media/given /usr/bin/pasta
export WALK_NO_IPV6=1
exec "$@"
