#!/usr/bin/env bash
# Verifies a live Weft production deployment (marketing site, dashboard, API routes, static assets,
# PostHog telemetry baked into weft.sh, and optionally the recorded deployed commit SHA).
set -euo pipefail

SITE_URL="${SITE_URL:-https://weft.sh}"
APP_URL="${APP_URL:-https://app.weft.sh}"
MCP_URL="${MCP_URL:-https://mcp.weft.sh}"
POSTHOG_HOST="${POSTHOG_HOST:-https://us.i.posthog.com}"
EXPECTED_SHA="${EXPECTED_SHA:-}"
DEPLOYED_FILE="${DEPLOYED_FILE:-/var/lib/weft-deploy/deployed}"
RETRIES="${RETRIES:-15}"
SLEEP_SECS="${SLEEP_SECS:-2}"

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=.github/deploy/posthog-key.sh
source "$SCRIPT_DIR/posthog-key.sh"

tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT

fetch_200() {
  local url=$1 out=$2 want=${3:-} code=""
  for _ in $(seq 1 "$RETRIES"); do
    code=$(curl -sS --max-time 10 -o "$out" -w '%{http_code}' "$url" || true)
    if [ "$code" = 200 ] && { [ -z "$want" ] || grep -qx "$want" "$out"; }; then
      echo "ok: GET $url -> 200${want:+ ($want)}"
      return 0
    fi
    sleep "$SLEEP_SECS"
  done
  echo "FAIL: GET $url returned $code after $RETRIES tries" >&2
  return 1
}

# Asks, and again while nothing answers (000) or a proxy says that nothing does: a deploy is put back for a wrong answer,
# never for one request lost on its way. Writes the answer to OUT, its headers to $tmp_dir/headers, and prints its status.
# Every check asks through here or fetch_200 (`cargo xtask check` holds it to that).
status_of() {
  local out=$1 code=""
  shift
  for _ in $(seq 1 "$RETRIES"); do
    code=$(curl -sS --max-time 15 -o "$out" -D "$tmp_dir/headers" -w '%{http_code}' "$@" || true)
    case "$code" in
      '' | 000 | 502 | 503 | 504) sleep "$SLEEP_SECS" ;;
      *) break ;;
    esac
  done
  printf '%s' "$code"
}

check_post_rejected() {
  local url=$1 code
  code=$(status_of /dev/null -X POST -H 'content-type: application/json' -d '{}' "$url")
  if [ "$code" = 401 ] || [ "$code" = 403 ]; then
    echo "ok: POST $url (signed-out) -> $code"
    return 0
  fi
  echo "FAIL: POST $url (signed-out) returned $code (expected 401 or 403)" >&2
  return 1
}

check_assets() {
  local base=$1 html=$2 pattern=$3 label=$4
  local assets count=0
  assets=$(grep -oE "$pattern" "$html" | sort -u || true)
  if [ -z "$assets" ]; then
    echo "FAIL: no $label assets found in $html" >&2
    return 1
  fi
  while IFS= read -r asset; do
    [ -z "$asset" ] && continue
    local code
    code=$(status_of /dev/null "${base}${asset}")
    if [ "$code" != 200 ]; then
      echo "FAIL: GET ${base}${asset} returned $code" >&2
      return 1
    fi
    count=$((count + 1))
  done <<< "$assets"
  echo "ok: $count $label asset(s) returned 200"
}

