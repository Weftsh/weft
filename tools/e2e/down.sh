#!/bin/bash
# Stops the stack up.sh started, and the apps its agents ran: a stopped agent hands its apps over to the next one
# (decision 0034), so they outlive it unless stopped here. Postgres keeps running, with its data.
set -u
E=${WEFT_E2E:-/tmp/weft-e2e}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
BIN=$ROOT/target/debug
pkill -f "$BIN/weft-" 2>/dev/null
pkill -f "$ROOT/tools/e2e/github.mjs" 2>/dev/null
for pid in $(pgrep -u "$(id -u)" . 2>/dev/null); do
  case "$(readlink "/proc/$pid/cwd" 2>/dev/null)" in "$E"/data-*) kill "$pid" 2>/dev/null ;; esac
done
echo "down: Weft's processes and the apps under $E stopped"
