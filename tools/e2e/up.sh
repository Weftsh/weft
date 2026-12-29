#!/bin/bash
# The whole stack on one machine, as real processes: Postgres, GitHub, Hetzner and Vercel stand-ins (and Cloudflare's,
# Route 53's or Stripe's when asked for), control plane, agent (srv_a), router; and the dashboard when it has been
# built (pnpm --dir web/dashboard build).
# WEFT_E2E_SRV_A=0 leaves out srv_a and its router, for a flow that starts servers of its own (tools/e2e/edge.sh).
# WEFT_E2E_DATABASE_DELAY_MS=70 puts the control plane's database 70 ms a trip away, as far as production's is.
# Tokens are made here and kept in files only this user can read; nothing secret goes on a command line.
# It starts nothing, ends in 1 and says why when something else holds one of its ports, or when the key of the database that
# is there is gone; and it starts nothing more when its Postgres does not start or stop.
set -u
DELAY=${WEFT_E2E_DATABASE_DELAY_MS:-0}
[[ $DELAY =~ ^[0-9]{1,4}$ ]] || {
  echo "Not begun: WEFT_E2E_DATABASE_DELAY_MS is a whole number of milliseconds from 0 to 9999, not \`$DELAY\`" >&2; exit 2; }
E=${WEFT_E2E:-/tmp/weft-e2e}; mkdir -p $E
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
BIN=$ROOT/target/${WEFT_E2E_PROFILE:-debug}
PG=/tmp/weft-e2e-pg
PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}
cd $E
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
# shellcheck source=tools/lib/e2e-ports.sh
. "$ROOT/tools/lib/e2e-ports.sh"
# shellcheck source=tools/lib/e2e-server.sh
. "$ROOT/tools/lib/e2e-server.sh"
postgres_runs() { runuser -u postgres -- $PGBIN/pg_ctl -D $PG/data status >/dev/null 2>&1; }
# The database outlives $E, and what it holds is sealed under the key there: with another it would be of no use.
if postgres_runs && [ ! -s secret-key ]; then
  { echo "Not started: the database in $PG is up, and the key to what it holds is not in $E/secret-key."
    echo "It was removed, or the database is of a stack with another WEFT_E2E."
    echo "Next: $ROOT/tools/factory/stack.sh up, which begins with an empty database, or stop that Postgres and run this again:"
    echo "  runuser -u postgres -- $PGBIN/pg_ctl -D $PG/data -m fast -w stop"; } >&2
  exit 1
fi
weft_e2e_stop_programs; weft_e2e_stop_stand_ins; sleep 0.5
# Every port something is started on below. Not Postgres's, which is meant to stay up, unless it moves.
PORTS="4700/tcp 4701/tcp 4702/tcp 4703/tcp 5354/udp 5354/tcp 4708/tcp 4709/tcp"
# Another commit's up.sh started it, on a port of its own (55432 before issue 1381): the same data, on this one. Looked at
# before it is stopped: a run that finds none running begins with an empty database.
MOVES=
if postgres_runs && at=$(sed -n 4p $PG/data/postmaster.pid 2>/dev/null) && [ -n "$at" ] && [ "$at" != 13432 ]; then
  MOVES=1 PORTS+=" 13432/tcp"
fi
case ${WEFT_E2E_DNS:-answer} in
  route53) PORTS+=" 4705/tcp" ;;
  cloudflare) PORTS+=" 4704/tcp" ;;
  *) PORTS+=" 5353/udp 5353/tcp" ;;
esac
[ "$DELAY" -gt 0 ] && PORTS+=" 13433/tcp"
[ "${WEFT_E2E_STRIPE:-0}" = 1 ] && PORTS+=" 4706/tcp"
[ "${WEFT_E2E_WEB_RISK:-0}" = 1 ] && PORTS+=" 4707/tcp"
[ "${WEFT_E2E_ACME:-0}" = 1 ] && PORTS+=" 14000/tcp"
if [ "${WEFT_E2E_SRV_A:-1}" != 0 ]; then
  PORTS+=" 8080/tcp"
  [ "${WEFT_E2E_HTTPS:-0}" = 1 ] || [ "${WEFT_E2E_ACME:-0}" = 1 ] && PORTS+=" 8443/tcp"
