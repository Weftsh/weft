#!/bin/bash
# The dynamic scan (PRD, "Testing strategy": Security, ZAP; decision 0119), run by the heavy suites' workflow and by
# hand:
#
#   tools/zap-scan.sh
#
# This tree is built and run as a server runs it: a control plane with its data in memory (and the dashboard's files,
# where web/dashboard/out holds a build), an agent and a router serving a static site with an image the router
# optimises, an app, and that app's preview, which asks who you are. Then ZAP, by the plan in tools/zap/plan.yaml,
# reads every operation from the OpenAPI document the control plane serves and attacks each with the operator's token,
# and spiders and attacks what the router serves. The scan fails on any alert of medium risk or more that
# tools/zap/accepted.tsv does not accept with a reason. ZAP's reports go to target/zap-scan (zap.json, zap.html).
#
# ZAP runs from its image ($ZAP_IMAGE) under docker, or as $ZAP_COMMAND when it is set (a zap.sh of your own, which
# must resolve the three names below to 127.0.0.1). The control plane's vendors are a closed port, so nothing
# the scan sends it reaches GitHub, a cloud or Vercel. Its ports (control plane :4780, router :8180) and folders are its
# own, so the e2e stack can stay up beside it. Logs go to target/zap-scan/log. Needs git, python3, openssl, curl, ss.
set -eEuo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=${WEFT_ZAP_DIR:-$ROOT/target/zap-scan}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
ZAP_IMAGE=${ZAP_IMAGE:-ghcr.io/zaproxy/zaproxy:2.16.1}
CP=4780 ROUTER=8180
LOG=$U/log
for port in $CP $ROUTER; do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another scan running?" >&2; exit 1; fi
done
if [ -n "${ZAP_COMMAND:-}" ]; then DOCKER=no
elif docker info > /dev/null 2>&1; then DOCKER=yes
else
  echo "ZAP runs under docker, or as ZAP_COMMAND (a zap.sh of your own): neither is here" >&2
  exit 1
