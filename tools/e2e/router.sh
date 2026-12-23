#!/bin/bash
# Starts srv_a's router, stopping the one before: on :8080, and with WEFT_E2E_HTTPS=1 on :8443 too, serving the
# certificates in data-a/certs (tools/e2e/cert.sh puts a domain's there). Its ACME directory leads nowhere, so a host
# it has no certificate for is refused, and asked again an hour later, as Let's Encrypt refuses one whose DNS points
# elsewhere; with WEFT_E2E_ACME=1 too, it is the ACME stand-in's (tools/e2e/acme.mjs), which issues for every name the
# router proves, the previews wildcard by DNS-01 among them. Visitors still reach it over plain HTTP on :8080, which
# sign-in sends them back on.
set -u
E=${WEFT_E2E:-/tmp/weft-e2e}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
BIN=$ROOT/target/${WEFT_E2E_PROFILE:-debug}
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
weft_e2e_stop_programs router && sleep 0.5
cd $E
if [ "${WEFT_E2E_HTTPS:-0}" = 1 ]; then
  export WEFT_ROUTER_TLS_LISTEN=127.0.0.1:8443 WEFT_ROUTER_SCHEME=http WEFT_ACME_DIRECTORY=http://127.0.0.1:9/directory
fi
if [ "${WEFT_E2E_ACME:-0}" = 1 ]; then
  export WEFT_ROUTER_TLS_LISTEN=127.0.0.1:8443 WEFT_ROUTER_SCHEME=http \
    WEFT_ACME_DIRECTORY=https://localhost:14000/directory WEFT_ACME_ROOT=$E/ca/ca.pem
fi
WEFT_DATA_DIR=$E/data-a WEFT_ROUTER_LISTEN=127.0.0.1:8080 nohup $BIN/weft-router >> router-a.log 2>&1 &
for i in $(seq 1 50); do curl -s --noproxy '*' -o /dev/null http://127.0.0.1:8080/ && break; sleep 0.1; done
