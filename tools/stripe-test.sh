#!/bin/bash
# The hosted plan against Stripe itself (specs/features/stripe.feature, decision 0125), run on demand by the vendors
# workflow and by hand, saying each step as it holds.
#
#   WEFT_STRIPE_TEST_KEY=sk_test_... tools/stripe-test.sh
#
# This tree's control plane on a throwaway Postgres, billing through a Stripe account in test mode with a price the run
# makes (the plan's graduated tiers, under a product of its own) and the webhook secret of Stripe's CLI, whose
# `stripe listen` forwards the account's events to the control plane as Stripe signs them; an agent and its router
# serving a static site, and two more agents that only connect; the CLI asking. A person pays at Stripe's checkout
# page with its test card in a headless Chrome (tools/stripe-pay.mjs); a card is declined as Stripe declines its test
# card that attaches but fails when charged. Nothing reads Stripe's standing for the control plane: only its webhook
# moves what `weft billing` says. When the run ends, however it ended, every customer who bought at the run's price is
# deleted at Stripe (ending their subscriptions), and the price and product archived.
#
# The key must be a test mode secret key (`sk_test_`), of an account with a business name (Stripe's checkout asks for
# one) whose customer portal settings were saved once in test mode (as Stripe asks before it opens a portal). Needs
# Stripe's CLI (`stripe` on PATH, or STRIPE_CLI naming it), Node with Playwright (WEFT_PLAYWRIGHT naming
# playwright-core's folder, or `playwright` where Node finds it) and Chrome (CHROME_PATH), Postgres (initdb, pg_ctl),
# git, python3, openssl, curl and ss. Its ports are its own (control plane :4781, router :8181, Postgres :13481); logs
# stay in target/stripe-test/log, with the webhook secret taken out of them.
set -eEuo pipefail
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/.." && pwd)
CP=4781 ROUTER=8181 PGPORT=13481
LOG=$ROOT/target/stripe-test/log
KEY=${WEFT_STRIPE_TEST_KEY:-}
STRIPE=${STRIPE_CLI:-$(command -v stripe || true)}
[[ $KEY == sk_test_* ]] || { echo "WEFT_STRIPE_TEST_KEY must be a test mode secret key (sk_test_...)" >&2; exit 2; }
[ -x "$STRIPE" ] || { echo "needs Stripe's CLI: stripe on PATH, or STRIPE_CLI naming it" >&2; exit 2; }
for port in $CP $ROUTER $PGPORT; do
  if ss -ltnH "sport = :$port" | grep -q .; then echo "port $port is taken: is another run going?" >&2; exit 1; fi
