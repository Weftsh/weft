#!/bin/sh
# as-caller.sh [--over <folder>]... <command>...: runs it, from the checkout it builds, as whoever called sudo where that
# checkout is theirs. A walk needs root and a build does not: what root builds in somebody's checkout, they cannot build
# again. So a folder it builds over is made theirs first: until decision 0237 a walk built weft.sh there as root.
set -eu
over=""
while [ "${1:-}" = --over ]; do over="$over $2"; shift 2; done
if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && [ "$(stat -c %U .)" = "$SUDO_USER" ]; then
  for folder in $over; do
    [ ! -d "$folder" ] || find "$folder" -xdev ! -user "$SUDO_USER" -exec chown -h "$SUDO_USER:" {} +
  done
  home=$(getent passwd "$SUDO_USER" | cut -d: -f6)
  exec runuser -u "$SUDO_USER" -- env "HOME=$home" "USER=$SUDO_USER" "LOGNAME=$SUDO_USER" "PATH=$PATH" "$@"
fi
exec "$@"
