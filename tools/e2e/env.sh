E=${WEFT_E2E:-/tmp/weft-e2e}
W=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/target/${WEFT_E2E_PROFILE:-debug}/weft
# The machine's own cloud keys, a cloud session's made-up ones too: `weft` takes them over a secret piped in (decision 0046).
unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY
export WEFT_TOKEN=$(cat $E/token) WEFT_API_URL=http://127.0.0.1:4700
HOST_FROM_JSON=$(cd "$(dirname "${BASH_SOURCE[0]}")/../lib" && pwd)/host_from_json.py
# The address of the project that a host without its scope names (decision 0195), or $1 as it is when it names none.
# Any other name is no project's bare host, and does not wait for the control plane: loops of `r` time what an app answers.
host() { case $1 in *.weft.localhost) $W --json projects list 2>/dev/null | python3 "$HOST_FROM_JSON" --bare "$1" 2>/dev/null || echo "$1" ;; *) echo "$1" ;; esac; }
# A request through srv_a's router, by host name.
r() { curl -s --noproxy '*' --max-time 30 -H "Host: $(host "$1")" "http://127.0.0.1:8080$2" "${@:3}"; }
# Waits for the newest deployment of $1 to finish, and shows it.
ready() { for i in $(seq 1 120); do s=$($W deployments list $1 --json | python3 -c "import sys,json; d=json.load(sys.stdin); print(d[0]['status'] if d else 'none')"); [ "$s" = ready ] || [ "$s" = failed ] && break; sleep 1; done; $W deployments list $1 | head -3; }
