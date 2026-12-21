#!/usr/bin/env bash
# Shared PostHog public project-key checks for deploy builds and live verification.
# A key must be a single line matching ^phc_[A-Za-z0-9]{40,}$ (no whitespace, no shell noise).
set -euo pipefail

# Returns 0 when KEY is a well-formed PostHog project API key.
valid_posthog_key() {
  local key=${1-}
  # Reject empty, newlines, carriage returns, spaces/tabs, and any non [A-Za-z0-9_] char.
  case "$key" in
    '' | *$'\n'* | *$'\r'* | *[[:space:]]* | *[!A-Za-z0-9_]*) return 1 ;;
  esac
  [[ "$key" =~ ^phc_[A-Za-z0-9]{40,}$ ]]
}

# Prints every phc_… token found under DIR (files only), unique, one per line.
extract_posthog_keys_from_dir() {
  local dir=$1
  if [ ! -d "$dir" ]; then
    echo "posthog-key: not a directory: $dir" >&2
    return 1
  fi
  grep -RhoE 'phc_[A-Za-z0-9]{40,}' "$dir" 2>/dev/null | sort -u || true
}

# Fails unless DIR's baked keys are well-formed and at least one is present.
check_posthog_bundle() {
  local dir=$1
  local keys key count=0
  keys=$(extract_posthog_keys_from_dir "$dir")
  if [ -z "$keys" ]; then
    echo "posthog-key: no phc_… key found under $dir" >&2
    return 1
  fi
  while IFS= read -r key; do
    [ -z "$key" ] && continue
    if ! valid_posthog_key "$key"; then
      echo "posthog-key: malformed baked key under $dir: ${key:0:80}" >&2
      return 1
    fi
    count=$((count + 1))
  done <<< "$keys"
  echo "ok: $count well-formed PostHog key(s) under $dir"
}

usage() {
  cat >&2 <<'EOF'
usage:
  posthog-key.sh validate <key>
  posthog-key.sh check-bundle <dir>
  posthog-key.sh extract-from-bundle <dir>
EOF
  exit 2
}

# When sourced (by verify-live.sh), only the functions above are defined.
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then
  return 0
fi

cmd=${1-}
case "$cmd" in
  validate)
    [ $# -eq 2 ] || usage
    if valid_posthog_key "$2"; then
      echo "ok: PostHog key is well-formed"
      exit 0
    fi
    echo "posthog-key: PUBLIC_POSTHOG_KEY is malformed (want ^phc_[A-Za-z0-9]{40,}\$, single line)" >&2
    exit 1
    ;;
  check-bundle)
    [ $# -eq 2 ] || usage
    check_posthog_bundle "$2"
    ;;
  extract-from-bundle)
    [ $# -eq 2 ] || usage
    extract_posthog_keys_from_dir "$2"
    ;;
  *)
    usage
    ;;
esac
