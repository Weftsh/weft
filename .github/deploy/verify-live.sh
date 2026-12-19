#!/usr/bin/env bash
# Verifies a live Weft production deployment (marketing site, dashboard, API routes, static assets,
# and optionally the recorded deployed commit SHA).
set -euo pipefail

SITE_URL="${SITE_URL:-https://weft.sh}"
APP_URL="${APP_URL:-https://app.weft.sh}"
EXPECTED_SHA="${EXPECTED_SHA:-}"
DEPLOYED_FILE="${DEPLOYED_FILE:-/var/lib/weft-deploy/deployed}"
RETRIES="${RETRIES:-15}"
SLEEP_SECS="${SLEEP_SECS:-2}"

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

check_post_rejected() {
  local url=$1 code
  code=$(curl -sS --max-time 10 -o /dev/null -w '%{http_code}' \
    -X POST -H 'content-type: application/json' -d '{}' "$url" || true)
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
    code=$(curl -sS --max-time 10 -o /dev/null -w '%{http_code}' "${base}${asset}" || true)
    if [ "$code" != 200 ]; then
      echo "FAIL: GET ${base}${asset} returned $code" >&2
      return 1
    fi
    count=$((count + 1))
  done <<< "$assets"
  echo "ok: $count $label asset(s) returned 200"
}

fetch_200 "${APP_URL}/healthz" "$tmp_dir/healthz" ok
fetch_200 "${APP_URL}/" "$tmp_dir/app.html"
fetch_200 "${APP_URL}/v1/openapi.json" "$tmp_dir/openapi.json"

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
fetch_200 "${SITE_URL}/docs/guide" "$tmp_dir/guide.html"
fetch_200 "${SITE_URL}/docs/self-hosting" "$tmp_dir/self-hosting.html"

check_assets "$SITE_URL" "$tmp_dir/site.html" '/_astro/[A-Za-z0-9._/-]+' "_astro"
check_assets "$APP_URL" "$tmp_dir/app.html" '/_next/static/[A-Za-z0-9._/-]+' "_next/static"

check_post_rejected "${APP_URL}/v1/feedback"
check_post_rejected "${APP_URL}/v1/client-errors"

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
