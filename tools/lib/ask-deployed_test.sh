#!/usr/bin/env bash
# What tools/lib/ask-deployed.sh takes for an app's answer, and what `deploy_entry` in tools/conformance-test.sh makes
# of it: a deployment reads `ready` before production moves to it, and the server takes the new routing table after that
# (specs/tla/GoingLive.tla), so a router that says there is no app is asked again (issue 2334). Run by `cargo xtask
# check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
tmp=$(mktemp -d)
standin=
trap '[ -z "$standin" ] || kill "$standin"; rm -rf "$tmp"' EXIT
fail() { echo "ask-deployed_test: $*" >&2; exit 1; }
is() { [ "$2" = "$3" ] || fail "$1: \"$2\", not \"$3\""; }

# A router that answers by the host it is asked for, and writes each one down.
cat >"$tmp/router.py" <<'PY'
import http.server, os, sys
tmp = sys.argv[1]
asked = {}
class Router(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        host = self.headers["Host"]
        asked[host] = asked.get(host, 0) + 1
        with open(f"{tmp}/asked", "a") as file:
            file.write(host + "\n")
        nowhere = (404, f"No app is deployed at {host}.\n")
        status, body = {
            "late.test": nowhere if asked[host] <= 2 else (200, "the app\n"),
            "own.test": (404, "Nothing at /.\nNo app is deployed at a guess.\n"),
            "broken.test": (500, "broken\n"),
        }.get(host, nowhere)
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body.encode())
    def log_message(self, *_):
        pass
server = http.server.HTTPServer(("127.0.0.1", 0), Router)
with open(f"{tmp}/port.new", "w") as file:
    file.write(str(server.server_port))
os.rename(f"{tmp}/port.new", f"{tmp}/port")
server.serve_forever()
PY
python3 -I "$tmp/router.py" "$tmp" &
standin=$!
for _ in $(seq 1 300); do [ ! -f "$tmp/port" ] || break; sleep 0.1; done
[ -f "$tmp/port" ] || fail "the stand-in router did not start"
ROUTER=$(cat "$tmp/port")
times() { grep -cxF "$1" "$tmp/asked" || true; }

# shellcheck source=tools/lib/ask-deployed.sh
. "$here/ask-deployed.sh"
# <host> <router's port> <seconds>: the status, whether it is an app's answer, and the last answer's body
asks() {
  local code answer=app
  code=$(weft_ask_deployed "http://127.0.0.1:$2" "$1" "$tmp/answer" "$3") || answer=none
  echo "$code $answer: $(cat "$tmp/answer")"
}
is "a router that learns of the app late" "$(asks late.test "$ROUTER" 60)" "200 app: the app"
is "times it was asked" "$(times late.test)" 3
is "an app's own 404" "$(asks own.test "$ROUTER" 60)" "404 app: $(printf 'Nothing at /.\nNo app is deployed at a guess.')"
is "times it was asked" "$(times own.test)" 1
is "an app that breaks" "$(asks broken.test "$ROUTER" 60)" "500 none: broken"
is "times it was asked" "$(times broken.test)" 1
# The clock is held: each `sleep` is one second, so a busy machine asks as often as a quiet one.
held() (
  unset SECONDS
  SECONDS=0
  sleep() { SECONDS=$((SECONDS + 1)); }
  asks "$@"
)
is "a router that never learns of the app" "$(held never.test "$ROUTER" 2)" "404 none: No app is deployed at never.test."
is "times it was asked" "$(times never.test)" 3
# Port 1 has nobody: what was answered before is not taken for its answer.
is "no answer" "$(asks own.test 1 60)" "000 none: "

# The conformance run's own functions, with a `weft` whose project is its host's first word and whose newest deployment
# reads each line of $tmp/reads in turn, and the last one from then on.
for name in status_of deploy_entry; do
  whole="/^$name() {/,/^}/p"
  eval "$(sed -n "$whole" "$root/tools/conformance-test.sh")"
  declare -F "$name" >/dev/null || fail "tools/conformance-test.sh has no $name"
done
ROOT=$root R=$tmp MINUTES=1
export ROOT R MINUTES ROUTER
weft() {
  case "$*" in
    "deploy "*) ;;
    "--json projects get "*) printf '{"url": "http://%s.test"}\n' "$4" ;;
    "--json deployments list "*)
      head -1 "$R/reads"
      # A Mac's `wc` puts spaces before its number, and its `sed -i` wants a suffix.
      [ "$(wc -l <"$R/reads")" -eq 1 ] || { sed 1d "$R/reads" >"$R/rest" && mv "$R/rest" "$R/reads"; } ;;
    *) fail "asked for: weft $*" ;;
  esac
}
eval "$(declare -f weft_ask_deployed | sed '1s/.*/asked_for_long ()/')"
weft_ask_deployed() { asked_for_long "$1" "$2" "$3" 1; }
sleep() { command sleep 0.05; }
entry() { # <project> <what its newest deployment reads>...
  local project=$1
  shift
  printf '%s\n' "$@" >"$R/reads"
  : >"$tmp/asked"
  deploy_entry "$project"
  # shellcheck disable=SC2154
  echo "$outcome, $code, $why"
}
building='[{"id": "dpl_2", "status": "building"}]'
going='[{"id": "dpl_2", "status": "ready", "going_live": true}]'
ready='[{"id": "dpl_2", "status": "ready"}]'
is "an app's own 404" "$(entry own "$building" "$going" "$going" "$ready")" "deployed, 404, "
is "deployments read before it was asked" "$(cat "$R/reads")" "$ready"
is "an app that breaks" "$(entry broken "$ready")" "not deployed, 500, ready, and the router answered 500"
is "an app the router never learns of" "$(entry never "$ready")" "not deployed, 404, ready, and the router answered 404"
is "an app that never goes live" "$(entry own "$building" "$going")" "not deployed, -, ready, and still to go live after 1 minutes"
is "times it was asked" "$(times own.test)" 0
echo "ask-deployed_test: ok"
