#!/bin/bash
# run.sh <tree> <out-dir>: the real app of <tree>, started from nothing, walked through as people and agents use it.
# tools/walk.sh is the command to run; this is what it does each time.
#
# <tree> is a checkout of Weft with its debug binaries (weft-control-plane, weft-agent, weft-router, weft) and
# web/dashboard/out built, and web/site/dist (built here when missing). What each area sent and got back goes to
# <out-dir>/raw/<area>.txt, the same with what changes from run to run taken out to <out-dir>/norm/<area>.txt,
# screenshots to <out-dir>/shots, the stack's logs to <out-dir>/stack, and every step's result to <out-dir>/steps.txt. Of a
# walk that could not start, what was said until then is in <out-dir>/why.txt.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export WEFT_E2E=${WEFT_E2E:-/tmp/weft-e2e}
# As tools/e2e/up.sh finds the programs of the Postgres it starts, which is stopped here.
PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}
# Addresses Weft takes for public ones: a server's, a webhook's receiver's, and one a name points at with nothing there.
# Weft refuses every address kept for tests or documents, so these are of the block its tests take for servers
# (95.217.0.0/24), which others have. This machine's own for as long as the walk runs, so that nothing sent to them
# leaves it: given before anything starts, and taken away once everything has stopped.
PUBLIC="95.217.0.14 95.217.0.15 95.217.0.99"
stop() { # <tree>: everything the walk started, and nothing else
  local tree=$1 pid address
  for f in "$WEFT_E2E"/walk/pids/*; do [ -f "$f" ] && pid=$(cat "$f") && [ -n "$pid" ] && kill "$pid" 2>/dev/null; done
  # `--ns`: of this process namespace alone, as others may run this tree's programs in views of their own (tools/e2e/edge.sh).
  pkill --ns=$$ --nslist=pid -f "^node $tree/tools/e2e/acme.mjs" 2>/dev/null
  # Agents and routers go before the apps they would start again; down.sh does the rest.
  "$tree/tools/e2e/down.sh"
  runuser -u postgres -- "$PGBIN/pg_ctl" -D /tmp/weft-e2e-pg/data -m fast -w -s stop 2>/dev/null
  # An agent finishes what it holds first, and would write its folder anew once that is moved away.
  for _ in $(seq 100); do pgrep --ns=$$ --nslist=pid -f "^$tree/target/debug/weft-" > /dev/null || break; sleep 0.2; done
  pkill -KILL --ns=$$ --nslist=pid -f "^$tree/target/debug/weft-" 2>/dev/null; sleep 0.5
  # An app from an image, or one started as down.sh read the list, outlives its container's state.
  for id in $(pgrep -f "^runc .*$WEFT_E2E/" 2>/dev/null); do kill "$id" 2>/dev/null; done
  # What runs on in the cgroups the walk made for its own servers: their apps, once their agents were killed.
  for id in $(find /sys/fs/cgroup/walk-* /sys/fs/cgroup/*/walk-* -name cgroup.procs -exec cat {} + 2>/dev/null | sort -un); do kill -KILL "$id" 2>/dev/null; done
  # The network of each app still up when its agent went: pasta and the `sleep` that holds it name no folder, but began
  # in the walk's (pasta.sh). The first of a process namespace takes no other signal from outside.
  for id in $(pgrep -x pasta) $(pgrep -f '^sleep infinity$'); do grep -qzx "PWD=$WEFT_E2E\(/.*\)\?" "/proc/$id/environ" 2>/dev/null && kill -KILL "$id" 2>/dev/null; done
  for address in $PUBLIC; do ip address del "$address/32" dev lo 2>/dev/null; done
  find /sys/fs/cgroup/walk-* /sys/fs/cgroup/*/walk-* -depth -type d -exec rmdir {} + 2>/dev/null
  # Out of the way at once, then removed: hundreds of thousands of small files, which take a busy disk minutes.
  local gone; gone=$(mktemp -d "$WEFT_E2E.gone.XXXXXX")
  mv "$WEFT_E2E" /tmp/weft-e2e-pg "$gone/" 2>/dev/null
  if [ "${2:-}" = later ]; then rm -rf "$gone" & else rm -rf "$gone"; fi
}
if [ "${1:-}" = --stop ]; then stop "$(cd "$2" && pwd)"; exit 0; fi
# What an older walk left would be read as this one's (verdict.mjs), so it goes before anything can fail. One that ends with
# nothing walked leaves why.
if [ -z "${WALK_KEPT:-}" ]; then
  [ $# -eq 2 ] || { echo "usage: run.sh <tree> <out-dir>"; exit 2; }
  mkdir -p "$2" && rm -rf "$2"/{said,results,why.txt} || { echo "cannot remove what an older walk left in $2"; exit 2; }
  kept=$(mktemp)
  WALK_KEPT=1 "$HERE/$(basename "$0")" "$@" 2>&1 | tee -i "$kept"; code=${PIPESTATUS[0]}
  [ "$code" -eq 0 ] || compgen -G "$2/said/*.txt" > /dev/null || cp "$kept" "$2/why.txt"
  rm -f "$kept"; exit "$code"
fi
# Areas in a wave run side by side, each with projects and people of its own; the next wave starts when all have ended.
FIRST="people signin scopes site serves shop previews env folders kinds bodies links servers domains storage mcp clients tools networks firewall freeze limits market hygiene laptop held"
# After the crowd of the first: a picture of a page tens of thousands of pixels tall is seconds of one processor, which among
# all of those became the 20 s it may take (#957). The long ones still run by then, so the walk is no longer for it.
SECOND="abuse clouds dashboard website"
# Beside both, since what it waits for takes minutes.
LONG="failures cutoff meanwhile buttons webhooks intake certificates machines walls trees places ahead drains promoted billing installs"
# By itself: it puts into the database what no release here wrote, which on a tree that cannot take that breaks every list.
LAST="unread"
# A name that is no area's, or an area's that no wave has, would leave a walk of nothing, and one of nothing has no step that
# failed.
read -ra only <<< "${WALK_ONLY:-}"
for area in "${only[@]}"; do
  [ -f "$HERE/areas/$area.mjs" ] || { echo "WALK_ONLY: no area called $area; there are: $(cd "$HERE/areas" && printf '%s\n' *.mjs | sed 's/\.mjs$//' | tr '\n' ' ')"; exit 2; }
  case " $FIRST $SECOND $LONG $LAST " in *" $area "*) ;; *) echo "WALK_ONLY: no wave has $area, so nothing would walk it: add it to FIRST= in tools/walk/run.sh"; exit 2 ;; esac
done
# A view of the machine's files of its own, with a name or two more (own-view.sh says which, and why).
[ -n "${WALK_VIEW:-}" ] || WALK_VIEW=1 exec "$HERE/own-view.sh" "$HERE/$(basename "$0")" "$@"
TREE=$(cd "${1:?usage: walk.sh <tree> <out-dir>}" && pwd); mkdir -p "${2:?usage: walk.sh <tree> <out-dir>}"; OUT=$(cd "$2" && pwd)
export WALK_TREE=$TREE WALK_OUT=$OUT
START=$(date +%s)
say() { printf '%4ss  %s\n' "$(($(date +%s) - START))" "$*"; }

# ---- what it needs -------------------------------------------------------------------------------------------------
for b in weft-control-plane weft-agent weft-router weft; do
  [ -x "$TREE/target/debug/$b" ] || { echo "no $TREE/target/debug/$b: cargo build -p weft-control-plane -p weft-agent -p weft-router -p weft-cli"; exit 2; }
done
[ -d "$TREE/web/dashboard/out" ] || { echo "no $TREE/web/dashboard/out: (cd web && pnpm install --frozen-lockfile && pnpm --dir dashboard build)"; exit 2; }
if [ ! -d "$TREE/web/site/dist" ]; then
  say "building the marketing site"; (cd "$TREE" && "$HERE/as-caller.sh" --over web sh -c 'cd web && pnpm --dir site build') > /tmp/walk-site-build.log 2>&1 || { tail -20 /tmp/walk-site-build.log; exit 2; }
fi
MOTO=${WALK_MOTO:-$HOME/.cache/weft-walk/moto}
[ -x "$MOTO/bin/moto_server" ] || { say "installing moto in $MOTO"; mkdir -p "$(dirname "$MOTO")"; python3 -m venv "$MOTO" && "$MOTO/bin/pip" install -q 'moto[server]' || exit 2; }
# The picture of a preview takes Chrome, in an image made here once and kept: where every agent finds images, or, once
# each agent keeps its own, in the folder of the only one whose previews are looked at.
KEPT=${WALK_IMAGES:-$HOME/.cache/weft-walk/images}
chrome() { say "making Chrome's stand-in image"; sh "$TREE/tools/e2e/chrome-image.sh" "$KEPT" > /dev/null || echo "no screenshot image: previews' screenshots will say so"; }
# That one is made of the cloud sandbox's own Chrome. A machine without it takes the image a server does.
SHOOTS=(WEFT_SCREENSHOT_IMAGE=localhost/weft-try-cft:158)
[ -d "$(sed -n 's/^CFT=//p' "$TREE/tools/e2e/chrome-image.sh")" ] || { SHOOTS=(); chrome() { :; }; }
if grep -q image-builds "$TREE/tools/e2e/chrome-image.sh"; then
  [ -s "$KEPT/image-builds/base/store/overlay-images/images.json" ] || chrome
  # What most apps here start from, kept too: Docker Hub counts what an address asks of it, and refuses past a hundred
  # in six hours. The `walls` area's own server still pulls what it needs itself, through the build's wall.
  base() { buildah --root "$KEPT/image-builds/base/store" --runroot "$KEPT/image-builds/base/run" "$@"; }
  base images -q docker.io/library/node:22-alpine >/dev/null 2>&1 || base pull -q docker.io/library/node:22-alpine >/dev/null || echo "no node:22-alpine kept: the apps built from it ask Docker Hub"
else
  buildah images -q localhost/weft-try-cft:158 >/dev/null 2>&1 || chrome
  buildah images -q docker.io/library/node:22-alpine >/dev/null 2>&1 || buildah pull -q docker.io/library/node:22-alpine >/dev/null || echo "no node:22-alpine: the Dockerfile app will fail"
fi

# ---- the stack, from nothing ---------------------------------------------------------------------------------------
rm -rf "$OUT"/{raw,norm,shots,results,stack,said} "$OUT/steps.txt"; mkdir -p "$OUT"/{raw,norm,shots,results,stack,said}
# Whatever a run before left up, of this tree or another.
[ -f "$WEFT_E2E/walk/tree" ] && stop "$(cat "$WEFT_E2E/walk/tree")" later >/dev/null 2>&1
stop "$TREE" later >/dev/null 2>&1
mkdir -p "$WEFT_E2E/walk/pids"; echo "$TREE" > "$WEFT_E2E/walk/tree"; chmod 0711 "$WEFT_E2E"
for address in $PUBLIC; do ip address add "$address/32" dev lo || { echo "no $address on this machine's loopback: it takes root and iproute2"; exit 2; }; done
# This sandbox's own settings reach nothing Weft runs: no made-up cloud keys, and both the proxy's and Mozilla's roots.
unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY GH_TOKEN GITHUB_TOKEN
# Every script in tools/e2e/ would take its programs from that folder in target/, and not the ones looked for above.
unset WEFT_E2E_PROFILE
cat /usr/share/ca-certificates/mozilla/*.crt /root/.ccr/ca-bundle.crt > "$WEFT_E2E/roots.pem" 2>/dev/null
[ -s "$WEFT_E2E/roots.pem" ] && export SSL_CERT_FILE=$WEFT_E2E/roots.pem
# A machine shared with other work may have under a tenth of its disk free, below which an agent builds nothing.
export WEFT_DISK_FLOOR=${WEFT_DISK_FLOOR:-1}
umask 022
[ ! -d "$KEPT/image-builds" ] || { mkdir -p "$WEFT_E2E/data-a" && cp -a "$KEPT/image-builds" "$WEFT_E2E/data-a/"; }
"$TREE/tools/e2e/repos.sh" > "$OUT/stack/repos.log" 2>&1 || { cat "$OUT/stack/repos.log"; exit 2; }
(cd "$WEFT_E2E" && exec "$MOTO/bin/moto_server" -H 127.0.0.1 -p 5056) > "$OUT/stack/moto.log" 2>&1 & echo $! > "$WEFT_E2E/walk/pids/moto"
up() {
  # Open to sign-up, so people here get teams of their own; its rates out of the way of forty things at once (they
  # are held in the `limits` area, on a control plane of its own); one proxy trusted (127.0.0.9), as Cloudflare or a load
  # balancer would be, so a visitor's address can be given. Its router serves plain HTTP alone (one that also
  # serves HTTPS sends sign-in back over HTTPS whatever WEFT_ROUTER_SCHEME says): the `domains` area's own server has
  # HTTPS, with certificates over ACME.
  env "${SHOOTS[@]}" WEFT_E2E_WEB_RISK=1 WEFT_E2E_MEMORY_MB=65536 WEFT_OPEN_SIGN_UP=1 \
    WEFT_STORAGE_PRIVATE_ENDPOINTS=1 WEFT_GITHUB_TOKEN=stand-in WEFT_TRUSTED_PROXIES=127.0.0.9/32 \
    WEFT_API_LIMIT=100000/60 WEFT_TEAM_API_LIMIT=100000/60 WEFT_SERVER_API_LIMIT=100000/60 \
    "$TREE/tools/e2e/up.sh"
}
# On a shared machine another program's outgoing connection may hold one of the stack's fixed ports for a moment.
# Where up.sh started nothing, what answers is another checkout's.
for try in 1 2 3 4; do
  said=$OUT/stack/up.log
  if up > "$said" 2>&1; then
    curl -fs --noproxy '*' -o /dev/null http://127.0.0.1:4700/healthz && { try=up; break; }
    said=$WEFT_E2E/cp.log
  fi
  say "the stack did not start ($(tail -1 "$said" | cut -c1-200)); again"; sleep 5
done
[ "$try" = up ] || { cat "$OUT/stack/up.log"; stop "$TREE" >/dev/null 2>&1; exit 2; }
say "$(grep '^up: ' "$OUT/stack/up.log")"
# A stand-in that found its port taken has gone, and what answers there is another run's: of an older tree, or an older key.
taken=$(grep -l EADDRINUSE "$WEFT_E2E"/*.log 2>/dev/null)
[ -z "$taken" ] || { echo "something else holds the port of: $(basename -a $taken | tr '\n' ' ')(pgrep -af tools/e2e says what)"; stop "$TREE" > /dev/null 2>&1; exit 2; }
# Until srv_a has called in, a deploy says there is no server for it.
(umask 077; printf 'Authorization: Bearer %s\n' "$(cat "$WEFT_E2E/token")" > "$WEFT_E2E/walk/operator")
for _ in $(seq 60); do
  curl -fs --noproxy '*' -H "@$WEFT_E2E/walk/operator" http://127.0.0.1:4700/v1/servers | grep -q '"srv_a"' && break
  sleep 1
done

# ---- the areas -----------------------------------------------------------------------------------------------------
# A machine shared with other work is slow: every wait is WALK_PATIENCE times what a quiet one needs.
export WALK_PATIENCE=${WALK_PATIENCE:-2}; AREA_LIMIT=$((540 * WALK_PATIENCE))
wanted() { [ -z "${WALK_ONLY:-}" ] || case " $WALK_ONLY " in *" $1 "*) true ;; *) false ;; esac; }
wave() {
  local pids=() names=() i
  for area in "$@"; do
    [ -f "$HERE/areas/$area.mjs" ] && wanted "$area" || continue
    # An area that never ends is stopped, and its steps so far count.
    timeout -k 5 "$AREA_LIMIT" node --no-warnings "$HERE/areas/$area.mjs" > "$OUT/said/$area.txt" 2>&1 &
    pids+=($!); names+=("$area")
  done
  for i in "${!pids[@]}"; do wait "${pids[$i]}" || echo "[${names[$i]}] FAIL     the area ended early ($?): $(tail -1 "$OUT/said/${names[$i]}.txt")" >> "$OUT/said/${names[$i]}.txt"; done
}
if [ -n "${WALK_KEEP:-}" ]; then trap 'say "the stack is still up: tools/walk.sh --stop"' EXIT; else trap 'stop "$TREE" > "$OUT/stack/down.log" 2>&1' EXIT; fi
# shellcheck disable=SC2086
wave $LONG & long=$!
wave $FIRST; say "first wave done"
wave $SECOND; say "second wave done"
wait "$long"; say "the long one done"
wave $LAST; say "the last done"

# ---- what the stack said of itself, and the summary ------------------------------------------------------------------
cp "$WEFT_E2E"/*.log "$WEFT_E2E"/walk/*.log "$OUT/stack/" 2>/dev/null
node "$HERE/summary.mjs" "$OUT" "$(($(date +%s) - START))"