# Fetches each page's /_astro/*.js into DIR and checks the baked PostHog key and site tags.
check_site_posthog() {
  local js_dir=$1
  shift
  local html asset name code bundle key keys csp flags_code
  mkdir -p "$js_dir"

  for html in "$@"; do
    while IFS= read -r asset; do
      [ -z "$asset" ] && continue
      case "$asset" in
        *.js) ;;
        *) continue ;;
      esac
      name=$(basename "$asset")
      code=$(status_of "$js_dir/$name" "${SITE_URL}${asset}")
      if [ "$code" != 200 ]; then
        echo "FAIL: GET ${SITE_URL}${asset} returned $code" >&2
        return 1
      fi
    done < <(grep -oE '/_astro/[A-Za-z0-9._/-]+' "$html" | sort -u || true)
  done

  if ! compgen -G "$js_dir/*.js" > /dev/null; then
    echo "FAIL: no /_astro/*.js bundles downloaded for PostHog checks" >&2
    return 1
  fi

  keys=$(extract_posthog_keys_from_dir "$js_dir")
  if [ -z "$keys" ]; then
    echo "FAIL: no phc_… PostHog key baked into weft.sh /_astro/*.js" >&2
    return 1
  fi
  while IFS= read -r key; do
    [ -z "$key" ] && continue
    if ! valid_posthog_key "$key"; then
      echo "FAIL: baked PostHog key is malformed: ${key:0:80}" >&2
      return 1
    fi
  done <<< "$keys"
  key=$(printf '%s\n' "$keys" | head -n1)
  echo "ok: baked PostHog key is well-formed (${#key} chars)"

  bundle=$(cat "$js_dir"/*.js)
  if ! printf '%s' "$bundle" | grep -Eq 'product:[[:space:]]*[`"'\''"]weft[`"'\''"]'; then
    echo "FAIL: analytics bundle missing product:\"weft\"" >&2
    return 1
  fi
  if ! printf '%s' "$bundle" | grep -Eq 'surface:[[:space:]]*[`"'\''"]site[`"'\''"]'; then
    echo "FAIL: analytics bundle missing surface:\"site\"" >&2
    return 1
  fi
  echo "ok: analytics bundle has product:\"weft\" and surface:\"site\""

  code=$(status_of /dev/null -I "$SITE_URL/")
  csp=$(tr -d '\r' < "$tmp_dir/headers" | awk 'BEGIN{IGNORECASE=1} /^content-security-policy:/{sub(/^[^:]*:[[:space:]]*/,""); print}')
  if [ -n "$csp" ]; then
    if echo "$csp" | grep -Eqi 'connect-src|script-src|default-src'; then
      if ! echo "$csp" | grep -Fq 'us.i.posthog.com' || ! echo "$csp" | grep -Fq 'us-assets.i.posthog.com'; then
        echo "FAIL: Content-Security-Policy on ${SITE_URL} blocks PostHog hosts" >&2
        echo "  CSP: $csp" >&2
        return 1
      fi
    fi
  fi
  echo "ok: no Content-Security-Policy on ${SITE_URL} blocks us.i.posthog.com / us-assets.i.posthog.com"

  # PostHog's own answer: a few tries, as nothing here is put back because it is slow.
  flags_code=$(RETRIES=3 status_of "$tmp_dir/posthog-flags.json" \
    -X POST -H 'content-type: application/json' \
    -d "{\"token\":\"$key\",\"distinct_id\":\"weft-deploy-verify\",\"groups\":{}}" \
    "${POSTHOG_HOST}/flags/?v=2")
  if [ "$flags_code" = 401 ]; then
    echo "FAIL: PostHog /flags/?v=2 returned 401 for the baked public key" >&2
    return 1
  fi
  echo "ok: PostHog /flags/?v=2 did not refuse the baked key (HTTP $flags_code)"
}

fetch_200 "${APP_URL}/healthz" "$tmp_dir/healthz" ok
fetch_200 "${APP_URL}/" "$tmp_dir/app.html"
fetch_200 "${APP_URL}/v1/openapi.json" "$tmp_dir/openapi.json"

# An MCP client told to connect to mcp.weft.sh signs in only where that name says it is itself (RFC 9728, section 3.3):
# the control plane once called itself app.weft.sh there, and none could.
check_mcp_sign_in() {
  local base=$1 at="$1/.well-known/oauth-protected-resource/v1/mcp" code
  fetch_200 "$at" "$tmp_dir/mcp-resource.json"
  if ! grep -qF "\"resource\":\"$base/v1/mcp\"" "$tmp_dir/mcp-resource.json"; then
    echo "FAIL: $at names another resource than $base/v1/mcp: no MCP client can sign in there" >&2
    head -c 400 "$tmp_dir/mcp-resource.json" >&2 || true
    return 1
  fi
  code=$(status_of /dev/null -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"ping"}' "$base/v1/mcp")
  if [ "$code" != 401 ]; then
    echo "FAIL: POST $base/v1/mcp with no token returned $code (expected 401)" >&2
    return 1
  fi
  if ! grep -qiF "resource_metadata=\"$at\"" "$tmp_dir/headers"; then
    echo "FAIL: POST $base/v1/mcp with no token does not name $at" >&2
    head -n 12 "$tmp_dir/headers" >&2
    return 1
  fi
  echo "ok: an MCP client can sign in at $base/v1/mcp"
}
check_mcp_sign_in "$APP_URL"
check_mcp_sign_in "$MCP_URL"

