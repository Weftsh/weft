//! How a server's install lays a release out for the agent to move (decision 0069). Its folder is the weft user's, who
//! runs the agent and every app beside it, so what stands there is not root's to trust and root does nothing in it.

/// Run with `$releases`, the folder, and `$tmp`, root's own, where the checked release is unpacked. From here to the
/// install's end its agent is started again however that end comes, and `$tmp` goes with it.
pub(crate) const RELEASES: &str = r#"# releases: begin
# However this install ends (a full disk, a folder in the way, the connection it came over cut), a server whose agent
# ran before it goes on running one: stopped below and left so, nothing would be deployed there, woken or moved until
# somebody looked.
agent_was="$(systemctl is-active weft-agent 2>/dev/null || true)"
agent_back() {
  rm -rf "$tmp" /etc/weft/agent.env.new "${writing:-$tmp}" || true
  case "$agent_was" in active|activating|deactivating|reloading) systemctl start weft-agent 2>/dev/null || true ;; esac
}
trap agent_back EXIT
# An agent that updates itself may be taking a release into the same folder: it stops while this one is laid out
# (finishing what it holds, its apps serving on), and starts again from it.
systemctl stop weft-agent 2>/dev/null || true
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
trap 'rm -rf "$partial"' EXIT
mkdir -p "$releases"
rm -rf "$partial"
mkdir "$partial"
cat <&3 > "$partial/weft-agent"
cat <&4 > "$partial/weft-router"
chmod 0755 "$partial/weft-agent" "$partial/weft-router"
was="$(readlink "$releases/current" || true)"
# One already here may be `current`: its programs are replaced one by one, each whole, so there is an agent to start
# whatever comes between.
mkdir -p "$releases/{version}"
mv -f "$partial/weft-agent" "$partial/weft-router" "$releases/{version}/"
if [ -n "$was" ] && [ "$was" != "{version}" ]; then
  ln -sfn -- "$was" "$releases/.previous.new"
  mv -Tf "$releases/.previous.new" "$releases/previous"
fi
ln -sfn "{version}" "$releases/.current.new"
mv -Tf "$releases/.current.new" "$releases/current"
# Installed by hand, it is on no trial, and what an earlier release went back from is behind it.
rm -f "$releases/trial" "$releases/went-back"
WEFT_RELEASES
systemctl start weft-agent 2>/dev/null || true
# releases: end
"#;