fi
# What was just stopped may finish what it holds first.
until=$((SECONDS + 5)) limit=$((SECONDS + 30))
while :; do
  # The clock and the programs before the ports, as a look may take seconds: what had ended by now holds none of them then
  # (specs/tla/StackPorts.tla).
  at=$SECONDS runs=
  ! weft_e2e_programs_run || runs=1
  held=$(weft_e2e_held $PORTS) || { echo "Not started: node could not say whether the stack's ports are free" >&2; exit 1; }
  [ -n "$held" ] || break
  # The five seconds begin when the last of this tree's programs has ended, which may take a busy control plane ten.
  if [ -n "$runs" ] && [ $at -lt $limit ]; then
    until=$((SECONDS + 5))
  elif [ $at -ge $until ]; then
    { echo "Not started: these ports of the stack are held by something else, which was left as it is."
      weft_e2e_say_held $held; } >&2
    exit 1
  fi
  sleep 0.5
done
# Before the umask: a build reads them as another user.
[ -d git ] || WEFT_E2E=$E "$ROOT/tools/e2e/repos.sh" > repos.log 2>&1 || {
  rm -rf git; cat repos.log >&2; echo "Not started: tools/e2e/repos.sh could not make the repositories, as said above" >&2; exit 1; }
umask 077
[ -f token ] || openssl rand -hex 32 > token
[ -f agent-token ] || openssl rand -hex 32 > agent-token
[ -s secret-key ] || openssl rand -hex 32 > secret-key
[ -f webhook-secret ] || openssl rand -hex 32 > webhook-secret
# Postgres, as the postgres user, in a folder it can reach (CLAUDE.md, Known fixes).
if ! postgres_runs; then
  # The cloud's servers are the ones the last database knew.
  rm -f cloud.json
  rm -rf $PG && mkdir -p $PG && chown postgres $PG
  runuser -u postgres -- $PGBIN/initdb -D $PG/data -U weft --auth=trust -E UTF8 --no-sync --no-instructions >/dev/null
elif [ -n "$MOVES" ]; then
  runuser -u postgres -- $PGBIN/pg_ctl -D $PG/data -m fast -w -s stop || {
    echo "Not started: the stack's Postgres is on port $at and did not stop, to go on at 13432, for the reason above. Its data is as it was. Next: put that right and run $ROOT/tools/factory/stack.sh up --keep-data, which keeps the data also if it has stopped by then" >&2
    exit 1; }
fi
postgres_runs || runuser -u postgres -- $PGBIN/pg_ctl -D $PG/data -o "-p 13432 -k $PG -c listen_addresses=127.0.0.1" -l $PG/log -w -s start || {
  again="this again"
  # Stopped above, with its data: this again would find none running, and remove it.
  [ -z "$MOVES" ] || again="$ROOT/tools/factory/stack.sh up --keep-data, which keeps the data it moved with"
  { tail -n 20 $PG/log
    echo "Not started: the stack's Postgres did not start, for the reason above; all it said is in $PG/log. Next: put that right and run $again (\"Address already in use\": \`ss -tanp 'sport = :13432'\` says who has its port)"; } >&2
  exit 1; }
export WEFT_TOKEN=$(cat token) WEFT_AGENT_TOKEN=$(cat agent-token) WEFT_SECRET_KEY=$(cat secret-key) \
  WEFT_GITHUB_WEBHOOK_SECRET=$(cat webhook-secret)