fetch_200 "${SITE_URL}/" "$tmp_dir/site.html"
if ! grep -q "${APP_URL}/v1/auth/github" "$tmp_dir/site.html"; then
  echo "FAIL: ${SITE_URL}/ does not link to ${APP_URL}/v1/auth/github" >&2
  exit 1
fi
echo "ok: ${SITE_URL}/ links to ${APP_URL}/v1/auth/github"

fetch_200 "${SITE_URL}/pricing" "$tmp_dir/pricing.html"
if grep -q '\[Team price\]' "$tmp_dir/pricing.html"; then
  echo "FAIL: ${SITE_URL}/pricing still contains bracketed placeholder [Team price]" >&2
  exit 1
fi
echo "ok: ${SITE_URL}/pricing has no [Team price] placeholder"

fetch_200 "${SITE_URL}/docs" "$tmp_dir/docs.html"
fetch_200 "${SITE_URL}/docs/quick-start" "$tmp_dir/quick-start.html"
fetch_200 "${SITE_URL}/docs/guide" "$tmp_dir/guide.html"
fetch_200 "${SITE_URL}/docs/self-hosting" "$tmp_dir/self-hosting.html"

check_assets "$SITE_URL" "$tmp_dir/site.html" '/_astro/[A-Za-z0-9._/-]+' "_astro"
check_assets "$APP_URL" "$tmp_dir/app.html" '/_next/static/[A-Za-z0-9._/-]+' "_next/static"

check_site_posthog "$tmp_dir/astro_js" \
  "$tmp_dir/site.html" "$tmp_dir/pricing.html" "$tmp_dir/docs.html"

# Whether URL's answer sends each header given (`Name: value`), once: said twice, it is two answers to one question (#274).
check_guard() {
  local url=$1 code want name sent
  shift
  code=$(status_of /dev/null "$url")
  for want in "$@"; do
    name=${want%%:*}
    sent=$(tr -d '\r' < "$tmp_dir/headers" | grep -i "^$name:" || true)
    if [ "$(grep -c . <<< "$sent")" != 1 ] || ! grep -qixF -- "$want" <<< "$sent"; then
      echo "FAIL: GET $url ($code) should send \`$want\` once, and sent: ${sent:-no $name}" >&2
      return 1
    fi
  done
  echo "ok: GET $url ($code) sends each of its $# guarding headers once"
}

# What the Caddyfile has each name send: a page, what the control plane answers, and an address with nothing there.
check_every_guard() {
  local every=("Strict-Transport-Security: max-age=63072000" "X-Content-Type-Options: nosniff")
  local site=("${every[@]}" "Referrer-Policy: strict-origin-when-cross-origin"
    "Content-Security-Policy: frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self'")
  check_guard "${SITE_URL}/" "${site[@]}" &&
    check_guard "${SITE_URL}/no-such-page-of-weft" "${site[@]}" &&
    check_guard "${SITE_URL}/api/tools/vps-size" "${every[@]}" &&
    check_guard "${APP_URL}/" "${every[@]}" &&
    check_guard "${MCP_URL}/healthz" "${every[@]}" &&
    check_guard "${MCP_URL}/" "${every[@]}"
}
check_every_guard

check_post_rejected "${APP_URL}/v1/feedback"
check_post_rejected "${APP_URL}/v1/client-errors"

