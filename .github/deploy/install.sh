#!/bin/bash
# Run on weft-sh by .github/workflows/deploy.yml: installs a built control plane, its dashboard and the marketing
# site, each swapped into place atomically, restarts the control plane, and puts the previous ones back if it does
# not come up healthy. When deploy.tgz holds a Caddyfile, validates it, then installs it to /etc/caddy/Caddyfile and
# reloads Caddy before anything else is swapped: a Caddy that does not take it keeps what it runs, and the deploy
# stops there. When it holds the front door's names (nginx/), front-door.sh puts them in before Caddy, or stops the deploy
# in the same way. A rollback restores the previous front door, Caddyfile and deployed marker. When it holds a
# control-plane.public.env, the control plane's unit reads it last, and a rollback puts back what was there. Usage:
# install.sh <dir with deploy.tgz and deploy.tgz.sha256> <commit>
set -euo pipefail

dir=$1
commit=$2
cd "$dir"
sha256sum -c deploy.tgz.sha256

new="$dir/unpacked"
rm -rf "$new" && mkdir -p "$new"
tar -C "$new" -xzf deploy.tgz
test -x "$new/weft-control-plane"
test -f "$new/site/index.html"
test -f "$new/dashboard/index.html"
# Files and folders and nothing else: a link among them would have Caddy, or root copying them below, follow it to
# anything on this server.
other=$(find "$new" ! -type f ! -type d -print -quit)
if [ -n "$other" ]; then
  echo "deploy.tgz holds something that is neither a file nor a folder: ${other#"$new"/}" >&2
  exit 1
fi

stamp=$(date -u +%Y%m%dT%H%M%SZ)
keep="${WEFT_DEPLOY_KEEP:-/var/lib/weft-deploy/previous}"
deployed_file="${WEFT_DEPLOY_RECORD:-/var/lib/weft-deploy/deployed}"
rm -rf "$keep" && mkdir -p "$keep" "$(dirname "$deployed_file")"

bin="${WEFT_DEPLOY_BIN:-/usr/local/bin/weft-control-plane}"
dash="${WEFT_DEPLOY_DASH:-/usr/local/share/weft/dashboard}"
site="${WEFT_DEPLOY_SITE:-/var/www/weft-site}"
caddyfile="${WEFT_DEPLOY_CADDYFILE:-/etc/caddy/Caddyfile}"
caddy_bin="${WEFT_DEPLOY_CADDY_BIN:-caddy}"
settings="${WEFT_DEPLOY_SETTINGS:-/etc/systemd/system/weft-control-plane.service.d/deploy.env}"
health_url="${WEFT_DEPLOY_HEALTH_URL:-http://127.0.0.1:4700/healthz}"
health_tries="${WEFT_DEPLOY_HEALTH_TRIES:-30}"
health_sleep="${WEFT_DEPLOY_HEALTH_SLEEP:-1}"
owner="${WEFT_DEPLOY_OWNER-root:root}"
# Empty WEFT_DEPLOY_SYSTEMCTL skips systemctl (unit tests); default is the real systemctl.
systemctl_bin="${WEFT_DEPLOY_SYSTEMCTL-systemctl}"

have_caddy=0
if [ -f "$new/Caddyfile" ]; then
  have_caddy=1
  # Refuse a bad Caddyfile before swapping the binary, site, dashboard or live config.
  "$caddy_bin" validate --config "$new/Caddyfile" --adapter caddyfile
fi

cp -a "$bin" "$keep/weft-control-plane"
cp -a "$dash" "$keep/dashboard"
cp -a "$site" "$keep/site"
if [ "$have_caddy" -eq 1 ] && [ -e "$caddyfile" ]; then
  cp -a "$caddyfile" "$keep/Caddyfile"
fi
if [ -e "$settings" ]; then
  cp -a "$settings" "$keep/control-plane.public.env"
fi
if [ -e "$deployed_file" ]; then
  cp -a "$deployed_file" "$keep/deployed"
fi

install_bin() {
  local src=$1 dst=$2
  if [ -n "$owner" ]; then
    local user="${owner%%:*}" group="${owner#*:}"
    install -m 0755 -o "$user" -g "$group" "$src" "$dst.new"
  else
    install -m 0755 "$src" "$dst.new"
  fi
  mv -f "$dst.new" "$dst"
}

install_file() {
  local src=$1 dst=$2 mode=$3
  mkdir -p "$(dirname "$dst")"
  if [ -n "$owner" ]; then
    local user="${owner%%:*}" group="${owner#*:}"
    install -m "$mode" -o "$user" -g "$group" "$src" "$dst.new"
  else
    install -m "$mode" "$src" "$dst.new"
  fi
  mv -f "$dst.new" "$dst"
}

run_systemctl() {
  if [ -z "$systemctl_bin" ]; then
    return 0
  fi
  "$systemctl_bin" "$@"
}

# deploy.yml uploads the scripts this one runs beside it; local tests run it from .github/deploy/.
script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

