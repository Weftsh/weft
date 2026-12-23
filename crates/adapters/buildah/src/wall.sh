# What runs behind the wall before a program of buildah's does (wall.rs), as root of the namespaces it was given: mounts
# of its own and, for a build, a network and processes. Nothing here comes from the project: every value is an argument.
#
#   $1  the script that refuses what no container may reach (weft_domain::container_network); none for a program that
#       is given no network
#   $2  a folder of this run's own, out of the program's sight, with `reads` and `writes`, the mounts of the root the
#       program gets, as fstab(5) has them, and for a build resolv.conf; `up` is written to in it once the wall stands
#   $3  the program's TMPDIR        $4  the folder it runs in
#   $5  the log it is to print to; none for what it is started with; then the program and its arguments
set -eu
refusing=$1 own=$2 tmp=$3 cwd=$4 log=$5
shift 5
[ -z "$refusing" ] || sh -c "$refusing"
# Opened here, by its path: pasta's AppArmor profile (Ubuntu 26.04) takes away an open file it may not write itself.
exec 3>"$own/up"
[ -z "$log" ] || exec 4>>"$log"

# The program's root is one of its own, with what is named and nothing else: a step comes by any folder buildah sees,
# through what it asks of a mount, and what is not there cannot be come by.
root=$own/root
mkdir "$root"
mount --make-rprivate /
mount -t tmpfs -o mode=0755,size=64m tmpfs "$root"
mkdir -p "$root/old" "$root/run" "$root/dev/shm" "$root/tmp" "$root/var/tmp" "$root${HOME:-}" "$root${XDG_RUNTIME_DIR:-}"
chmod 1777 "$root/dev/shm" "$root/tmp" "$root/var/tmp"
links=
for link in /bin /sbin /lib /lib32 /lib64 /libx32 /dev/fd /dev/stdin /dev/stdout /dev/stderr; do
  [ ! -L "$link" ] || links="$links $link"
done
[ -z "$links" ] || cp -P --parents $links "$root"
for device in null zero full random urandom tty fuse; do
  [ ! -e "/dev/$device" ] || : >"$root/dev/$device"
done
# Makes the mount at $2 read-only, one that /proc/self/mountinfo says is $1, and keeps what else it is: a user namespace
# may drop no option the server's own mount has, and /sys and /proc have some on every server (nosuid, nodev, noexec).
only_read() {
  mount -o "remount,bind,ro$(printf %s "${1#rw}" | sed 's/,idmapped//')" "$2"
}
mount --all --fstab "$own/reads"
# With what is mounted inside: a mount is made read-only one at a time.
while read -r _ _ _ _ at options _; do
  case $options,$at in
    rw,*"$root/sys/fs/cgroup"*) ;;
    rw,*"$root/sys/"*) only_read "$options" "$at" 2>/dev/null || : ;;
    rw,*"$root/"*) only_read "$options" "$(printf %b "$at")" ;;
  esac
done </proc/self/mountinfo
mount --all --fstab "$own/writes"
# The kernel's settings, to be read alone. What the server has mounted in them (binfmt_misc) is left out for root; a user
# namespace may not leave it out, and has no say in it.
mount --bind /proc/sys "$root/proc/sys" 2>/dev/null || mount --rbind /proc/sys "$root/proc/sys"

if [ -f "$own/resolv.conf" ] && [ -e /etc/resolv.conf ]; then
  # Where it is a link, it leads to a folder of the server's that is not there.
  names=$(readlink -m /etc/resolv.conf)
  if [ -e "$root$names" ]; then
    mount --bind "$own/resolv.conf" "$root$names"
  else
    mkdir -p "$root${names%/*}"
    cp "$own/resolv.conf" "$root$names"
  fi
fi
# Mounted since, and to be read alone too.
while read -r _ _ _ _ at options _; do
  case $options,$at in
    rw,*"$root/proc/sys" | rw,*"$root${names:-/proc/sys}") only_read "$options" "$(printf %b "$at")" ;;
  esac
done </proc/self/mountinfo
if [ -f "${SSL_CERT_FILE:-}" ]; then
  cp "$SSL_CERT_FILE" "$root/run/roots.pem"
  export SSL_CERT_FILE=/run/roots.pem
fi

# Of the server's cgroups, only the build's (capped_cgroup.rs), which its steps' are made in: by the others, apps and
# other builds are stopped. Where buildah has none of its own, they are what the agent's user may do with them.
group=$(sed -n 's|^0::\(/.*\)/buildah$|/sys/fs/cgroup\1|p' /proc/self/cgroup)
if [ -n "$group" ] && [ -w "$group/cgroup.procs" ]; then
  mount --bind "$group" "$root/sys/fs/cgroup"
  # The one a process is in as it makes a cgroup namespace is the top of it.
  echo $$ >"$group/cgroup.procs"
  set -- unshare --cgroup sh -c 'echo $$ >/sys/fs/cgroup/buildah/cgroup.procs && exec "$@"' weft-build "$@"
fi

cd "$root"
pivot_root . old
umount -l /old
# Set here: a program AppArmor starts with its environment cleaned (`Ux`, as pasta's profile does) loses it.
export TMPDIR="$tmp"
cd "$cwd"
echo >&3
exec 3>&-
[ -n "$log" ] || exec "$@"
exec "$@" >&4 2>&4 4>&-