fi
umask 077
mkdir -p "$LOG" && rm -rf "${LOG:?}"/* "$U/work"

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
fail() { say "FAILED: $*"; exit 1; }
wait_for() { # <what> <seconds> <command...>: until the command succeeds
  local what=$1 seconds=$2; shift 2
  for _ in $(seq 1 $((seconds * 5))); do "$@" > /dev/null 2>&1 && return 0; sleep 0.2; done
  fail "$what, not within $seconds s"
}

say "building this tree"
(cd "$ROOT" && cargo build --locked -q -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
B=$CARGO_TARGET_DIR/debug

R=$(mktemp -d /tmp/weft-zap.XXXXXX) && chmod 0755 "$R"
D=$R/data
mkdir -p "$D" && chmod 0755 "$D"
PIDS=()
cleanup() {
  local status=$? pid
  set +e
  for pid in "${PIDS[@]}"; do kill "$pid" 2> /dev/null; done
  for pid in "${PIDS[@]}"; do while kill -0 "$pid" 2> /dev/null && [ "$(cut -d' ' -f3 "/proc/$pid/stat" 2> /dev/null)" != Z ]; do sleep 0.1; done; done
  for pid in $(pgrep -u "$(id -u)" . 2> /dev/null); do
    case "$(readlink "/proc/$pid/cwd" 2> /dev/null)" in "$D"/*) kill "$pid" 2> /dev/null || true ;; esac
  done
  if [ "$status" = 0 ]; then rm -rf "$R"; else echo "the run's folder is kept for reading: $R" >&2; fi
}
trap cleanup EXIT
for secret in token agent-token secret-key; do openssl rand -hex 32 > "$R/$secret"; done

# The repositories: a static site with an image, and an app with a branch whose preview is protected.
commit() { git -C "$1" add -A && git -C "$1" -c user.name=zap -c user.email=zap@example.com commit -qm "$2"; }
mkdir -p "$R/git/acme" "$R/work/site/public" "$R/work/shop"
echo '{ "outputDirectory": "public", "images": { "sizes": [64, 128], "remotePatterns": [{ "hostname": "example.com" }] } }' \
  > "$R/work/site/vercel.json"
cat > "$R/work/site/public/index.html" << 'HTML'
<!doctype html><title>site</title><h1>site</h1><img src="/_vercel/image?url=%2Flogo.png&amp;w=64&amp;q=75" alt="">
<a href="/about.html">about</a>
HTML
echo '<!doctype html><title>about</title><p>about</p>' > "$R/work/site/public/about.html"
python3 -c 'import struct, sys, zlib
def chunk(kind, data): return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = b"".join(b"\0" + b"\xc8\x50\x28" * 128 for _ in range(128))
sys.stdout.buffer.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 128, 128, 8, 2, 0, 0, 0))
  + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))' > "$R/work/site/public/logo.png"
echo 'web: python3 server.py' > "$R/work/shop/Procfile"
cat > "$R/work/shop/server.py" << 'PY'
import http.server, os
class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = b"<!doctype html><title>shop</title><p>shop</p>"
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Answer).serve_forever()
PY
for app in site shop; do git -C "$R/work/$app" init -q -b main && commit "$R/work/$app" v1; done
git -C "$R/work/shop" checkout -q -b feature && echo '# feature' >> "$R/work/shop/server.py" && commit "$R/work/shop" feature
for app in site shop; do git clone -q --bare "$R/work/$app" "$R/git/acme/$app.git"; done

weft() { WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$CP "$B/weft" "$@"; }
host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
preview_of() { weft --json deployments list "$1" | python3 "$ROOT/tools/lib/host_from_json.py" --branch "$2"; }
ready() { # <project> <branch>
  weft --json deployments list "$1" | python3 -c 'import json,sys; sys.exit(0 if any(d["branch"] == sys.argv[1] and d["status"] == "ready" for d in json.load(sys.stdin)) else 1)' "$2"
}
status_of() { # <host>: what the router answers a browser on it
  curl -s --noproxy '*' --max-time 5 -o /dev/null -w '%{http_code}' -H "Host: $1" -H 'Accept: text/html' "http://127.0.0.1:$ROUTER/"
}
answers() { [ "$(status_of "$1")" = "$2" ]; }
agent_online() { weft --json servers list | python3 -c 'import json,sys; sys.exit(0 if any(s["id"] == "srv_zap" and s["status"] == "online" for s in json.load(sys.stdin)) else 1)'; }
# Fill free hosts into the ZAP plan (decision 0195); escape dots for includePaths regexes.
write_plan() { # <out>
  python3 - "$ROOT/tools/zap/plan.yaml" "$1" "$SITE_HOST" "$SHOP_HOST" "$PREVIEW_HOST" << 'PY'
import re, sys
src, dst, site, shop, preview = sys.argv[1:]
text = open(src).read()
for key, host in (("SITE", site), ("SHOP", shop), ("PREVIEW", preview)):
    text = text.replace(f"__{key}_HOST__", host).replace(f"__{key}_HOST_RE__", re.escape(host))
open(dst, "w").write(text)
PY
}

DASHBOARD=()
if [ -f "$ROOT/web/dashboard/out/index.html" ]; then
  DASHBOARD=(WEFT_DASHBOARD_DIR="$ROOT/web/dashboard/out")
else
  say "the dashboard is not built (pnpm --dir web/dashboard build): the control plane is scanned without it"
fi
# Sign-in with GitHub is on (the stand-in's public client id and secret), so a preview sends a browser to sign in;
# GitHub itself is the closed port.
CLOSED=http://127.0.0.1:9
(export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key")
  exec env "${DASHBOARD[@]}" WEFT_LISTEN=127.0.0.1:$CP WEFT_PUBLIC_URL=http://127.0.0.1:$CP \
    WEFT_GITHUB_CLIENT_ID=stand-in WEFT_GITHUB_CLIENT_SECRET=stand-in WEFT_GITHUB_URL=$CLOSED WEFT_GITHUB_API_URL=$CLOSED \
    WEFT_DIGITALOCEAN_API_URL=$CLOSED WEFT_HETZNER_API_URL=$CLOSED WEFT_VULTR_API_URL=$CLOSED \
    WEFT_VERCEL_API_URL=$CLOSED "$B/weft-control-plane") >> "$LOG/control-plane.log" 2>&1 &
PIDS+=($!)
wait_for "the control plane answering on :$CP" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$CP/healthz"
(umask 022 && cd "$D" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
  exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP WEFT_SERVER_ID=srv_zap \
    WEFT_DATA_DIR="$D" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB=4096 \
    WEFT_ROUTER_URL=http://127.0.0.1:$ROUTER "$B/weft-agent") >> "$LOG/agent.log" 2>&1 &
PIDS+=($!)
(umask 022 && cd "$D" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_DATA_DIR="$D" \
  WEFT_ROUTER_LISTEN=127.0.0.1:$ROUTER "$B/weft-router") >> "$LOG/router.log" 2>&1 &
PIDS+=($!)
wait_for "the router answering on :$ROUTER" 30 curl -s --noproxy '*' -o /dev/null "http://127.0.0.1:$ROUTER/"
wait_for "the agent calling in" 60 agent_online
for app in site shop; do weft projects create "$app" --repo "acme/$app" > /dev/null && weft deploy "$app" > /dev/null; done
weft deploy shop --branch feature > /dev/null
for app in site:main shop:main shop:feature; do wait_for "${app/:/ at } built and ready" 300 ready "${app%:*}" "${app#*:}"; done
SITE_HOST=$(host_of site) SHOP_HOST=$(host_of shop) PREVIEW_HOST=$(preview_of shop feature)
HOSTS=("$SITE_HOST" "$SHOP_HOST" "$PREVIEW_HOST")
wait_for "the site answering" 60 answers "$SITE_HOST" 200
wait_for "the app answering" 60 answers "$SHOP_HOST" 200
wait_for "the preview sending a browser to sign in" 60 answers "$PREVIEW_HOST" 303
say "✓ the control plane, an agent and a router, with a static site, an app and its protected preview"

W=$U/work
mkdir -p "$W" && chmod 0777 "$W"
write_plan "$W/plan.yaml"
export ZAP_AUTH_HEADER_VALUE="Bearer $(cat "$R/token")" ZAP_AUTH_HEADER_SITE=127.0.0.1:$CP
zap=0
if [ "$DOCKER" = yes ]; then
  ADD_HOSTS=()
  for host in "${HOSTS[@]}"; do ADD_HOSTS+=(--add-host "$host:127.0.0.1"); done
  say "ZAP ($ZAP_IMAGE): the API, the dashboard and what the router serves"
  docker run --rm --network host "${ADD_HOSTS[@]}" -e ZAP_AUTH_HEADER_VALUE -e ZAP_AUTH_HEADER_SITE -v "$W:/zap/wrk:rw" \
    "$ZAP_IMAGE" zap.sh -cmd -autorun /zap/wrk/plan.yaml > "$LOG/zap.log" 2>&1 || zap=$?
else
  sed -i "s#/zap/wrk#$W#g" "$W/plan.yaml"
  say "ZAP ($ZAP_COMMAND): the API, the dashboard and what the router serves"
  "$ZAP_COMMAND" -cmd -autorun "$W/plan.yaml" > "$LOG/zap.log" 2>&1 || zap=$?
fi
unset ZAP_AUTH_HEADER_VALUE
# ZAP ends with 2 when a job only warned (a spider that found nothing new, say), and with 1 when a job failed.
[ "$zap" = 0 ] || [ "$zap" = 2 ] || { tail -40 "$LOG/zap.log" >&2; fail "ZAP ended with $zap"; }
[ -f "$W/zap.json" ] || fail "ZAP wrote no report"
cp "$W/zap.json" "$W/zap.html" "$U/"

python3 - "$U/zap.json" "$ROOT/tools/zap/accepted.tsv" << 'PY' || fail "ZAP found what tools/zap/accepted.tsv does not accept"
import fnmatch, json, sys
report, accepted_file = sys.argv[1:]
# Each line: the alert (its plugin id, or its alertRef for one of a plugin's alerts), the hosts it is accepted on (a
# glob), and why.
accepted = []
for line in open(accepted_file):
    line = line.rstrip("\n")
    if line and not line.startswith("#"):
        alert, hosts, reason = line.split("\t", 2)
        accepted.append((alert, hosts, reason))
def acceptance(alert, host):
    for entry in accepted:
        if alert["pluginid"] == entry[0] or alert.get("alertRef") == entry[0]:
            if fnmatch.fnmatchcase(host, entry[1]):
                return entry
    return None
risk = {"0": "informational", "1": "low", "2": "medium", "3": "high"}
refused, used = [], set()
for site in json.load(open(report)).get("site", []):
    print(site["@name"])
    for alert in sorted(site.get("alerts", []), key=lambda a: -int(a["riskcode"])):
        uri = alert["instances"][0]["uri"] if alert.get("instances") else ""
        mark = ""
        if int(alert["riskcode"]) >= 2:
            entry = acceptance(alert, site.get("@host", ""))
            if entry:
                used.add(entry)
                mark = f"  (accepted: {entry[2]})"
            else:
                refused.append(alert)
                mark = "  <- not accepted"
        ref = alert.get("alertRef", alert["pluginid"])
        print(f"  {risk[alert['riskcode']]:>13} {ref:>8} {alert['alert']}, {alert['count']} times, as {uri}{mark}")
for entry in accepted:
    if entry not in used:
        print(f"accepted but not found any more, so it can go from accepted.tsv: {entry[0]} on {entry[1]}")
sys.exit(1 if refused else 0)
PY
say "✓ no alert of medium risk or more that tools/zap/accepted.tsv does not accept (target/zap-scan/zap.html)"