# The front door before Caddy, which gets a new name's certificate through it. One that is not taken is as it was when this
# fails, and the deploy stops here.
if [ -d "$new/nginx" ]; then
  bash "$script_dir/front-door.sh" in "$new/nginx"
fi

# deploy.yml's roll back runs the same: the copy that is kept with the files, when the deploy brought any.
front_door_back() {
  if [ -e "$keep/front-door.sh" ]; then
    bash "$keep/front-door.sh" back || echo "the front door is not as it was before this deploy" >&2
  fi
}

reload_caddy() {
  run_systemctl reload caddy
}

# Then Caddy, while nothing else has been swapped: one it does not take (the Caddy that runs may be older than the one
# that validated it) leaves the site as it was, and the file on disk is put back for Caddy's next start.
if [ "$have_caddy" -eq 1 ]; then
  install_file "$new/Caddyfile" "$caddyfile" 0644
  if ! reload_caddy; then
    echo "Caddy did not take the new Caddyfile; putting the previous one back, with nothing else changed" >&2
    if [ -e "$keep/Caddyfile" ]; then
      install_file "$keep/Caddyfile" "$caddyfile" 0644
      reload_caddy || echo "Caddy does not take the previous Caddyfile either: look at \`systemctl status caddy\`" >&2
    else
      rm -f "$caddyfile"
    fi
    front_door_back
    exit 1
  fi
fi

# A binary is replaced by renaming a new file over it, never written in place (which a running program refuses).
install_bin "$new/weft-control-plane" "$bin"

# A folder is swapped by renaming: the new one in beside it, the old one aside, the new one into its place.
swap_dir() { # new old
  local src=$1 dst=$2
  rm -rf "$dst.next" "$dst.old"
  cp -a "$src" "$dst.next"
  if [ -n "$owner" ]; then
    chown -R "$owner" "$dst.next"
  fi
  chmod -R u=rwX,go=rX "$dst.next"
  mv "$dst" "$dst.old"
  mv "$dst.next" "$dst"
  rm -rf "$dst.old"
}
swap_dir "$new/dashboard" "$dash"
swap_dir "$new/site" "$site"

if [ -f "$new/control-plane.public.env" ]; then
  install_file "$new/control-plane.public.env" "$settings" 0644
  # systemd reads a drop-in's files after the unit's own, and the last to set a name wins; `-`, so that none is none.
  printf '[Service]\nEnvironmentFile=-%s\n' "$settings" > "$dir/deploy.conf"
  install_file "$dir/deploy.conf" "${settings%.env}.conf" 0644
  run_systemctl daemon-reload
fi

# Asks the control plane itself, never through Caddy, which waits for one that is not there. Says how long the restart was:
# the wait in the Caddyfile has to be longer.
healthy() {
  for _ in $(seq 1 "$health_tries"); do
    if [ "$(curl -s -o /dev/null -w '%{http_code}' "$health_url")" = 200 ]; then
      echo "the control plane answered $((SECONDS - restarted)) s after its restart began"
      return 0
    fi
    sleep "$health_sleep"
  done
  return 1
}

# Heal and verify the whole /etc/weft tree (decision 0205). WEFT_DEPLOY_ETC_WEFT is for tests only.
if [ ! -f "$script_dir/etc-weft.sh" ]; then
  echo "etc-weft.sh not found beside install.sh at $script_dir" >&2
  exit 1
fi
# shellcheck source=etc-weft.sh
source "$script_dir/etc-weft.sh"

heal_etc_weft
verify_etc_weft
restarted=$SECONDS
run_systemctl restart weft-control-plane
if healthy && { [ -z "$systemctl_bin" ] || "$systemctl_bin" is-active --quiet weft-control-plane; }; then
  printf '%s %s\n' "$stamp" "$commit" > "$deployed_file"
  echo "deployed $commit"
  rm -rf "$dir"
  exit 0
fi

echo "the control plane did not come up healthy after deploying $commit; putting the previous deploy back" >&2
if [ -n "$systemctl_bin" ]; then
  journalctl -u weft-control-plane --since "-2 min" --no-pager | tail -40 >&2 || true
fi
install_bin "$keep/weft-control-plane" "$bin"
swap_dir "$keep/dashboard" "$dash"
swap_dir "$keep/site" "$site"
front_door_back
if [ "$have_caddy" -eq 1 ] && [ -e "$keep/Caddyfile" ]; then
  install_file "$keep/Caddyfile" "$caddyfile" 0644
  reload_caddy
fi
if [ -e "$keep/control-plane.public.env" ]; then
  install_file "$keep/control-plane.public.env" "$settings" 0644
else
  rm -f "$settings"
fi
if [ -e "$keep/deployed" ]; then
  cp -a "$keep/deployed" "$deployed_file"
elif [ -e "$deployed_file" ]; then
  # No previous marker: do not leave a rolled-back commit recorded as live.
  rm -f "$deployed_file"
fi
heal_etc_weft
verify_etc_weft
restarted=$SECONDS
run_systemctl restart weft-control-plane
healthy || echo "the previous deploy is not healthy either" >&2
exit 1
