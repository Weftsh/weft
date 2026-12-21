#!/usr/bin/env bash
# Heal and verify the control plane's /etc/weft tree on weft-sh (decision 0205).
# Sourced by install.sh; also run as `bash etc-weft.sh verify` from deploy.yml.
# WEFT_DEPLOY_ETC_WEFT overrides the path (tests only).
# WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY=1 skips verify (unit tests whose chown is a shim).
set -euo pipefail

etc_weft_path() {
  printf '%s\n' "${WEFT_DEPLOY_ETC_WEFT:-/etc/weft}"
}

# Restore root:weft ownership across the whole tree, directories to 0750, and strip world
# bits from files without loosening secret modes (0600 stays 0600; 0644 becomes 0640).
heal_etc_weft() {
  local etc
  etc="$(etc_weft_path)"
  if [ ! -d "$etc" ] || ! getent group weft >/dev/null 2>&1; then
    return 0
  fi
  chown -R root:weft "$etc" 2>/dev/null || true
  find "$etc" -type d -exec chmod 0750 {} + 2>/dev/null || true
  find "$etc" -type f -exec chmod o-rwx {} + 2>/dev/null || true
}

weft_can() {
  local op=$1 path=$2
  runuser -u weft -- test "$op" "$path" 2>/dev/null && return 0
  su -s /bin/sh weft -c "test $op \"$path\"" 2>/dev/null && return 0
  return 1
}

# Fail loud (non-zero) if /etc/weft or its control-plane tree drifted.
verify_etc_weft() {
  local etc path owner group mode bad=0 world secrets secret
  if [ "${WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY:-}" = 1 ]; then
    echo "ok: skipped /etc/weft verify (WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY=1)"
    return 0
  fi
  etc="$(etc_weft_path)"
  if [ ! -d "$etc" ]; then
    echo "verify_etc_weft: missing directory $etc" >&2
    return 1
  fi
  if ! getent group weft >/dev/null 2>&1; then
    echo "verify_etc_weft: group weft is missing (control plane secrets need it)" >&2
    return 1
  fi

  owner="$(stat -c '%U' "$etc")"
  group="$(stat -c '%G' "$etc")"
  mode="$(stat -c '%a' "$etc")"
  if [ "$owner" != root ] || [ "$group" != weft ] || [ "$mode" != 750 ]; then
    echo "verify_etc_weft: $etc is ${owner}:${group} mode ${mode}, want root:weft 750" >&2
    bad=1
  fi

  while IFS= read -r -d '' path; do
    [ "$path" = "$etc" ] && continue
    owner="$(stat -c '%U' "$path")"
    group="$(stat -c '%G' "$path")"
    if [ "$owner" != root ] || [ "$group" != weft ]; then
      echo "verify_etc_weft: $path is ${owner}:${group}, want root:weft" >&2
      bad=1
    fi
    if [ -d "$path" ]; then
      mode="$(stat -c '%a' "$path")"
      if [ "$mode" != 750 ]; then
        echo "verify_etc_weft: directory $path mode ${mode}, want 750" >&2
        bad=1
      fi
    fi
  done < <(find "$etc" -print0)

  world="$(find "$etc" \( -type f -o -type d \) -perm -0004 -print || true)"
  if [ -n "$world" ]; then
    echo "verify_etc_weft: world-readable paths under $etc (secrets must never be):" >&2
    printf '%s\n' "$world" >&2
    bad=1
  fi

  if id -u weft >/dev/null 2>&1; then
    if ! weft_can -x "$etc"; then
      echo "verify_etc_weft: user weft cannot traverse $etc" >&2
      bad=1
    fi
    secrets="$etc/control-plane.env"
    for secret in "$etc"/*.pem; do
      [ -e "$secret" ] || continue
      secrets="$secrets $secret"
    done
    for secret in $secrets; do
      [ -e "$secret" ] || continue
      if weft_can -r "$secret"; then
        continue
      fi
      mode="$(stat -c '%a' "$secret")"
      case "$mode" in
        600 | 400) ;;
        *)
          echo "verify_etc_weft: user weft cannot read $secret (mode $mode)" >&2
          bad=1
          ;;
      esac
    done
  fi

  if [ "$bad" -ne 0 ]; then
    echo "verify_etc_weft: /etc/weft ownership or mode drifted (decision 0205)" >&2
    return 1
  fi
  echo "ok: $etc tree is root:weft; directories 750; no world-readable secrets"
  return 0
}

# When executed directly: `bash etc-weft.sh heal|verify`.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  case "${1:-}" in
    heal) heal_etc_weft ;;
    verify) verify_etc_weft ;;
    *)
      echo "usage: $0 heal|verify" >&2
      exit 2
      ;;
  esac
fi
