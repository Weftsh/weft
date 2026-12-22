# What runs behind the wall before a program of buildah's does (wall.rs), as root of the namespaces pasta made: a
# network, mounts and processes of the build's own. Nothing here comes from the project: every value is an argument.
#
#   $1  the script that refuses what no container may reach (weft_domain::container_network)
#   $2  a folder of this run's own, with resolv.conf; `up` is made in it once the wall stands
#   $3  the agent's data folder: hidden, but for what is named below
#   $4  the program's TMPDIR        $5  the folder it runs in        $6  the log it is to print to
#   $7  how many paths in the data folder stay in sight, which come next; then the program and its arguments
set -eu
refusing=$1 own=$2 data=$3 tmp=$4 cwd=$5 log=$6 kept=$7
shift 7
sh -c "$refusing"
[ ! -e /etc/resolv.conf ] || mount --bind "$own/resolv.conf" /etc/resolv.conf
# Opened here, by its path: pasta's AppArmor profile (Ubuntu 26.04) takes away an open file it may not write itself.
exec 4>>"$log"
# An image can be named by the path of the store or the folder that holds it: the agent's key, other projects' stores
# and checkouts are not there to be named.
mkdir "$own/data"
mount -t tmpfs -o mode=0755 tmpfs "$own/data"
while [ "$kept" -gt 0 ]; do
  mkdir -p "$own/data/$1"
  mount --rbind "$data/$1" "$own/data/$1"
  shift
  kept=$((kept - 1))
done
mount --rbind "$own/data" "$data"
# Set here: a program AppArmor starts with its environment cleaned (`Ux`, as pasta's profile does) loses it.
export TMPDIR="$tmp"
cd "$cwd"
: >"$own/up"
exec "$@" >&4 2>&4 4>&-
