E=${WEFT_E2E:-/tmp/weft-e2e}
W=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/target/${WEFT_E2E_PROFILE:-debug}/weft
export WEFT_TOKEN=$(cat $E/token) WEFT_API_URL=http://127.0.0.1:4700
# A request through srv_a's router, by host name.
r() { curl -s --noproxy '*' --max-time 30 -H "Host: $1" "http://127.0.0.1:8080$2" "${@:3}"; }
# Waits for the newest deployment of $1 to finish, and shows it.
ready() { for i in $(seq 1 120); do s=$($W deployments list $1 --json | python3 -c "import sys,json; d=json.load(sys.stdin); print(d[0]['status'] if d else 'none')"); [ "$s" = ready ] || [ "$s" = failed ] && break; sleep 1; done; $W deployments list $1 | head -3; }
