#!/bin/bash
# Stops the stack up.sh started, the servers of server.sh beside it, and the apps their agents ran: a stopped agent
# hands its apps over to the next one (decision 0034), so they outlive it unless stopped here. Postgres keeps running, with its data, unless `--wipe`
# is given: then Postgres stops too and both folders go, so the next up.sh starts from nothing. (Removing the
# folders by hand with Postgres running leaves it holding :55432 with no files, and up.sh's initdb then fails.)
set -u
E=${WEFT_E2E:-/tmp/weft-e2e}
PG=/tmp/weft-e2e-pg
PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
weft_e2e_stop_programs; weft_e2e_stop_stand_ins
# By its real path, which is how the kernel names the folder an app runs in.
[ ! -d "$E" ] || weft_e2e_stop_apps "$(cd "$E" && pwd -P)/data-*"
weft_e2e_remove_cgroups "$E"/cgroups-*
weft_e2e_take_edge_tool
if [ "${1:-}" = "--wipe" ]; then
  runuser -u postgres -- "$PGBIN"/pg_ctl -D "$PG/data" -m fast -w -s stop 2>/dev/null
  rm -rf "$E" "$PG"
  echo "down: Weft's processes, the apps under $E and Postgres stopped; $E and $PG removed"
  exit 0
fi
echo "down: Weft's processes and the apps under $E stopped"
