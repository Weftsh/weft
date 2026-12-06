#!/bin/bash
# A certificate for HOST from the stack's throwaway authority ($E/ca, made by up.sh), put where srv_a's router keeps
# certificates (data-a/certs/HOST.json), and the router started again with HTTPS on :8443 to serve it: what the
# router's ACME client and Let's Encrypt do on a server, for the domain checks of decision 0098. Never for production;
# the authority's key stays in $E/ca, readable by this user alone.
# Usage: tools/e2e/cert.sh HOST
set -eu
HOST=${1:?usage: tools/e2e/cert.sh HOST}
E=${WEFT_E2E:-/tmp/weft-e2e}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
umask 077
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=$HOST" \
  -keyout "$WORK/key.pem" -out "$WORK/req.pem" 2>/dev/null
printf 'subjectAltName=DNS:%s\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n' "$HOST" > "$WORK/ext"
openssl x509 -req -in "$WORK/req.pem" -CA "$E/ca/ca.pem" -CAkey "$E/ca/ca.key" -CAcreateserial -days 30 \
  -extfile "$WORK/ext" -out "$WORK/cert.pem" 2>/dev/null
mkdir -p "$E/data-a/certs"
python3 - "$WORK" "$E/data-a/certs/$HOST.json" <<'PY'
import json, sys, time
work, out = sys.argv[1], sys.argv[2]
kept = {
    "chain_pem": open(f"{work}/cert.pem").read(),
    "key_pem": open(f"{work}/key.pem").read(),
    "not_after": int((time.time() + 29 * 86400) * 1000),
}
open(out, "w").write(json.dumps(kept))
PY
WEFT_E2E_HTTPS=1 "$ROOT/tools/e2e/router.sh"
echo "$HOST's certificate is served on :8443"