# Keyless tools on weft.sh are proxied by Caddy to weft-control-plane (not static files / Vercel Edge).
check_tools_api() {
  local path=$1 payload=$2 code
  code=$(status_of "$tmp_dir/tools-body.json" \
    -X POST -H 'content-type: application/json' -H 'x-weft-tool-source: agent-api' \
    -d "$payload" "${SITE_URL}${path}")
  if [ "$code" != 200 ]; then
    echo "FAIL: POST ${SITE_URL}${path} returned $code (expected 200 from weft-control-plane via Caddy)" >&2
    head -c 400 "$tmp_dir/tools-body.json" >&2 || true
    echo >&2
    return 1
  fi
  if ! grep -q '"source"' "$tmp_dir/tools-body.json"; then
    echo "FAIL: POST ${SITE_URL}${path} body has no source (not the control-plane tools handler?)" >&2
    return 1
  fi
  echo "ok: POST ${SITE_URL}${path} -> 200 (tools API via control plane)"
}
check_tools_api "/api/tools/vercel-savings" '{"team_seats":2,"monthly_bandwidth_gb":100}'
check_tools_api "/api/tools/vercel-json-check" \
  '{"vercel_json":{"rewrites":[{"source":"/(.*)","destination":"/"}]}}'

# Personal referral short links (decision 0198): Caddy must 302 `/r/<code>` → `/?ref=<code>`.
# A bare `redir /?ref=…` (no `*`) returns empty 200 and must never ship.
check_referral_redirect() {
  local code=smoke-check
  local url="${SITE_URL}/r/${code}"
  local headers status location
  status=$(status_of /dev/null --max-redirs 0 "$url")
  headers=$(tr -d '\r' < "$tmp_dir/headers" 2>/dev/null || true)
  location=$(printf '%s' "$headers" | awk 'BEGIN{IGNORECASE=1} /^location:/{sub(/^[^:]*:[[:space:]]*/,""); print; exit}')
  if [ "$status" != "302" ]; then
    echo "FAIL: GET $url returned HTTP $status (expected 302 Location: /?ref=${code})" >&2
    printf '%s\n' "$headers" | head -n 20 >&2 || true
    return 1
  fi
  case "$location" in
    "/?ref=${code}"|"${SITE_URL}/?ref=${code}"|"http://weft.sh/?ref=${code}"|"https://weft.sh/?ref=${code}")
      echo "ok: GET $url -> 302 Location: $location"
      ;;
    *)
      echo "FAIL: GET $url -> 302 but Location was '$location' (expected /?ref=${code})" >&2
      return 1
      ;;
  esac
}
check_referral_redirect

# Each name nginx passes on, from the list it includes (decision 0269) and no other: over TLS an answer of any status, which
# curl gives only when it takes the certificate, and without TLS a 308 to the same name. It ends at the first that fails: a
# name that never answers takes minutes, and past the job's time limit nothing is put back.
check_front_door() {
  local map=$1 names name code location
  names=$(awk '{ sub(/#.*/, "") } NF { print $1 }' "$map")
  if [ -z "$names" ]; then
    echo "FAIL: $map names nothing" >&2
    return 1
  fi
  for name in $names; do
    code=$(status_of /dev/null "https://$name/")
    if [ -z "$code" ] || [ "$code" = 000 ]; then
      echo "FAIL: GET https://$name/ got no answer with a good certificate (docs/working/flow.md, \"A name under weft.sh\")" >&2
      return 1
    fi
    echo "ok: GET https://$name/ -> $code"
    code=$(status_of /dev/null "http://$name/")
    location=$(tr -d '\r' < "$tmp_dir/headers" | sed -n 's/^[Ll]ocation: *//p')
    if [ "$code" != 308 ] || [ "$location" != "https://$name/" ]; then
      echo "FAIL: GET http://$name/ returned $code to '$location' (expected 308 to https://$name/)" >&2
      return 1
    fi
    echo "ok: GET http://$name/ -> 308 $location"
  done
}
# Late, as Caddy may still be getting a new name's certificate.
check_front_door "$SCRIPT_DIR/nginx/https-names.map"

if [ -n "$EXPECTED_SHA" ]; then
  if [ ! -f "$DEPLOYED_FILE" ]; then
    echo "FAIL: $DEPLOYED_FILE does not exist" >&2
    exit 1
  fi
  actual_sha=$(awk '{print $2}' "$DEPLOYED_FILE")
  case "$actual_sha" in
    "${EXPECTED_SHA}"*)
      echo "ok: $DEPLOYED_FILE matches $EXPECTED_SHA ($actual_sha)"
      ;;
    *)
      echo "FAIL: $DEPLOYED_FILE has '$actual_sha', expected '$EXPECTED_SHA'" >&2
      exit 1
      ;;
  esac
fi

echo "all live deploy checks passed"
