#!/bin/bash
# The timed setup scenarios (PRD, "Cucumber features": a fresh Ubuntu server connected over SSH runs the agent in under
# 2 minutes, and self-hosting reaches a first deploy in under 10; "Goals": a server connected to its first live URL in
# under 5 minutes, later deploys under 3; decision 0123), run by the heavy suites' workflow and by hand. It carries out
# specs/features/timed.feature, saying each step as it holds.
#
#   tools/timed-test.sh build          this tree built and published as releases 0.0.1 and 0.0.2, by a user with cargo
#   sudo tools/timed-test.sh ssh-install   on a fresh server: a control plane installs Weft on it over SSH
#   sudo tools/timed-test.sh first-live    the same, then a Next.js app (tools/timed/next-app) deployed and changed
#   sudo tools/timed-test.sh self-host     on a fresh server: install/self-host.sh, then a first deploy, then the
#                                          script again to upgrade to 0.0.2, to go back to 0.0.1, and to change
#                                          the secret key
#
# Each timed part installs Weft on the machine it runs on, as root, as systemd services, so it needs a fresh Ubuntu or
# Debian server: GitHub's runners are one, and each part runs on a runner of its own. It refuses a machine with Weft on
# it already. Everything a person's server would download is downloaded (apt's packages, Postgres), but the release
# itself is this tree, built (`build`, not timed) with a release key made for the test and served from 127.0.0.1:4784
# as the Release workflow publishes one. ssh-install starts its own sshd on 127.0.0.1:2283, which takes root with the
# key Weft makes, and a control plane on 127.0.0.1:4783 with its data in memory that may reach servers at private
# addresses (WEFT_SSH_PRIVATE_ADDRESSES); the clock runs from connecting the server to its agent calling in. first-live
# goes on from there: the Next.js app is deployed from a folder (`weft deploy --folder`, as a repository's files are
# sent) and built on the server from nothing (Node, npm's downloads, `next build`), its clock running from connecting
# the server to the app answering through the router; then a change to its page is deployed, the clock running from
# that deploy to the change answering.
# self-host runs install/self-host.sh as its first line says, then deploys a folder with the weft command it
# installed; the clock runs from the script's start to the site answering through the router. Then, untimed, it runs
# the script again as a self-hoster upgrades, naming 0.0.2, and again naming 0.0.1 to go back (decision 0175), with a
# visitor asking for the site throughout, every answer counted. Then it changes the secret key with the script's
# rotate-secret-key (decision 0176), once to switch and again, after the site is deployed again, to end the change,
# visitors on the site throughout. Logs and each step's time go to target/timed-test/log.
# Needs git, python3, openssl, curl and ss, and sshd for ssh-install.
set -eEuo pipefail
PART=${1:-}
case "$PART" in build | ssh-install | first-live | self-host) ;; *)
  echo "usage: $0 build | ssh-install | first-live | self-host" >&2
  exit 2
  ;;
esac
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=${WEFT_TIMED_DIR:-$ROOT/target/timed-test}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
VERSION=0.0.1 NEXT=0.0.2 CP=4783 WWW=4784 SSH=2283
TARGET=$([ "$(uname -m)" = aarch64 ] && echo aarch64 || echo x86_64)-unknown-linux-musl
OUT=$U/www/v$VERSION
LOG=$U/log
mkdir -p "$LOG"

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
holds() { say "✓ $*"; }
fail() { say "FAILED: $*"; exit 1; }
now() { date +%s.%N; }
since() { python3 -c "import sys; print(f'{float(sys.argv[2]) - float(sys.argv[1]):.1f}')" "$1" "$(now)"; }
within() { python3 -c "import sys; sys.exit(0 if float(sys.argv[1]) < float(sys.argv[2]) else 1)" "$1" "$2"; }

