//! How a server's install lays a release out for the agent to move (decision 0069). Its folder is the weft user's, who
//! runs the agent and every app beside it, so what stands there is not root's to trust and root does nothing in it.

/// Run with `$releases`, the folder, and `$tmp`, root's own, where the checked release is unpacked.
pub(crate) const RELEASES: &str = r#"# releases: begin
# The release beside those before it (decision 0069): systemd starts `current`, which the agent moves to the releases
# the control plane names, keeping `previous` to go back to. All of it is the weft user's, and what stands there is
# whatever that user last put there, a link out of it too, so that user lays the release out and root never acts in it.
# Root hands over the two programs already open, and nothing of its own environment or terminal.
as_weft() { env -i PATH="$PATH" setsid -w runuser -u weft -- bash -s -- "$@"; }
as_weft "$releases" 3<"$tmp/weft-agent" 4<"$tmp/weft-router" <<'WEFT_RELEASES'
set -euo pipefail
umask 022
releases="$1"
partial="$releases/.{version}.partial"
mkdir -p "$releases"
rm -rf "$partial"
mkdir "$partial"
cat <&3 > "$partial/weft-agent"
cat <&4 > "$partial/weft-router"
chmod 0755 "$partial/weft-agent" "$partial/weft-router"
was="$(readlink "$releases/current" || true)"
# The agent may have taken this release already, told of it while this install fetched its packages, and the router
# moved to it: whole and the same, it stays, as a router whose program is replaced is one that never moves to it.
whole() {
  [ ! -L "$releases/{version}" ] && [ ! -L "$releases/{version}/$1" ] && [ -f "$releases/{version}/$1" ] &&
    [ -x "$releases/{version}/$1" ] && cmp -s "$partial/$1" "$releases/{version}/$1"
}
if whole weft-agent && whole weft-router; then
  rm -rf "$partial"
else
  rm -rf "$releases/{version}"
  mv "$partial" "$releases/{version}"
fi
if [ -n "$was" ] && [ "$was" != "{version}" ]; then
  ln -sfn -- "$was" "$releases/.previous.new"
  mv -Tf "$releases/.previous.new" "$releases/previous"
fi
ln -sfn "{version}" "$releases/.current.new"
mv -Tf "$releases/.current.new" "$releases/current"
# Installed by hand, it is on no trial, and what an earlier release went back from is behind it.
rm -f "$releases/trial" "$releases/went-back"
WEFT_RELEASES
# releases: end
"#;
