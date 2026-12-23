#!/bin/sh
# as-caller.sh <command>...: runs it, from the checkout it builds, as whoever called sudo where that checkout is theirs.
# A walk needs root and a build does not: what root builds in somebody's checkout, they cannot build again.
set -eu
if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && [ "$(stat -c %U .)" = "$SUDO_USER" ]; then
  home=$(getent passwd "$SUDO_USER" | cut -d: -f6)
  exec runuser -u "$SUDO_USER" -- env "HOME=$home" "USER=$SUDO_USER" "LOGNAME=$SUDO_USER" "PATH=$PATH" "$@"
fi
exec "$@"
