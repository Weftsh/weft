#!/usr/bin/env bash
# Heal and verify the control plane's /etc/weft tree on weft-sh (decision 0205).
# Sourced by install.sh; also run as `bash etc-weft.sh verify` from deploy.yml.
# WEFT_DEPLOY_ETC_WEFT overrides the path (tests only).
# WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY=1 skips verify (unit tests whose chown is a shim).
set -euo pipefail

etc_weft_path() {
  printf '%s\n' "${WEFT_DEPLOY_ETC_WEFT:-/etc/weft}"
}

# The group the control plane's files here are given to: the one it alone runs in, or weft, which the agent and every app
# run in, only where it runs as weft or in a group of weft's, as that is then how it reads them. Nothing where that cannot
# be told (systemd does not answer, or knows no such unit or user): each file then keeps the group it has, so no deploy
# takes one from the control plane, or gives one to the apps.
control_plane_group() {
  local systemctl=${WEFT_DEPLOY_SYSTEMCTL-systemctl} unit user group
  [ -n "$systemctl" ] || return 0
  unit="$("$systemctl" show -p LoadState -p User -p Group weft-control-plane 2>/dev/null)" || return 0
  grep -qx LoadState=loaded <<<"$unit" || return 0
  user="$(sed -n 's/^User=//p' <<<"$unit")"
  user="$(id -u "${user:-root}" 2>/dev/null)" || return 0
  if [ "$user" = "$(id -u weft 2>/dev/null)" ]; then
    echo weft
    return 0
  fi
  group="$(sed -n 's/^Group=//p' <<<"$unit")"
  group="${group:-$(id -g "$user" 2>/dev/null)}"
  group="$(getent group "$group" 2>/dev/null | cut -d : -f 1)"
  [ -n "$group" ] || return 0
  case " $(id -nG weft 2>/dev/null) " in *" $group "*) group=weft ;; esac
  printf '%s\n' "$group"
}

# Runs `find <tree>` on every file that is the control plane's own: all but what the agent's install puts there.
control_plane_files() {
  local etc=$1
  shift
  find "$etc" -type f ! -path "$etc/agent.env" ! -path "$etc/router.env" ! -path "$etc/firewall.nft" "$@"
}

# Directories back to root:weft 0750, each file to the group that is to read it, and no world bits on any file, without
# loosening secret modes (0600 stays 0600; 0644 becomes 0640).
heal_etc_weft() {
  local etc group path
  etc="$(etc_weft_path)"
  if [ ! -d "$etc" ] || ! getent group weft >/dev/null 2>&1; then
    return 0
  fi
  group="$(control_plane_group)"
  if [ "$group" = weft ]; then
    # The log this goes to may be anyone's to read: it names what to do, and the decision says why.
    echo "etc-weft: $etc keeps group weft whole, which is how the control plane reads it: give it a user of its own" \
      "(decision 0205)" >&2
    chown -R root:weft "$etc" 2>/dev/null || true
  else
    find "$etc" -type d -exec chown root:weft {} + 2>/dev/null || true
    for path in "$etc/agent.env" "$etc/router.env" "$etc/firewall.nft"; do
      if [ -f "$path" ]; then chown root:weft "$path" 2>/dev/null || true; fi
    done
    if [ -n "$group" ]; then
      # Its owner stays, who may be the control plane's own user, but for a file the agent's user could read as its own.
      control_plane_files "$etc" -user weft -exec chown root {} \; 2>/dev/null || true
      control_plane_files "$etc" -exec chgrp "$group" {} \; 2>/dev/null || true
    else
      echo "etc-weft: cannot tell whom the control plane runs as: its files in $etc keep the group each has" >&2
    fi
  fi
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
  local etc path owner group mode bad=0 world secrets secret own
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

  own="$(control_plane_group)"
  while IFS= read -r -d '' path; do
    [ "$path" = "$etc" ] && continue
    if [ "$own" != weft ] && [ -n "$(control_plane_files "$etc" -path "$path")" ]; then
      # Whose it should be cannot be told, and heal left it as it was.
      [ -n "$own" ] || continue
      # Every other group than weft's keeps it from the apps, and heal has just given it the control plane's.
      if [ "$(stat -c '%G' "$path")" = weft ]; then
        echo "verify_etc_weft: $path is in group weft, want $own (decision 0205)" >&2
        bad=1
      elif weft_can -r "$path"; then
        echo "verify_etc_weft: warning: user weft can read $path" >&2
      fi
      continue
    fi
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
  fi

  # Only where it reads them through weft's group.
  if [ "$own" = weft ] && id -u weft >/dev/null 2>&1; then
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
  echo "ok: $etc is root:weft; directories 750; no world-readable secrets; the control plane's files are in" \
    "${own:+group }${own:-the groups they had}"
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