# The key's public half, raw and in hexadecimal, as the Release workflow builds it into the agent and self-host.sh.
release_key() { openssl pkey -in "$U/release.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'; }

if [ "$PART" = build ]; then
  [ -f "$ROOT/web/dashboard/out/index.html" ] ||
    fail "the dashboard is not built: pnpm --dir web install && pnpm --dir web/dashboard build"
  mkdir -p "$U" && chmod 0755 "$U"
  [ -f "$U/release.pem" ] || (umask 077 && openssl genpkey -algorithm ed25519 -out "$U/release.pem" 2> /dev/null)
  PUB=$(release_key)
  B=$CARGO_TARGET_DIR/debug pack=$U/pack
  rm -rf "$U/www"
  publish() { # <version>: this tree built as that release and published beside the others
    local v=$1 out=$U/www/v$1
    say "building this tree as release $v"
    (cd "$ROOT" && WEFT_VERSION=$v WEFT_RELEASE_PUBLIC_KEY=$PUB \
      cargo build --locked -q -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
    rm -rf "$pack" && mkdir -p "$out" "$pack/server" "$pack/control-plane"
    cp "$B/weft-agent" "$B/weft-router" "$pack/server/"
    cp "$B/weft-control-plane" "$B/weft" "$pack/control-plane/"
    cp -R "$ROOT/web/dashboard/out" "$pack/control-plane/dashboard"
    chmod -R a+rX "$pack" && chmod 0755 "$pack"/server/* "$pack"/control-plane/weft*
    tar --sort=name --owner=0 --group=0 --numeric-owner -C "$pack/server" \
      -czf "$out/weft-$v-$TARGET.tar.gz" weft-agent weft-router
    tar --sort=name --owner=0 --group=0 --numeric-owner -C "$pack/control-plane" \
      -czf "$out/weft-control-plane-$v-$TARGET.tar.gz" weft-control-plane weft dashboard
    (cd "$out" && sha256sum -- weft-*.tar.gz > SHA256SUMS)
    openssl pkeyutl -sign -inkey "$U/release.pem" -rawin -in "$out/SHA256SUMS" -out "$out/SHA256SUMS.sig"
    rm -rf "$pack"
    say "release $v published in $out"
  }
  # The next release first, for self-host to upgrade to and go back from; this one last, as every part installs it
  # and runs its control plane and weft command.
  publish "$NEXT"
  publish "$VERSION"
  cp "$B/weft" "$B/weft-control-plane" "$U/" && chmod -R a+rX "$U/www" "$U/weft" "$U/weft-control-plane"
  exit 0
fi

[ "$(id -u)" = 0 ] || fail "run this as root (sudo), on a fresh server Weft may be installed on"
[ -f "$OUT/SHA256SUMS" ] && [ -f "$U/www/v$NEXT/SHA256SUMS" ] || fail "no releases to install: run $0 build first"
for path in /etc/weft /var/lib/weft /etc/systemd/system/weft-agent.service; do
  [ -z "$(ls -A "$path" 2> /dev/null)" ] || fail "Weft is on this machine already ($path): this is for a fresh server"
done
for port in $CP $WWW $SSH; do
  if ss -ltnH "sport = :$port" | grep -q .; then fail "port $port is taken: is another timed test running?"; fi
done
rm -f "$LOG"/*.log
# The run's own folder: its secrets, readable by root alone, where no one else may write (sshd's StrictModes refuses a
# key under /tmp).
R=$(mktemp -d /run/weft-timed.XXXXXX)
PIDS=()
cleanup() {
  local status=$?
  # What cleanup tries may fail (a visitor that has already left is killed again): set -E would hand that to the ERR
  # trap, which would print FAILED in a run that passed.
  set +e
  trap - ERR
  [ "$status" = 0 ] || journalctl -u weft-agent -u weft-router -u weft-control-plane --no-pager > "$LOG/journal.log" 2>&1
  [ "$status" = 0 ] || cp /var/log/weft-*.log "$LOG/" 2> /dev/null
  if [ "$status" != 0 ]; then
    # In the job's own log too, where the artifact cannot be fetched: what the routers, the agent and the installs said.
    echo "--- the router's last lines"
    journalctl -u weft-router --no-pager -o short-precise 2> /dev/null | tail -n 60
    echo "--- the agent's last lines"
    journalctl -u weft-agent --no-pager -o short-precise 2> /dev/null | tail -n 30
    echo "--- what the installs said of the router"
    grep -h "router" "$LOG"/install.log "$LOG"/self-host*.log 2> /dev/null | tail -n 20
    # An install that stops before the router is in place says why only in its own log, and the control plane's.
    for said in "$LOG"/install.log "$LOG"/self-host*.log "$LOG"/control-plane.log "$LOG"/sshd.log; do
      [ -s "$said" ] || continue
      echo "--- the last lines of $(basename "$said")"
      tail -n 30 "$said"
    done
  fi
  # What the install left, taken off as a person would (decision 0063), and the control plane self-host started.
  [ ! -x /usr/local/bin/weft-uninstall ] || /usr/local/bin/weft-uninstall > "$LOG/uninstall.log" 2>&1
  [ ! -f /etc/systemd/system/weft-control-plane.service ] || systemctl stop weft-control-plane 2> /dev/null
  for pid in "${PIDS[@]}"; do kill "$pid" 2> /dev/null; done
  [ ! -f "$R/ssh/sshd.pid" ] || kill "$(cat "$R/ssh/sshd.pid")" 2> /dev/null
  rm -rf "$R"
  # Root wrote the logs (sshd its own, 0600): readable for whoever keeps them, as the workflow's artifact does.
  chmod -R a+rX "$LOG"
}
trap cleanup EXIT

# The release, served as GitHub serves a release's files.
python3 -m http.server --bind 127.0.0.1 --directory "$U/www" "$WWW" > "$LOG/releases.log" 2>&1 &
PIDS+=($!)
wait_for() { # <what> <seconds> <command...>: until the command succeeds
  local what=$1 seconds=$2; shift 2
  for _ in $(seq 1 $((seconds * 5))); do "$@" > /dev/null 2>&1 && return 0; sleep 0.2; done
  fail "$what, not within $seconds s"
}
wait_for "the release served" 10 curl -fsS "http://127.0.0.1:$WWW/v$VERSION/SHA256SUMS"
# Lines of a log, each with the time it was written, for reading where the minutes went.
stamped() { while IFS= read -r line; do echo "$(date +%s.%N | cut -c1-14) $line"; done; }

# An sshd of the test's own and a control plane, as a person's fresh server and Weft's control plane.
server_and_control_plane() {
  SSHD=$(command -v sshd || echo /usr/sbin/sshd)
  [ -x "$SSHD" ] || fail "sshd is not here: apt-get install openssh-server"
  # An sshd of the test's own, as a fresh server's: root by key alone, nothing of the machine's own sshd changed. PAM
  # as Ubuntu's own sshd_config has it: without it, sshd refuses a key for an account whose password is locked (`!`).
  mkdir -p "$R/ssh" /run/sshd && touch "$R/ssh/authorized_keys"
  ssh-keygen -q -t ed25519 -N '' -f "$R/ssh/host_key"
  cat > "$R/ssh/sshd_config" << SSHD
Port $SSH
ListenAddress 127.0.0.1
HostKey $R/ssh/host_key
AuthorizedKeysFile $R/ssh/authorized_keys
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM yes
PidFile $R/ssh/sshd.pid
SSHD
  "$SSHD" -f "$R/ssh/sshd_config" -E "$LOG/sshd.log"
  openssl rand -hex 32 > "$R/token"
  WEFT_TOKEN=$(cat "$R/token") WEFT_LISTEN=127.0.0.1:$CP WEFT_PUBLIC_URL=http://127.0.0.1:$CP \
    WEFT_RELEASES_URL=http://127.0.0.1:$WWW WEFT_RELEASE_VERSION=$VERSION WEFT_SSH_PRIVATE_ADDRESSES=1 \
    "$U/weft-control-plane" > "$LOG/control-plane.log" 2>&1 &
  PIDS+=($!)
  wait_for "the control plane answering" 60 weft servers list
  wait_for "sshd answering" 10 bash -c "exec 3<>/dev/tcp/127.0.0.1/$SSH"
}

# The server connected, the public half of Weft's key for it added as its answer says (as the server's owner would),
# and Weft installed on it over SSH; then until its agent calls in.
connect_and_install() {
  weft servers connect 127.0.0.1 --port "$SSH" --json > "$R/connected.json"
  server=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["id"])' "$R/connected.json")
  sed -n "s/.*echo '\(ssh-ed25519 [^']*\)'.*/\1/p" "$R/connected.json" > "$R/ssh/authorized_keys"
  [ -s "$R/ssh/authorized_keys" ] || fail "connecting $server said no key to add"
  say "connected $server, its key added ($(since "$start") s)"
  weft servers install "$server" 2>&1 | stamped > "$LOG/install.log"
  holds "When the server is connected, its key added, and Weft installed on it over SSH"
  wait_for "$server's agent calling in" 300 online
}
online() { weft servers list --json | python3 -c '
import json, sys
sys.exit(0 if any(s["id"] == sys.argv[1] and s["status"] == "online" for s in json.load(sys.stdin)) else 1)' "$server"; }

if [ "$PART" = ssh-install ] || [ "$PART" = first-live ]; then
  weft() { WEFT_API_URL=http://127.0.0.1:$CP WEFT_TOKEN=$(cat "$R/token") "$U/weft" "$@"; }
  server_and_control_plane
  holds "Given a control plane, and a fresh Ubuntu server that takes SSH"
  start=$(now)
  connect_and_install
  took=$(since "$start")
  say "its agent called in $took s after it was connected"
fi

if [ "$PART" = ssh-install ]; then
  within "$took" 120 || fail "over 2 minutes"
  holds "Then its agent calls in, under 2 minutes after it was connected"
  exit 0
fi

if [ "$PART" = first-live ]; then
  http_port=$(sed -n 's/^WEFT_ROUTER_LISTEN=.*:\([0-9][0-9]*\)$/\1/p' /etc/weft/router.env)
  [ -n "$http_port" ] || fail "the install wrote no router port to /etc/weft/router.env"
  # What the app's page says, as a visitor sees it at production's address: through the router, by its free host.
  host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
  page() { curl -fsS --noproxy '*' --max-time 10 -H "Host: $(host_of shop)" "http://127.0.0.1:$http_port/"; }
  says() { page | grep -q "$1"; }
  mkdir -p "$R/app" && cp -R "$ROOT/tools/timed/next-app/." "$R/app/"
  weft projects create shop --repo acme/shop > "$LOG/deploy.log"
  weft deploy shop --folder "$R/app" 2>&1 | stamped >> "$LOG/deploy.log"
  holds "And a Next.js app is deployed to it"
  SHOP_HOST=$(host_of shop)
  # Waited for past the line, so a slow run says how slow; judged by the line.
  wait_for "the Next.js app answering at $SHOP_HOST" 900 says "revision 1"
  took=$(since "$start")
  say "the app answered through the router $took s after the server was connected"
  within "$took" 300 || fail "over 5 minutes"
  holds "Then the app answers on its address, under 5 minutes after the server was connected"

  holds "Given a Next.js app that Weft built and serves, on a server it installed"
  sed -i 's/revision 1/revision 2/' "$R/app/app/page.js"
  start=$(now)
  weft deploy shop --folder "$R/app" 2>&1 | stamped > "$LOG/redeploy.log"
  holds "When a change to it is deployed"
  wait_for "the change answering at $SHOP_HOST" 900 says "revision 2"
  took=$(since "$start")
  say "the change answered through the router $took s after it was deployed"
  within "$took" 180 || fail "over 3 minutes"
  holds "Then the change answers on its address, under 3 minutes after it was deployed"
  # How each build went, in the agent's own words: where the minutes went.
  journalctl -u weft-agent --no-pager -o short-precise > "$LOG/agent.log" 2>&1 || true
  exit 0
fi

holds "Given a fresh Ubuntu server with this release published"
start=$(now)
PUB=$(release_key)
self_host() { # <version>: the script as a release publishes it, which knows the key its release is signed with
  WEFT_VERSION=$1 WEFT_RELEASES_URL=http://127.0.0.1:$WWW WEFT_RELEASE_PUBLIC_KEY=$PUB \
    bash "$ROOT/install/self-host.sh" 2>&1
}
self_host "$VERSION" | stamped > "$LOG/self-host.log"
say "self-hosted ($(since "$start") s)"
holds "When Weft is self-hosted on it in one command"
setting() { sed -n "s/^$1=//p" "$2" | tail -n 1; }
listen=$(setting WEFT_LISTEN /etc/weft/control-plane.env)
domain=$(setting WEFT_PLATFORM_DOMAIN /etc/weft/control-plane.env)
http_port=$(setting WEFT_ROUTER_LISTEN /etc/weft/router.env)
api="http://127.0.0.1:${listen##*:}" http_port=${http_port##*:}
weft() { WEFT_API_URL=$api WEFT_TOKEN=$(cat /etc/weft/token) /usr/local/bin/weft "$@"; }
mkdir -p "$R/site"
echo "<h1>Hello from a self-hosted Weft</h1>" > "$R/site/index.html"
weft projects create hello --repo acme/hello > "$LOG/deploy.log"
weft deploy hello --folder "$R/site" 2>&1 | stamped >> "$LOG/deploy.log"
holds "And a site is deployed to it from a folder"
host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
HELLO_HOST=$(host_of hello)
answers() { curl -fsS -H "Host: $HELLO_HOST" "http://127.0.0.1:$http_port/" | grep -q "Hello from a self-hosted Weft"; }
wait_for "the site answering at $HELLO_HOST" 600 answers
took=$(since "$start")
say "the site answered $took s after self-hosting began"
within "$took" 600 || fail "over 10 minutes"
holds "Then the site answers on its address, under 10 minutes after self-hosting began"


# Then the self-hoster's upgrade and going back (decision 0175): the script run again as its first line says, naming
# the next release, then the one before, each one command, with visitors on the site throughout. Untimed: a person's
# upgrade waits on nothing but apt and the download, which the first install timed.
visitors() { # <name>: a visitor asking for the site every 20 ms until told to stop, each answer counted in <name>.json
  python3 - "$http_port" "$HELLO_HOST" "$R/$1-stop" "$LOG/$1.json" << 'PY' &
import json, os, sys, time, urllib.request
port, host, stop, out = sys.argv[1:5]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
answered, failed = 0, []
while not os.path.exists(stop):
    try:
        with opener.open(urllib.request.Request(f"http://127.0.0.1:{port}/", headers={"Host": host}), timeout=5) as r:
            if b"Hello from a self-hosted Weft" in r.read():
                answered += 1
            else:
                failed.append([time.time(), "another answer"])
    except Exception as error:
        failed.append([time.time(), str(error)])
    time.sleep(0.02)
json.dump({"answered": answered, "failed": failed}, open(out, "w"))
PY
  VISITORS=$!
  PIDS+=($VISITORS)
}
answered() { # <name>: the visitor told to stop, and every request it made answered
  touch "$R/$1-stop" && wait "$VISITORS"
  python3 - "$LOG/$1.json" << 'PY' || fail "visitors went unanswered (log in $LOG/$1.json)"
import json, sys
seen = json.load(open(sys.argv[1]))
print("  visitors answered:", seen["answered"], "; not answered:", len(seen["failed"]))
for when, what in seen["failed"][:20]:
    print(f"    {when:.3f} {what}")
sys.exit(1 if seen["failed"] or not seen["answered"] else 0)
PY
}
holds "Given a self-hosted Weft serving a site, with visitors on it"
visitors visitors
token=$(cat /etc/weft/token)
self_host_again() { # <version>: the script run again, naming it
  self_host "$1" | stamped > "$LOG/self-host-$1.log"
}
runs() { # <version>: the control plane names it, this server's agent runs it and calls in, and its router is its
  local named pid
  named=$(weft agents rollout --json | python3 -c 'import json, sys; print(json.load(sys.stdin)["release"])')
  [ "$named" = "$1" ] || return 1
  weft servers list --json | python3 -c '
import json, sys
servers = json.load(sys.stdin)
sys.exit(0 if any(s["agent_version"] == sys.argv[1] and s["status"] == "online" for s in servers) else 1)' "$1" ||
    return 1
  [ "$(readlink /var/lib/weft/releases/current)" = "$1" ] || return 1
  pid=$(systemctl show -p MainPID --value weft-router)
  [ "$(readlink "/proc/$pid/exe")" = "/var/lib/weft/releases/$1/weft-router" ]
}
start=$(now)
self_host_again "$NEXT"
holds "When it is upgraded by running the self-host script again, naming the next release"
wait_for "the control plane, this server's agent and its router on $NEXT" 120 runs "$NEXT"
answers || fail "the site stopped answering on $NEXT"
say "upgraded to $NEXT in $(since "$start") s"
holds "Then its control plane, agent and router run the next release, and the site answers"
start=$(now)
self_host_again "$VERSION"
holds "When it is put back by running the self-host script again, naming the release before"
wait_for "the control plane, this server's agent and its router back on $VERSION" 120 runs "$VERSION"
answers || fail "the site stopped answering on $VERSION"
[ "$(cat /etc/weft/token)" = "$token" ] || fail "the operator's token changed"
say "back on $VERSION in $(since "$start") s"
holds "Then its control plane, agent and router run the release before, and the site answers to the same token"
answered visitors
holds "And every visitor was answered, through the upgrade and going back"

# Then its secret key changed (decision 0176): the same script with rotate-secret-key, run once to switch, the site
# deployed again as it says, and run again to end the change, with visitors on the site throughout. Untimed.
weft env set hello GREETING hello > /dev/null
holds "Given a self-hosted Weft serving a site, with a variable set and visitors on it"
visitors visitors-rekey
settings=/etc/weft/control-plane.env server=$(cat /etc/weft/server)
key_was=$(setting WEFT_SECRET_KEY $settings)
rekey() { # <n>: the script with rotate-secret-key, what it said in a log of its own
  bash "$ROOT/install/self-host.sh" rotate-secret-key 2>&1 | stamped > "$LOG/rotate-secret-key-$1.log"
}
standing() { weft secret-key status --json | python3 -c 'import json, sys; print(json.load(sys.stdin)["phase"])'; }
start=$(now)
rekey 1
holds "When its secret key is changed by running the self-host script with rotate-secret-key"
key=$(setting WEFT_SECRET_KEY $settings)
[ -n "$key" ] && [ "$key" != "$key_was" ] || fail "WEFT_SECRET_KEY did not change"
[ "$(setting WEFT_SECRET_KEY_BEFORE $settings)" = "$key_was" ] || fail "the key before is not kept beside the new one"
[ "$(standing)" = switched ] || fail "the control plane is not switched to the new key"
grep -q "hello" "$LOG/rotate-secret-key-1.log" || fail "the script did not name the site's deployment to deploy again"
holds "Then its control plane seals under a new key beside the old one, and names the site's deployment to deploy again"
weft deploy hello --folder "$R/site" 2>&1 | stamped >> "$LOG/deploy.log"
nothing_left() { weft secret-key status --json | python3 -c '
import json, sys
s = json.load(sys.stdin)
sys.exit(1 if s["values"] or s["servers"] or s["deployments"] else 0)'; }
wait_for "nothing left under the key before" 300 nothing_left
rekey 2
holds "When the site is deployed again and the script is run once more"
[ "$(setting WEFT_SECRET_KEY $settings)" = "$key" ] || fail "WEFT_SECRET_KEY changed again"
[ -z "$(setting WEFT_SECRET_KEY_BEFORE $settings)" ] || fail "the key before was not removed"
[ "$(standing)" = settled ] || fail "the control plane is not settled on the new key"
weft env pull hello --environment production | grep -qx "GREETING=hello" || fail "the variable did not read back"
[ -s /var/lib/weft/server-key ] || fail "this server's agent kept no key of its own"
wait_for "this server online on its new key" 60 online
answers || fail "the site stopped answering"
say "the secret key changed in $(since "$start") s"
holds "Then the key before is gone, the variable reads back, and this server is online on its new key"
answered visitors-rekey
holds "And every visitor was answered, through the change of key"
