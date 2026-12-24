#!/bin/bash
# machine.sh start <folder> | in <folder> <command>... | stop <folder>: a server to install Weft on, made of this one. Its
# files are this machine's as they are, and what it writes stays in <folder>; its processes and its network are its own
# (10.91.7.2, this machine 10.91.7.1 to it), so a firewall loaded there closes nothing here. Its apt asks the proxies
# machine.mjs has at 10.91.7.1 in a walk, and is refused at once when there is none. systemd is tools/e2e/systemctl, put
# first on its PATH. Takes root, iproute2 and util-linux.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
what=$1 at=$2; shift 2
holder() { cat "$at/pid"; }
case "$what" in
  start)
    mkdir -p "$at"
    # The program itself, where own-view.sh has laid another over it.
    if [ -x /media/pasta ]; then cp /media/pasta "$at/pasta"; else cp /usr/bin/pasta "$at/pasta"; fi
    truncate -s 6G "$at/disk" && mkfs.ext4 -q -F -m 0 "$at/disk"
    ip link del wk-here 2>/dev/null || true
    ip link add wk-here type veth peer name wk-there
    ip address add 10.91.7.1/24 dev wk-here && ip link set wk-here up
    # shellcheck disable=SC2016
    setsid unshare --mount --net --pid --fork --kill-child --propagation private bash -c '
      set -e
      mkdir -p "$1/own" && mount -o loop "$1/disk" "$1/own" && mkdir -p "$1/own/upper" "$1/own/work" "$1/own/root"
      root=$1/own/root
      mount -t overlay overlay -o "lowerdir=/,upperdir=$1/own/upper,workdir=$1/own/work" "$root"
      mount -t proc proc "$root/proc"
      mount --rbind /dev "$root/dev" && mount --rbind /sys "$root/sys"
      mount -t tmpfs tmpfs "$root/tmp" && chmod 1777 "$root/tmp"
      mount -t tmpfs -o mode=0755 tmpfs "$root/run"
      # Open to every user, as udev makes them on a server: a sandbox may hold them for root alone. Nodes of its own, so
      # that the ones of this machine stay as they are.
      for node in "fuse 229" "net/tun 200"; do
        read -r name minor <<< "$node"
        [ -e "$root/dev/$name" ] || continue
        mknod -m 0666 "$1/own/${name##*/}" c 10 "$minor" && mount --bind "$1/own/${name##*/}" "$root/dev/$name"
      done
      # Its /var/lib is on the disk itself, as a server has it: the kernel mounts no overlay, as a build is, with its upper
      # folder on another. What this machine has there is laid in, not copied, but for what a server starts without.
      mkdir "$1/own/lib"
      for one in "$root"/var/lib/*; do
        case ${one##*/} in weft | containers) continue ;; esac
        if [ -d "$one" ] && [ ! -L "$one" ]; then
          mkdir "$1/own/lib/${one##*/}" && mount --bind "$one" "$1/own/lib/${one##*/}"
        else cp -a "$one" "$1/own/lib/"; fi
      done
      mount --rbind "$1/own/lib" "$root/var/lib"
      mkdir -p "$root/opt/walk" && mount --bind "$2" "$root/opt/walk"
      if [ ! -e /proc/net/if_inet6 ]; then
        cp "$3/pasta" "$root/media/pasta" && cp "$4/pasta.sh" "$root/usr/bin/pasta" && chmod 0755 "$root/media/pasta" "$root/usr/bin/pasta"
      fi
      # That network has no way to the internet, and what sshd opens there has no http_proxy: apt would try each address
      # for minutes. The ports are those of machine.mjs: 3128 for http, and for https the one of HTTPS_PROXY.
      way=${HTTPS_PROXY:-http://10.91.7.1:3128}
      mkdir -p "$root/etc/apt/apt.conf.d"
      printf "Acquire::%s::Proxy \"%s\";\n" http http://10.91.7.1:3128 https "${way/127.0.0.1/10.91.7.1}" > "$root/etc/apt/apt.conf.d/zz-walk"
      echo ready > "$1/up"
      cd "$root" && mkdir -p mnt && pivot_root . mnt && umount -l /mnt
      # Its first program: a shell, which takes leave of whatever ends there.
      while :; do sleep 1; done' machine "$at" "$PWD" "$at" "$HERE" < /dev/null > "$at/log" 2>&1 &
    for _ in $(seq 100); do [ -s "$at/up" ] && break; sleep 0.1; done
    [ -s "$at/up" ] || { cat "$at/log" >&2; exit 1; }
    pid=$(pgrep -P "$(pgrep -f "unshare --mount --net --pid .* machine $at" | head -1)" | head -1)
    echo "$pid" > "$at/pid"
    ip link set wk-there netns "$pid"
    nsenter -t "$pid" -n sh -c 'ip link set lo up; ip address add 10.91.7.2/24 dev wk-there; ip link set wk-there up; ip route add default via 10.91.7.1'
    ;;
  in) exec nsenter -t "$(holder)" -m -n -p -i -r -w "$@" ;;
  stop)
    [ ! -s "$at/pid" ] || kill -KILL "$(holder)" 2>/dev/null || true
    ip link del wk-here 2>/dev/null || true
    for _ in $(seq 50); do rm -rf "$at" 2>/dev/null && break; sleep 0.2; done
    ;;
esac
