#!/bin/bash
# Run on weft-sh by .github/workflows/deploy.yml: installs a built control plane, its dashboard and the marketing
# site, each swapped into place atomically, restarts the control plane, and puts the previous ones back if it does
# not come up healthy. Usage: install.sh <dir with deploy.tgz and deploy.tgz.sha256> <commit>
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

stamp=$(date -u +%Y%m%dT%H%M%SZ)
keep="/var/lib/weft-deploy/previous"
rm -rf "$keep" && mkdir -p "$keep"

bin=/usr/local/bin/weft-control-plane
dash=/usr/local/share/weft/dashboard
site=/var/www/weft-site

cp -a "$bin" "$keep/weft-control-plane"
cp -a "$dash" "$keep/dashboard"
cp -a "$site" "$keep/site"

# A binary is replaced by renaming a new file over it, never written in place (which a running program refuses).
install -m 0755 -o root -g root "$new/weft-control-plane" "$bin.new"
mv -f "$bin.new" "$bin"

# A folder is swapped by renaming: the new one in beside it, the old one aside, the new one into its place.
swap_dir() { # new old
  local src=$1 dst=$2
  rm -rf "$dst.next" "$dst.old"
  cp -a "$src" "$dst.next"
  chown -R root:root "$dst.next"
  chmod -R u=rwX,go=rX "$dst.next"
  mv "$dst" "$dst.old"
  mv "$dst.next" "$dst"
  rm -rf "$dst.old"
}
swap_dir "$new/dashboard" "$dash"
swap_dir "$new/site" "$site"

healthy() {
  for _ in $(seq 1 30); do
    if [ "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4700/healthz)" = 200 ]; then return 0; fi
    sleep 1
  done
  return 1
}

systemctl restart weft-control-plane
if healthy && systemctl is-active --quiet weft-control-plane; then
  printf '%s %s\n' "$stamp" "$commit" > /var/lib/weft-deploy/deployed
  echo "deployed $commit"
  rm -rf "$dir"
  exit 0
fi

echo "the control plane did not come up healthy after deploying $commit; putting the previous deploy back" >&2
journalctl -u weft-control-plane --since "-2 min" --no-pager | tail -40 >&2 || true
install -m 0755 -o root -g root "$keep/weft-control-plane" "$bin.new"
mv -f "$bin.new" "$bin"
swap_dir "$keep/dashboard" "$dash"
swap_dir "$keep/site" "$site"
systemctl restart weft-control-plane
healthy || echo "the previous deploy is not healthy either" >&2
exit 1