done
umask 077
mkdir -p "$LOG" && rm -f "$LOG"/*

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
holds() { say "✓ $*"; }
fail() { say "FAILED: $*"; exit 1; }
wait_for() { # <what> <seconds> <command...>: until the command succeeds
  local what=$1 seconds=$2 started=$SECONDS; shift 2
  for _ in $(seq 1 $((seconds * 2))); do
    if "$@" > /dev/null 2>&1; then say "  $what: $((SECONDS - started)) s"; return 0; fi
    sleep 0.5
  done
  fail "$what, not within $seconds s"
}
gone() { [ ! -e "/proc/$1" ] || [ "$(cut -d' ' -f3 "/proc/$1/stat" 2>/dev/null)" = Z ]; }
stop() { # <pid>...: asked to stop, then waited for (a zombie counts as gone), and killed after 30 s
  local pid
  for pid in "$@"; do kill "$pid" 2> /dev/null || true; done
  for pid in "$@"; do
    for _ in $(seq 1 300); do gone "$pid" && break; sleep 0.1; done
    gone "$pid" || kill -KILL "$pid" 2> /dev/null || true
  done
}
pick() { # <dotted path>: that field of the JSON on stdin, a string as it is and anything else as JSON
  python3 -c '
import json, sys
value = json.load(sys.stdin)
for key in sys.argv[1].split("."):
    value = value[int(key)] if isinstance(value, list) else value.get(key) if isinstance(value, dict) else None
print("" if value is None else value if isinstance(value, str) else json.dumps(value))' "$1"
}

say "building this tree"
(cd "$ROOT" && cargo build --locked -q -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
B=${CARGO_TARGET_DIR:-$ROOT/target}/debug
R=$(mktemp -d /tmp/weft-stripe.XXXXXX) && chmod 0755 "$R"
# The key goes to curl in a file only this user reads, and to Stripe's CLI in its environment: never on a command line.
printf 'header = "Authorization: Bearer %s"\nheader = "Stripe-Version: 2025-03-31.basil"\n' "$KEY" > "$R/stripe.curl"

api() { # <method> <path> [curl's arguments]: what Stripe answered, or the run fails with Stripe's own word
  local method=$1 path=$2 answer; shift 2
  answer=$(curl -sS --max-time 60 -K "$R/stripe.curl" -X "$method" "https://api.stripe.com$path" "$@") ||
    fail "Stripe could not be reached for $method $path"
  if [ -n "$(printf '%s' "$answer" | pick error.message)" ]; then
    fail "Stripe refused $method $path: $(printf '%s' "$answer" | pick error.message)"
  fi
  printf '%s' "$answer"
}
PRICE="" PRODUCT=""
cleanup() {
  local status=$? customer
  set +e
  stop $(for f in "$R"/*.pid; do [ -f "$f" ] && head -n1 "$f"; done)
  if [ -n "$PRICE" ]; then
    for customer in $(curl -sS --max-time 60 -K "$R/stripe.curl" -G "https://api.stripe.com/v1/subscriptions" \
      -d "price=$PRICE" -d status=all -d limit=100 | python3 -c 'import json,sys; print(*sorted({s["customer"] for s in json.load(sys.stdin).get("data", [])}))'); do
      curl -sS --max-time 60 -K "$R/stripe.curl" -X DELETE -o /dev/null -w "deleted $customer at Stripe: %{http_code}\n" \
        "https://api.stripe.com/v1/customers/$customer"
    done
    curl -sS --max-time 60 -K "$R/stripe.curl" -o /dev/null -d active=false "https://api.stripe.com/v1/prices/$PRICE"
  fi
  [ -z "$PRODUCT" ] || curl -sS --max-time 60 -K "$R/stripe.curl" -o /dev/null -d active=false \
    "https://api.stripe.com/v1/products/$PRODUCT"
  if [ -d "$R/pg/data" ]; then as_pg "$PGBIN/pg_ctl" -D "$R/pg/data" -m fast -w -s stop 2> /dev/null || true; fi
  sed -i 's/whsec_[A-Za-z0-9]*/whsec_(taken out)/g' "$LOG"/* 2> /dev/null
  if [ "$status" = 0 ]; then rm -rf "$R"; else
    rm -f "$R/stripe.curl" "$R"/*secret* "$R"/*token && echo "kept for reading: $R" >&2
  fi
}
trap cleanup EXIT

# The plan's price, as an operator makes it (decision 0087), under a product of the run's own.
PRODUCT=$(api POST /v1/products --data-urlencode "name=Weft test mode run $(openssl rand -hex 4)" | pick id)
PRICE=$(api POST /v1/prices -d "product=$PRODUCT" -d currency=usd -d 'recurring[interval]=month' \
  -d billing_scheme=tiered -d tiers_mode=graduated -d 'tiers[0][up_to]=2' -d 'tiers[0][flat_amount]=500' \
  -d 'tiers[0][unit_amount]=0' -d 'tiers[1][up_to]=inf' -d 'tiers[1][unit_amount]=300' | pick id)
say "the run's price: $PRICE"

# Postgres, thrown away with the run; as the postgres user when this runs as root (CLAUDE.md, Known fixes).
PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}
[ -x "${PGBIN:-}/initdb" ] || PGBIN=$(dirname "$(command -v initdb)")
as_pg() { if [ "$(id -u)" = 0 ]; then runuser -u postgres -- "$@"; else "$@"; fi; }
mkdir -p "$R/pg" && { [ "$(id -u)" != 0 ] || chown postgres "$R/pg"; }
as_pg "$PGBIN/initdb" -D "$R/pg/data" -U weft --auth=trust -E UTF8 --no-sync --no-instructions > /dev/null
as_pg "$PGBIN/pg_ctl" -D "$R/pg/data" -l "$R/pg/log" -w -s start \
  -o "-p $PGPORT -k $R/pg -c listen_addresses=127.0.0.1 -c fsync=off"
for secret in token agent-token secret-key; do openssl rand -hex 32 > "$R/$secret"; done

# Stripe's CLI forwards the account's events to the control plane, signed with the secret it prints.
STRIPE_API_KEY=$KEY "$STRIPE" listen --print-secret > "$R/webhook-secret" 2> "$LOG/stripe-cli.log"
[[ $(cat "$R/webhook-secret") == whsec_* ]] || fail "Stripe's CLI gave no webhook secret (log in $LOG/stripe-cli.log)"
EVENTS=checkout.session.completed,customer.subscription.created,customer.subscription.updated
EVENTS+=,customer.subscription.deleted,invoice.paid
STRIPE_API_KEY=$KEY "$STRIPE" listen --forward-to "http://127.0.0.1:$CP/v1/webhooks/stripe" --events "$EVENTS" \
  >> "$LOG/stripe-cli.log" 2>&1 &
echo $! > "$R/listen.pid"
wait_for "Stripe's CLI listening" 60 grep -q 'Ready!' "$LOG/stripe-cli.log"

# The site: a static page, served from the server's router.
commit() { git -C "$R/work" add -A && git -C "$R/work" -c user.name=stripe -c user.email=stripe@example.com commit -qm "$1"; }
mkdir -p "$R/git/acme" "$R/work/public"
echo '{ "outputDirectory": "public" }' > "$R/work/vercel.json"
VERSION=1 && echo "<h1>site v$VERSION</h1>" > "$R/work/public/index.html"
git -C "$R/work" init -q -b main && commit v1 && git clone -q --bare "$R/work" "$R/git/acme/site.git"

(export WEFT_TOKEN=$(cat "$R/token") WEFT_AGENT_TOKEN=$(cat "$R/agent-token") WEFT_SECRET_KEY=$(cat "$R/secret-key") \
  WEFT_STRIPE_SECRET_KEY=$KEY WEFT_STRIPE_WEBHOOK_SECRET=$(cat "$R/webhook-secret") WEFT_STRIPE_PRICE=$PRICE
  exec env WEFT_DATABASE_URL=postgres://weft@127.0.0.1:$PGPORT/postgres WEFT_LISTEN=127.0.0.1:$CP \
    WEFT_PUBLIC_URL=http://127.0.0.1:$CP "$B/weft-control-plane") >> "$LOG/control-plane.log" 2>&1 &
echo $! > "$R/cp.pid"
wait_for "the control plane answering on :$CP" 60 curl -sf --noproxy '*' -o /dev/null "http://127.0.0.1:$CP/healthz"
grep -q "teams are billed through Stripe at $PRICE" "$LOG/control-plane.log" ||
  fail "the control plane did not take the run's price as the plan (log in $LOG/control-plane.log)"
agent() { # <server> <memory MB>: an agent of its own, in a folder of its own
  local data=$R/$1
  mkdir -p "$data" && chmod 0755 "$data"
  (umask 022 && cd "$data" && export WEFT_AGENT_TOKEN=$(cat "$R/agent-token") &&
    exec env -u INVOCATION_ID -u NOTIFY_SOCKET WEFT_CONTROL_PLANE=http://127.0.0.1:$CP WEFT_SERVER_ID="$1" \
      WEFT_DATA_DIR="$data" WEFT_GIT_BASE="file://$R/git" WEFT_MEMORY_MB="$2" \
      WEFT_ROUTER_URL=http://127.0.0.1:$ROUTER "$B/weft-agent") >> "$LOG/agent-$1.log" 2>&1 &
  echo $! > "$R/agent-$1.pid"
}
weft() { WEFT_TOKEN=$(cat "$R/token") WEFT_API_URL=http://127.0.0.1:$CP "$B/weft" "$@"; }
online() { # <server>
  weft --json servers list | python3 -c 'import json,sys; sys.exit(0 if any(s["id"] == sys.argv[1] and s["status"] == "online" for s in json.load(sys.stdin)) else 1)' "$1"
}
(umask 022 && mkdir -p "$R/srv_one" && cd "$R/srv_one" && exec env -u INVOCATION_ID -u NOTIFY_SOCKET \
  WEFT_DATA_DIR="$R/srv_one" WEFT_ROUTER_LISTEN=127.0.0.1:$ROUTER "$B/weft-router") >> "$LOG/router.log" 2>&1 &
echo $! > "$R/router.pid"
wait_for "the router answering on :$ROUTER" 30 curl -s --noproxy '*' -o /dev/null "http://127.0.0.1:$ROUTER/"
agent srv_one 2048
wait_for "srv_one calling in" 60 online srv_one
holds "Given Weft billing through Stripe in test mode, its webhook forwarded by Stripe's CLI, and one server"

billing() { weft --json billing; }
says() { [ "$(billing | pick says)" = "$1" ]; }
standing_is() { [ "$(billing | pick standing)" = "$1" ]; }
newest_ready() { [ "$(weft --json deployments list site | pick 0.status)" = ready ]; }
host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
serves() { curl -sf --noproxy '*' --max-time 5 -H "Host: $(host_of site)" "http://127.0.0.1:$ROUTER/" | grep -q "site v$1"; }
deploy_builds() { # the site's next version deployed: built, ready and served
  VERSION=$((VERSION + 1)) && echo "<h1>site v$VERSION</h1>" > "$R/work/public/index.html" && commit "v$VERSION"
  git -C "$R/work" push -q "$R/git/acme/site.git" main
  weft deploy site > /dev/null
  wait_for "site v$VERSION built and ready" 300 newest_ready
  wait_for "site v$VERSION served" 60 serves $VERSION
}
waits_for_card() { # a deploy refused (exit 8), naming `weft billing checkout`
  local status=0
  weft deploy site > "$LOG/refused.txt" 2>&1 || status=$?
  [ "$status" = 8 ] || fail "a deploy should have waited for a card (exit 8), but ended $status: $(cat "$LOG/refused.txt")"
  grep -q 'weft billing checkout' "$LOG/refused.txt" || fail "the refusal names no checkout: $(cat "$LOG/refused.txt")"
}
pay() { # a person paying at the checkout link the CLI gives
  local link
  link=$(weft --json billing checkout | pick url)
  [[ $link == https://checkout.stripe.com/* ]] || fail "weft billing checkout gave no link at Stripe: $link"
  WEFT_STRIPE_PAY_DIR="$LOG" node "$ROOT/tools/stripe-pay.mjs" "$link" >> "$LOG/pay.log" 2>&1 ||
    fail "paying at Stripe's checkout page (log in $LOG/pay.log)"
}
on_stripe() { # <status>: the subscription on the run's price with that status, as `<subscription> <customer>`
  api GET /v1/subscriptions -G -d "price=$PRICE" -d "status=$1" | python3 -c 'import json, sys
found = json.load(sys.stdin)["data"]
print(found[0]["id"], found[0]["customer"]) if found else print("")'
}
stripe_has() { # <subscription> <dotted field> <value>
  [ "$(api GET "/v1/subscriptions/$1" | pick "$2")" = "$3" ]
}
card() { # <one of Stripe's test cards>: attached to the plan's customer, its id
  api POST "/v1/payment_methods/$1/attach" -d "customer=$CUSTOMER" | pick id
}
sign() { # <secret file> <body file>: a Stripe-Signature for the body, made now
  python3 -c 'import hashlib, hmac, sys, time
secret, body, t = open(sys.argv[1]).read().strip().encode(), open(sys.argv[2], "rb").read(), str(int(time.time()))
print(f"t={t},v1=" + hmac.new(secret, t.encode() + b"." + body, hashlib.sha256).hexdigest())' "$1" "$2"
}
deliver() { # <secret file>: the late event delivered to the webhook signed with it; its status, then its answer
  curl -s --noproxy '*' --max-time 30 -o "$R/answer.json" -w '%{http_code}' -H 'content-type: application/json' \
    -H "stripe-signature: $(sign "$1" "$R/late.json")" --data-binary @"$R/late.json" \
    "http://127.0.0.1:$CP/v1/webhooks/stripe"
}
late_handled() { # Stripe is answered before an event is handled: the control plane's database says when it was
  [ "$(as_pg "$PGBIN/psql" -h 127.0.0.1 -p "$PGPORT" -U weft -d postgres -tA \
    -c "SELECT count(*) FROM stripe_events WHERE id LIKE '%\_late' AND handled_at IS NOT NULL")" = 1 ]
}

standing_is none && says "no plan yet: free until your first app is live" || fail "weft billing said: $(billing)"
[ "$(billing | pick may_deploy)" = true ] || fail "a team with no app live may deploy"
holds "Then the team has no plan, and may deploy until its first app is live"

weft projects create site --repo acme/site > /dev/null && weft deploy site > /dev/null
wait_for "the site built and ready" 300 newest_ready
wait_for "the site served" 60 serves 1
holds "When the team's first app is live"

waits_for_card
says "no plan yet: your first app is live, so new deploys wait for a card (weft billing checkout)" ||
  fail "weft billing said: $(billing | pick says)"
serves $VERSION || fail "the site stopped serving"
holds "Then a new deploy waits for a card, and the app keeps serving"

pay
holds "When a person pays at Stripe's checkout page with a test card"

wait_for "Stripe's webhook putting the plan on" 120 standing_is active
says "on: 1 server, \$5.00 a month" || fail "weft billing said: $(billing | pick says)"
grep -q 'checkout.session.completed' "$LOG/stripe-cli.log" || fail "Stripe's CLI forwarded no checkout.session.completed"
read -r SUBSCRIPTION CUSTOMER <<< "$(on_stripe active)"
say "  at Stripe: $SUBSCRIPTION, for $CUSTOMER, team $(api GET "/v1/subscriptions/$SUBSCRIPTION" | pick metadata.weft_team)"
stripe_has "$SUBSCRIPTION" items.data.0.quantity 1 || fail "the plan should be 1 server at Stripe"
deploy_builds
holds "Then Stripe's webhook puts the plan on, and a deploy builds"

agent srv_two 64 && agent srv_three 64
wait_for "srv_two calling in" 60 online srv_two
wait_for "srv_three calling in" 60 online srv_three
holds "When two more servers connect"

wait_for "the quantity at Stripe following the servers" 120 stripe_has "$SUBSCRIPTION" items.data.0.quantity 3
wait_for "weft billing saying 3 servers" 60 says "on: 3 servers, \$8.00 a month"
api GET /v1/invoiceitems -G -d "customer=$CUSTOMER" -d pending=true > "$R/prorations.json"
python3 -c 'import json, sys
items = json.load(open(sys.argv[1]))["data"]
for i in items: print("  prorated at Stripe:", i.get("description"), i["amount"], i["currency"])
sys.exit(0 if any(i.get("proration") or "time on" in (i.get("description") or "") for i in items) else 1)' \
  "$R/prorations.json" | tee -a "$LOG/steps.log" || fail "Stripe recorded no proration (in $R/prorations.json)"
holds "Then the plan's quantity at Stripe follows the servers, and Stripe prorates the change"

DECLINES=$(card pm_card_chargeCustomerFail)
# Stripe may answer the declined charge itself: the subscription's status is what counts.
curl -sS --max-time 60 -K "$R/stripe.curl" -o "$LOG/declined.json" "https://api.stripe.com/v1/subscriptions/$SUBSCRIPTION" \
  -d "default_payment_method=$DECLINES" -d billing_cycle_anchor=now -d proration_behavior=none \
  -d payment_behavior=allow_incomplete || true
wait_for "Stripe marking the plan past_due" 60 stripe_has "$SUBSCRIPTION" status past_due
holds "When Stripe bills the plan and the card is declined"

wait_for "Stripe's webhook saying the payment failed" 120 standing_is past_due
says "on, but the last payment failed: Stripe is trying again" || fail "weft billing said: $(billing | pick says)"
[ "$(billing | pick may_deploy)" = true ] || fail "a plan Stripe is still trying should let a deploy build"
deploy_builds
holds "Then Stripe's webhook keeps the plan on while Stripe tries again, and a deploy still builds"

PAYS=$(card pm_card_visa)
api POST "/v1/subscriptions/$SUBSCRIPTION" -d "default_payment_method=$PAYS" > /dev/null
INVOICE=$(api GET "/v1/subscriptions/$SUBSCRIPTION" | pick latest_invoice)
[ "$(api POST "/v1/invoices/$INVOICE/pay" -d "payment_method=$PAYS" | pick status)" = paid ] || fail "$INVOICE not paid"
holds "When the card is replaced and the invoice paid"

wait_for "Stripe's webhook saying the plan is paid" 120 standing_is active
says "on: 3 servers, \$8.00 a month" || fail "weft billing said: $(billing | pick says)"
holds "Then Stripe's webhook says the plan is paid again"

[ "$(api DELETE "/v1/subscriptions/$SUBSCRIPTION" | pick status)" = canceled ] || fail "Stripe did not cancel it"
holds "When the plan is cancelled at Stripe"

wait_for "Stripe's webhook lapsing the plan" 120 standing_is lapsed
says "lapsed: new deploys and servers wait for a card (weft billing checkout)" ||
  fail "weft billing said: $(billing | pick says)"
waits_for_card
serves $VERSION || fail "the site stopped serving"
holds "Then Stripe's webhook lapses the plan, a new deploy waits for a card, and the app keeps serving"

pay
holds "When the person pays at a new checkout link"

wait_for "Stripe's webhook putting the plan on again" 120 standing_is active
read -r AGAIN CUSTOMER_AGAIN <<< "$(on_stripe active)"
[ -n "$AGAIN" ] && [ "$AGAIN" != "$SUBSCRIPTION" ] || fail "no new subscription at Stripe"
[ "$CUSTOMER_AGAIN" = "$CUSTOMER" ] || fail "the plan came back for $CUSTOMER_AGAIN, not $CUSTOMER"
says "on: 3 servers, \$8.00 a month" || fail "weft billing said: $(billing | pick says)"
deploy_builds
holds "Then Stripe's webhook puts the plan on again for the same customer, and a deploy builds"

api GET /v1/events -G -d type=customer.subscription.deleted -d limit=20 | python3 -c 'import json, sys
late = [e for e in json.load(sys.stdin)["data"] if e["data"]["object"]["id"] == sys.argv[1]]
# Under an id of its own: one Weft had before is known, and nothing more is done for it.
sys.stdout.write(json.dumps({**late[0], "id": late[0]["id"] + "_late"}) if late else "")' "$SUBSCRIPTION" > "$R/late.json"
[ -s "$R/late.json" ] || fail "Stripe has no customer.subscription.deleted event for $SUBSCRIPTION"
[ "$(deliver "$R/webhook-secret")" = 200 ] || fail "the late event was answered $(cat "$R/answer.json")"
grep -q '"accepted"' "$R/answer.json" || fail "the late event was not kept: $(cat "$R/answer.json")"
wait_for "the late event handled" 60 late_handled
standing_is active || fail "the late event put back $(billing | pick standing)"
holds "And a late event of the cancelled subscription leaves the plan on"

echo "whsec_$(openssl rand -hex 16)" > "$R/other-secret"
[ "$(deliver "$R/other-secret")" = 400 ] || fail "an event signed with another secret was answered $(cat "$R/answer.json")"
holds "And an event signed with another secret is refused"

weft --json activity | python3 -c 'import collections, json, sys
said = collections.Counter(e["what"] for e in json.load(sys.stdin) if e["by"] == "stripe")
for what, times in said.items(): print(f"  activity: {what} ({times})")
sys.exit(0 if said == collections.Counter({"plan on: 1 server, $5.00 a month": 1,
  "the last payment failed: Stripe is trying again": 1, "plan lapsed: new deploys and servers wait for a card": 1,
  "plan on: 3 servers, $8.00 a month": 1}) else 1)' | tee -a "$LOG/steps.log" || fail "the activity log is not each change once"
holds "And the activity log has each change Stripe made, once"

PORTAL=$(weft --json billing portal | pick url)
[[ $PORTAL == https://billing.stripe.com/* ]] || fail "weft billing portal gave no link at Stripe: $PORTAL"
holds "And the plan's portal link opens Stripe's customer portal"

# Every delivery Stripe's CLI forwarded was answered 200.
DELIVERED=$(grep -cE '<-- +\[200\]' "$LOG/stripe-cli.log" || true)
! grep -E '<-- +\[[0-9]+\]' "$LOG/stripe-cli.log" | grep -v '\[200\]' || fail "a forwarded delivery was not answered 200"
say "  Stripe's CLI forwarded $DELIVERED events, each answered 200"