# Only the control plane goes the long way (tools/e2e/far-database.mjs, on :13433): a flow's own psql asks :13432.
DB_PORT=13432 TRIES=50
if [ "$DELAY" -gt 0 ]; then
  rm -f far-database.log
  nohup node $ROOT/tools/e2e/far-database.mjs 13433 13432 "$DELAY" > far-database.log 2>&1 &
  for i in $(seq 1 50); do grep -qs listening far-database.log && break; sleep 0.1; done
  grep -qs listening far-database.log || { cat far-database.log >&2; echo "the relay to the far database did not start" >&2; exit 1; }
  # Its first start makes every migration, several trips each.
  DB_PORT=13433 TRIES=$((50 + 10#$DELAY * 10))
fi
export WEFT_DATABASE_URL=postgres://weft@127.0.0.1:$DB_PORT/postgres WEFT_LISTEN=127.0.0.1:4700 \
  WEFT_FREEZE_PREVIEWS_AFTER=${FREEZE_MINUTES:-15} WEFT_DNS_PRIVATE_ADDRESSES=1 WEFT_SSH_PRIVATE_ADDRESSES=1
# Signing in with GitHub goes to the stand-in (tools/e2e/github.mjs), which takes any login typed in. It plays
# Weft's GitHub App too (tools/e2e/github-app.mjs), with a key made here, and serves the repositories in $E/git over
# HTTP, as GitHub does: one the App was installed on is private, read only with the App's token. octocat is an
# admin of acme there.
[ -f app-key.pem ] || openssl genrsa -out app-key.pem 2048 2>/dev/null
export WEFT_GITHUB_APP_ID=1 WEFT_GITHUB_APP_SLUG=weft-e2e WEFT_GITHUB_APP_KEY=$E/app-key.pem
WEFT_E2E_GIT_ROOT=$E/git WEFT_E2E_ADMINS=octocat:acme WEFT_E2E_SETUP_URL=http://127.0.0.1:4700/v1/github/installed \
  nohup node $ROOT/tools/e2e/github.mjs 4701 > github.log 2>&1 &
export WEFT_GITHUB_URL=http://127.0.0.1:4701 WEFT_GITHUB_API_URL=http://127.0.0.1:4701 \
  WEFT_GITHUB_CLIENT_ID=stand-in WEFT_GITHUB_CLIENT_SECRET=stand-in
# Servers made in Hetzner, DigitalOcean or Vultr go to one stand-in (tools/e2e/cloud.mjs): they never boot, so they stay
# provisioning. What it made is kept beside the database that knows of it.
nohup node $ROOT/tools/e2e/cloud.mjs 4702 $E/cloud.json > cloud.log 2>&1 &
export WEFT_HETZNER_API_URL=http://127.0.0.1:4702 WEFT_DIGITALOCEAN_API_URL=http://127.0.0.1:4702 \
  WEFT_VULTR_API_URL=http://127.0.0.1:4702
# Imports from Vercel read its stand-in (tools/e2e/vercel.mjs), which any token but one starting `bad-` may read.
nohup node $ROOT/tools/e2e/vercel.mjs 4703 > vercel.log 2>&1 &
export WEFT_VERCEL_API_URL=http://127.0.0.1:4703
# App names in DNS (decision 0050): the control plane answers for them on :5353, or, with WEFT_E2E_DNS=cloudflare,
# publishes them in the Cloudflare stand-in (tools/e2e/cloudflare.mjs), whose records GET :4704/__records lists, or,
# with WEFT_E2E_DNS=route53, in moto's Route 53 (tools/e2e/route53.sh, whose `records` lists them).
if [ "${WEFT_E2E_DNS:-answer}" = route53 ]; then
  $ROOT/tools/e2e/route53.sh start || exit 1
  export WEFT_ROUTE53_ACCESS_KEY_ID=stand-in WEFT_ROUTE53_SECRET_ACCESS_KEY=stand-in WEFT_ROUTE53_API_URL=http://127.0.0.1:4705
elif [ "${WEFT_E2E_DNS:-answer}" = cloudflare ]; then
  nohup node $ROOT/tools/e2e/cloudflare.mjs 4704 > cloudflare.log 2>&1 &
  for i in $(seq 1 50); do curl -s --noproxy '*' -o /dev/null http://127.0.0.1:4704/__records && break; sleep 0.2; done
  export WEFT_CLOUDFLARE_TOKEN=stand-in WEFT_CLOUDFLARE_API_URL=http://127.0.0.1:4704/client/v4
else
  export WEFT_DNS_LISTEN=127.0.0.1:5353
fi
# The hosted plan (decision 0087), with WEFT_E2E_STRIPE=1: billed through the Stripe stand-in (tools/e2e/stripe.mjs)
# on :4706, whose checkout page a person pays at and whose portal cancels the plan or makes its card fail.
if [ "${WEFT_E2E_STRIPE:-0}" = 1 ]; then
  [ -f stripe-webhook-secret ] || echo "whsec_$(openssl rand -hex 16)" > stripe-webhook-secret
  STRIPE_WEBHOOK_SECRET=$(cat stripe-webhook-secret) \
    nohup node $ROOT/tools/e2e/stripe.mjs 4706 http://127.0.0.1:4700/v1/webhooks/stripe > stripe.log 2>&1 &
  for i in $(seq 1 50); do curl -s --noproxy '*' -o /dev/null http://127.0.0.1:4706/ && break; sleep 0.2; done
  # The stand-in takes any key that starts `sk_test_`: this one is no secret.
  export WEFT_STRIPE_SECRET_KEY=sk_test_stand_in WEFT_STRIPE_WEBHOOK_SECRET=$(cat stripe-webhook-secret) \
    WEFT_STRIPE_PRICE=price_weft_plan WEFT_STRIPE_API=http://127.0.0.1:4706
fi
# The reputation check (decision 0089), with WEFT_E2E_WEB_RISK=1: production's names asked about at the Web Risk
# stand-in (tools/e2e/webrisk.mjs) on :4707, which lists an address only when a flow lists it.
if [ "${WEFT_E2E_WEB_RISK:-0}" = 1 ]; then
  nohup node $ROOT/tools/e2e/webrisk.mjs 4707 > webrisk.log 2>&1 &
  for i in $(seq 1 50); do curl -s --noproxy '*' -o /dev/null http://127.0.0.1:4707/_stand-in/asked && break; sleep 0.2; done
  # The stand-in takes any key but one that starts `bad-`: this one is no secret.
  export WEFT_WEB_RISK_KEY=e2e-web-risk WEFT_WEB_RISK_API=http://127.0.0.1:4707
fi
# Custom domains are checked as a visitor's machine finds them (decision 0098): DNS asked of the stand-in on :5354
# (tools/e2e/dns.mjs), whose records a flow makes at :4708, and HTTPS on the router's TLS port, :8443 (there with
# WEFT_E2E_HTTPS=1), checked against a throwaway authority made here, which tools/e2e/cert.sh signs a domain's
# certificate with.
nohup node $ROOT/tools/e2e/dns.mjs 5354 4708 > dns.log 2>&1 &
if [ ! -f ca/ca.pem ]; then
  mkdir -p ca
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 -subj "/CN=Weft e2e authority" \
    -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign \
    -keyout ca/ca.key -out ca/ca.pem 2>/dev/null
fi
export WEFT_DOMAIN_RESOLVER=127.0.0.1:5354 WEFT_DOMAIN_HTTPS_PORT=8443
# Alerts (decision 0100) are mailed through the SMTP stand-in (tools/e2e/smtp.mjs) on :4709, over TLS from the first
# byte with a certificate from the same authority, signed in with a password made here; each mail it takes is written
# to $E/mail as <n>.eml, and `touch $E/mail/refuse-next` has it refuse the next one.
[ -f smtp-password ] || openssl rand -hex 16 > smtp-password
if [ ! -f ca/smtp.pem ]; then
  openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=localhost" \
    -keyout ca/smtp.key -out ca/smtp.csr 2>/dev/null
  printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n' > ca/smtp.ext
  openssl x509 -req -in ca/smtp.csr -CA ca/ca.pem -CAkey ca/ca.key -CAcreateserial -days 30 -extfile ca/smtp.ext \
    -out ca/smtp.pem 2>/dev/null
fi
SMTP_PASSWORD=$(cat smtp-password) nohup node $ROOT/tools/e2e/smtp.mjs 4709 $E/ca/smtp.key $E/ca/smtp.pem $E/mail \
  > smtp.log 2>&1 &
export WEFT_SMTP_URL="smtps://e2e:$(cat smtp-password)@localhost:4709" WEFT_ALERTS_FROM=alerts@weft.localhost \
  WEFT_SMTP_CA=$E/ca/ca.pem
# Certificates over ACME (decision 0101), with WEFT_E2E_ACME=1: the router asks the ACME stand-in (tools/e2e/acme.mjs)
# on :14000, over HTTPS with localhost's certificate from the same authority, which proves each name as Let's Encrypt
# does, an HTTP-01 answer asked of the router on :8080 or a DNS-01 value asked of the control plane's name server on
# :5353, and signs what it proved with the authority (tools/e2e/router.sh points the router at it). With
# WEFT_E2E_ACME_ROUTER=dns:80 it asks for an HTTP-01 answer where the name server says the name is.
if [ "${WEFT_E2E_ACME:-0}" = 1 ]; then
  nohup node $ROOT/tools/e2e/acme.mjs 14000 $E/ca/smtp.key $E/ca/smtp.pem $E/ca/ca.pem $E/ca/ca.key \
    ${WEFT_E2E_ACME_ROUTER:-127.0.0.1:8080} 127.0.0.1:5353 > acme.log 2>&1 &
fi
# Uptime checks (decision 0055) go to the router here, with production's name as the host, since *.weft.localhost
# resolves to nothing a check could reach.
export WEFT_UPTIME_VIA=${WEFT_E2E_UPTIME_VIA:-http://127.0.0.1:8080}
[ -d $ROOT/web/dashboard/out ] && export WEFT_DASHBOARD_DIR=$ROOT/web/dashboard/out
SSL_CERT_FILE=$E/ca/ca.pem nohup $BIN/weft-control-plane > cp.log 2>&1 &
for i in $(seq 1 $TRIES); do curl -s --noproxy '*' -o /dev/null http://127.0.0.1:4700/healthz && break; sleep 0.2; done
next() { # The last lines: what people who use the stack by hand looked for longest.
  local env=""
  [ "$E" = /tmp/weft-e2e ] || env="export WEFT_E2E=$E; "
  [ "${WEFT_E2E_PROFILE:-debug}" = debug ] || env+="export WEFT_E2E_PROFILE=$WEFT_E2E_PROFILE; "
  # After env.sh the operator's token wins over a folder, so it is taken out.
  local as="who=\$(node $ROOT/tools/e2e/login.mjs <login>) && env -u WEFT_TOKEN WEFT_CONFIG_DIR=\$who \$W whoami"
  if [ "${WEFT_OPEN_SIGN_UP:-0}" = 1 ]; then
    echo "A second team: \`$as\` with any other login, and no browser (this stack has WEFT_OPEN_SIGN_UP=1). A member of the first: the same after \`\$W members add <login>\`"
  else
    echo "A second team: WEFT_OPEN_SIGN_UP=1 before tools/e2e/up.sh or tools/factory/stack.sh up --keep-data, then \`$as\` with any other login, and no browser. A member of the first: the same after \`\$W members add <login>\`"
  fi
  echo "Next: \`${env}source $ROOT/tools/e2e/env.sh\`. To sign in to the dashboard: \`\$W members add octocat\`, then sign in as octocat, or reload the page. The database: \`psql postgres://weft@127.0.0.1:13432/postgres\`"
}
if [ "${WEFT_E2E_SRV_A:-1}" = 0 ]; then echo "up: control plane :4700, and no server"; next; exit 0; fi
# An app built from a Dockerfile starts as another user from its image's files in here, so it must pass through the
# folder (search only, no listing); the agent, as root, checks that it can (decision 0077).
mkdir -p data-a && chmod 0711 data-a
weft_e2e_open_tun
# The agent runs with systemd's umask, 022: its builds are for apps in containers to read, which run as another
# user (decision 0047). What it keeps that is secret, it writes for itself alone whatever the umask. It says it has
# 2048 MB, room for four productions; WEFT_E2E_MEMORY_MB gives a long session's flows more.
: > agent-a.log
(umask 022 && WEFT_CONTROL_PLANE=http://127.0.0.1:4700 WEFT_SERVER_ID=srv_a WEFT_DATA_DIR=$E/data-a \
  WEFT_GIT_BASE=http://127.0.0.1:4701 WEFT_MEMORY_MB=${WEFT_E2E_MEMORY_MB:-2048} WEFT_ROUTER_URL=http://127.0.0.1:8080 \
  exec nohup $BIN/weft-agent) >> agent-a.log 2>&1 &
: > router-a.log
$ROOT/tools/e2e/router.sh
sleep 1
DNS="DNS :5353"; [ "${WEFT_E2E_DNS:-answer}" = cloudflare ] && DNS="Cloudflare :4704"
[ "${WEFT_E2E_DNS:-answer}" = route53 ] && DNS="Route 53 :4705"
FAR=""; [ "$DELAY" -gt 0 ] && FAR=", $DELAY ms a trip away through :13433"
echo "up: control plane :4700 (Postgres :13432$FAR), agent srv_a, router :8080${WEFT_E2E_HTTPS:+ and :8443}, DNS for custom domains :5354, GitHub :4701, Hetzner :4702, Vercel :4703, $DNS${WEFT_E2E_STRIPE:+, Stripe :4706}${WEFT_E2E_WEB_RISK:+, Web Risk :4707}, mail :4709${WEFT_E2E_ACME:+, ACME :14000}"
next
