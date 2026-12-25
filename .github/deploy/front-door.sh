#!/usr/bin/env bash
# The names nginx passes on, on weft-sh: the two files of .github/deploy/nginx/ (decision 0269).
#
#   front-door.sh in <folder>   puts the folder's files where nginx includes them from, keeping what was there. When nginx
#                               includes both and one changed, it tests them and only then reloads. Files it does not take
#                               are put back, and this fails: the deploy stops there.
#   front-door.sh back          puts back what `in` kept. install.sh and deploy.yml's roll back both run the copy that
#                               `in` leaves with the kept files, so a deploy that brought no files has nothing to run.
#
# A deploy's log is public and nginx's own words name everything else on this server, so they go to a file only root can
# read. Whatever runs nginx here, or systemctl for it, does so through `privately` or `ask`.
# The WEFT_DEPLOY_... names are for tests.
set -euo pipefail

files=(https-names.map http-names.conf)
# A folder nginx does not read by itself: its own configuration has to include each file.
at="${WEFT_DEPLOY_NGINX_DIR:-/etc/nginx/weft}"
keep="${WEFT_DEPLOY_KEEP:-/var/lib/weft-deploy/previous}"
log="${WEFT_DEPLOY_NGINX_LOG:-/var/lib/weft-deploy/nginx.log}"
nginx_bin="${WEFT_DEPLOY_NGINX:-nginx}"
systemctl_bin="${WEFT_DEPLOY_SYSTEMCTL-systemctl}"
owner="${WEFT_DEPLOY_OWNER-root:root}"

privately() {
  "$@" >> "$log" 2>&1
}

reload_nginx() {
  [ -z "$systemctl_bin" ] || privately "$systemctl_bin" reload nginx
}

# Asks nginx which files it includes. `answer` is then `both`, `not-both`, `no-nginx`, or `unknown` where it is there and
# does not say, as when its configuration is broken; and `said` is all it said.
ask() {
  said=""
  answer=no-nginx
  command -v "$nginx_bin" > /dev/null || return 0
  (umask 077 && : >> "$log")
  echo "what nginx says of the front door is in $log on the server, for root alone"
  answer=unknown
  if said=$("$nginx_bin" -T 2>&1); then
    answer=not-both
    if includes "${files[0]}" && includes "${files[1]}"; then answer=both; fi
  fi
  printf '%s\n' "$said" >> "$log"
}

includes() {
  grep -qxF "# configuration file $at/$1:" <<< "$said"
}

# Whether the file $2 is in place as it is in folder $1.
same() {
  cmp -s "$1/$2" "$at/$2"
}

put() {
  if [ -n "$owner" ]; then
    install -m 0644 -o "${owner%%:*}" -g "${owner#*:}" "$1/$2" "$at/$2.new" || return 1
  else
    install -m 0644 "$1/$2" "$at/$2.new" || return 1
  fi
  mv -f "$at/$2.new" "$at/$2"
}

put_all() {
  put "$1" "${files[0]}" && put "$1" "${files[1]}"
}

put_in() {
  local new=$1 file changed=0 reloading=0
  : > "$log.new" && chmod 0600 "$log.new" && mv -f "$log.new" "$log"
  mkdir -p "$keep/nginx"
  for file in "${files[@]}"; do
    test -f "$new/$file"
    if [ -e "$at/$file" ]; then cp -p "$at/$file" "$keep/nginx/$file"; fi
    same "$new" "$file" || changed=1
  done
  cp "${BASH_SOURCE[0]}" "$keep/front-door.sh"

  ask
  if [ "$answer" = unknown ]; then
    if [ "$changed" = 1 ]; then
      echo "nginx cannot say what it includes, so the front door's files stay as they were, with nothing else changed" >&2
      return 1
    fi
    echo "::warning::nginx cannot say what it includes. This deploy does not change the front door's files, so it goes on"
    return 0
  fi
  if [ "$answer" != both ]; then
    echo "::warning::the front door does not use $at/${files[0]} and $at/${files[1]}: nginx does not include both"
    if [ "$changed" = 1 ]; then
      install -d -m 0755 "$at"
      put_all "$new"
    fi
    return 0
  fi
  [ "$changed" = 1 ] || return 0

  # nginx includes both, so both were there and both are kept.
  if put_all "$new" && privately "$nginx_bin" -t && reloading=1 && reload_nginx; then
    echo "the front door passes on the names of this deploy"
    return 0
  fi
  echo "nginx refused the front door's new files; putting the previous ones back, with nothing else changed" >&2
  put_all "$keep/nginx"
  if [ "$reloading" = 1 ]; then
    reload_nginx || echo "nginx does not reload with the previous files either: look at $log" >&2
  fi
  return 1
}

put_back() {
  local file changed=0 added=0
  for file in "${files[@]}"; do
    if [ ! -e "$keep/nginx/$file" ]; then
      if [ -e "$at/$file" ]; then added=1; fi
    elif ! same "$keep/nginx" "$file"; then
      put "$keep/nginx" "$file"
      changed=1
    fi
  done
  [ "$changed$added" != 00 ] || return 0

  # Asked with the previous files in place, which tests them too.
  ask
  for file in "${files[@]}"; do
    if [ -e "$keep/nginx/$file" ] || [ ! -e "$at/$file" ]; then continue; fi
    # One that nginx includes, or may, stays: without it nginx would not start again.
    if [ "$answer" = unknown ] || includes "$file"; then
      echo "$at/$file stays, though it was not there before this deploy: nginx includes it, or may" >&2
    else
      rm -f "${at:?}/${file:?}"
    fi
  done
  if [ "$answer" = unknown ]; then
    echo "nginx cannot say what it includes, and was not reloaded: look at $log" >&2
    return 1
  fi
  if [ "$changed" = 1 ] && [ "$answer" = both ]; then
    if ! reload_nginx; then
      echo "nginx does not reload with the previous files: look at $log" >&2
      return 1
    fi
    echo "the front door passes on the names of the previous deploy"
  fi
}

case "${1:-}" in
  in) put_in "$2" ;;
  back) put_back ;;
  *) echo "usage: front-door.sh in <folder> | back" >&2; exit 2 ;;
esac
