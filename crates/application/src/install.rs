//! The script that installs Weft on a connected server (decisions 0016 and 0060), as text, so what it does is
//! tested and the same for every server. It runs as root, on Ubuntu or Debian, and it is fed on standard input:
//! the agent's token is inside it, never on a command line where `ps` would show it. Its body is one function,
//! called with standard input closed, so bash has read all of it before any of it runs, and nothing it runs
//! (apt, dpkg) can swallow the rest of it. It checks the release against Weft's signature and its `SHA256SUMS`
//! (`install_release.rs`), gives the router 80
//! and 443 or the next free ports when another program holds them (kept for every later install), and restarts
//! both services, so a reinstall puts a new release to work at once. The release is unpacked in
//! `/var/lib/weft/releases/<version>/` and both services start `current` there, which the agent moves to the releases
//! the control plane names, with a script before each of its starts that sends a release which will not start back
//! (decision 0069, `agent_trial.rs`), and the unit that puts the team's edge address on the server as root while it
//! is one of the edge's servers (decision 0086, `edge_addresses.rs`). It leaves `weft-uninstall` behind, which takes
//! it all off again (`uninstall.rs`).

use weft_domain::{FIREWALL_TABLE, ServerId, firewall_rules};

use crate::agent_trial::AGENT_TRIAL;
use crate::edge_addresses::EDGE_ADDRESSES;
use crate::uninstall::UNINSTALL;

/// What a server's install needs to know.
#[derive(Clone, Copy)]
pub struct InstallSettings<'a> {
    pub server: &'a ServerId,
    /// Where the agent calls: the control plane's public address.
    pub control_plane: &'a str,
    pub agent_token: &'a str,
    /// Where releases are downloaded from: `<releases>/v<version>/weft-<version>-<target>.tar.gz`, beside the
    /// release's `SHA256SUMS`.
    pub releases: &'a str,
    pub version: &'a str,
    /// Weft's public key, raw Ed25519 in hexadecimal, as the control plane was built with it, which the release's
    /// `SHA256SUMS` must be signed with (decision 0189); none for a control plane built without it.
    pub release_key: Option<&'a str>,
    /// Weft made the server in the team's cloud, and locks it down (decision 0108); a server a person connected is
    /// theirs, and is not.
    pub locked_down: bool,
}

/// Everything but the agent's token, which a `{:?}` in a log or an error must never print.
impl std::fmt::Debug for InstallSettings<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallSettings")
            .field("server", &self.server)
            .field("control_plane", &self.control_plane)
            .field("releases", &self.releases)
            .field("version", &self.version)
            .field("release_key", &self.release_key)
            .field("locked_down", &self.locked_down)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0} has characters the install script cannot carry: letters, digits and :/._-~+ only")]
pub struct UnsafeSetting(&'static str);

/// Whether `value` can sit in the script as it is: no spaces, quotes, newlines or shell syntax.
fn plain(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || ":/._-~+".contains(c))
}

const SCRIPT: &str = r#"#!/bin/bash
# Installs Weft's agent and router on this server (decisions 0016 and 0060). Runs as root, on Ubuntu or Debian.
set -euo pipefail
install_weft() {
# ports: begin
# Which program listens on TCP port $1: nothing when it is free.
port_holder() {
  local line name
  line="$(ss -Htlnp "sport = :$1" 2>/dev/null | head -n 1)"
  [ -n "$line" ] || return 0
  name="$(printf '%s\n' "$line" | sed -n 's/.*users:(("\([^"]*\)".*/\1/p')"
  echo "${name:-another program}"
}
# The port the router takes for $1: $1 when it is free, else the first free one from $2, saying why.
router_port() {
  local holder port="$2"
  holder="$(port_holder "$1")"
  if [ -z "$holder" ]; then echo "$1"; return; fi
  while [ -n "$(port_holder "$port")" ]; do port=$((port + 1)); done
  echo "port $1 is held by $holder, so Weft's router takes $port instead" >&2
  echo "$port"
}
# ports: end
{apt}{fetch_release}case "$(uname -m)" in
  x86_64|amd64) target=x86_64-unknown-linux-musl ;;
  aarch64|arm64) target=aarch64-unknown-linux-musl ;;
  *) echo "Weft runs on x86-64 and arm64 servers, not $(uname -m)" >&2; exit 1 ;;
esac
if [ "$(id -u)" -ne 0 ]; then echo "run this as root, or with sudo" >&2; exit 1; fi
command -v systemctl >/dev/null || { echo "Weft runs as systemd services, and systemd is not here" >&2; exit 1; }
# needrestart, which Ubuntu runs after every apt run, would read every process on the server and restart the services
# whose libraries changed: the server's own services are not Weft's to restart, and on a slow machine the reading takes
# minutes. The libraries are in place all the same, for each service's next start.
export DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1
archive_indexes
{criu}# CRIU: the runtime service snapshots a frozen app with it, which wakes where it was (decision 0132): from this
# system's archive, or on Ubuntu 24.04, whose archive has none, from CRIU's own PPA (decision 0168); with neither, a
# frozen app is stopped, and started afresh when woken. In the same run as the rest, so dpkg's triggers run once.
criu="$(criu_package /etc/apt "$(. /etc/os-release 2>/dev/null; echo "${ID:-}:${VERSION_CODENAME:-}")")"
# runc: each app, and each build command, runs in a container of its own (decisions 0047 and 0062). nftables: the
# apps' ports are closed to everything but this server (decision 0076). buildah, passt and uidmap: an app with a
# Dockerfile is built into an image here, and runs in a network of its own (decision 0077). openssl: the release is
# checked against Weft's signature (decision 0189).
# libatomic1: builds and apps see this server's own libraries, and Node 25 and later from nodejs.org (26 among them)
# link libatomic.so.1, which a stock Ubuntu 24.04 or Debian server does not have: without it every Node command on
# such a Node stops with "libatomic.so.1: cannot open shared object file".
archive_packages ca-certificates curl git iproute2 nftables runc buildah passt uidmap openssl libatomic1 $criu
# pasta: begin
# pasta makes each app's and each build's network (decision 0166) in a user namespace of the app's user. Where AppArmor
# lets only a program its profile allows make one ($1, the kernel's switch, is 1), and no profile in $2 is pasta's
# (Ubuntu 24.04's passt has none; 26.04's has), pasta is given the profile Ubuntu gives runc, loaded with $3.
pasta_may_make_namespaces() {
  [ "$(cat "$1" 2>/dev/null)" = 1 ] || return 0
  if grep -lqsE '^[[:space:]]*profile[[:space:]]+[^[:space:]]+[[:space:]]+/usr/bin/pasta' "$2"/*; then return 0; fi
  cat > "$2/usr.bin.pasta" <<'WEFT_PASTA'
# Weft's (decision 0166): pasta may make a user namespace, as Ubuntu's own profile lets runc.
abi <abi/4.0>,
include <tunables/global>

profile pasta /usr/bin/pasta{,.avx2} flags=(unconfined) {
  userns,
}
WEFT_PASTA
  "$3" -r "$2/usr.bin.pasta"
}
# pasta: end
pasta_may_make_namespaces /proc/sys/kernel/apparmor_restrict_unprivileged_userns /etc/apparmor.d apparmor_parser
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
release="{releases}/v{version}"
archive="weft-{version}-$target.tar.gz"
fetch_release "$release" "$archive" "$tmp" "{release_key}"
tar -xzf "$tmp/$archive" -C "$tmp"
id weft >/dev/null 2>&1 || useradd --system --home-dir /var/lib/weft --shell /usr/sbin/nologin weft
install -d -o weft -g weft -m 0750 /var/lib/weft
# subids: begin
# Subordinate ids for the weft user, who builds images without root (decision 0077), so a Dockerfile's `RUN chown`
# works: 65536 of them in $1 (/etc/subuid or /etc/subgid), after every range given before, once. userdel takes them.
subordinate_ids() {
  local start=""
  grep -q '^weft:' "$1" 2>/dev/null && return 0
  [ -f "$1" ] && start="$(awk -F: 'NF == 3 && $2 + $3 > end { end = $2 + $3 } END { printf "%.0f\n", end }' "$1")"
  [ "${start:-0}" -ge 100000 ] || start=100000
  echo "weft:$start:65536" >> "$1"
}
# subids: end
subordinate_ids /etc/subuid
subordinate_ids /etc/subgid
# Unqualified Dockerfile image names resolve against Docker Hub without a TTY prompt.
install -d -m 0755 /etc/containers/registries.conf.d
printf 'unqualified-search-registries = ["docker.io"]\n' > /etc/containers/registries.conf.d/99-weft-dockerhub.conf
# An agent that updates itself may be taking a release into the same folder: it stops while this one is laid out
# (finishing what it holds, its apps serving on), and starts again from it.
systemctl stop weft-agent 2>/dev/null || true
releases=/var/lib/weft/releases
weft_user=weft
weft_group=weft
# releases: begin
# The release beside those before it (decision 0069): systemd starts `current`, which the agent moves to the releases
# the control plane names, keeping `previous` to go back to. Both are the weft user's, who runs the agent.
install -d -o "$weft_user" -g "$weft_group" -m 0755 "$releases"
rm -rf "$releases/.{version}.partial"
install -d -o "$weft_user" -g "$weft_group" -m 0755 "$releases/.{version}.partial"
install -o "$weft_user" -g "$weft_group" -m 0755 "$tmp/weft-agent" "$tmp/weft-router" "$releases/.{version}.partial/"
was="$(readlink "$releases/current" || true)"
rm -rf "$releases/{version}"
mv "$releases/.{version}.partial" "$releases/{version}"
if [ -n "$was" ] && [ "$was" != "{version}" ]; then
  ln -sfn "$was" "$releases/.previous.new"
  mv -Tf "$releases/.previous.new" "$releases/previous"
fi
ln -sfn "{version}" "$releases/.current.new"
mv -Tf "$releases/.current.new" "$releases/current"
# Installed by hand, it is on no trial, and what an earlier release went back from is behind it.
rm -f "$releases/trial" "$releases/went-back"
# releases: end
systemctl start weft-agent 2>/dev/null || true
# Installs before decision 0069 started these, which the agent could not move.
rm -f /usr/local/bin/weft-agent /usr/local/bin/weft-router
# Run before every start of the agent: a release that will not start goes back by itself (decision 0069).
install -d -m 0755 /usr/local/lib/weft
cat > /usr/local/lib/weft/agent-trial <<'WEFT_TRIAL'
{agent_trial}WEFT_TRIAL
chmod 0755 /usr/local/lib/weft/agent-trial
install -d -o root -g weft -m 0750 /etc/weft
# The router's ports: those an earlier install chose, else 80 and 443, or the next free ones.
http_port=""
https_port=""
if [ -f /etc/weft/router.env ]; then
  http_port="$(sed -n 's/^WEFT_ROUTER_LISTEN=.*:\([0-9][0-9]*\)$/\1/p' /etc/weft/router.env)"
  https_port="$(sed -n 's/^WEFT_ROUTER_TLS_LISTEN=.*:\([0-9][0-9]*\)$/\1/p' /etc/weft/router.env)"
fi
[ -n "$http_port" ] || http_port="$(router_port 80 8080)"
[ -n "$https_port" ] || https_port="$(router_port 443 8443)"
umask 077
cat > /etc/weft/agent.env <<'WEFT_SETTINGS'
WEFT_CONTROL_PLANE={control_plane}
WEFT_SERVER_ID={server}
WEFT_AGENT_TOKEN={agent_token}
WEFT_DATA_DIR=/var/lib/weft
WEFT_RUNTIME_SOCKET=/run/weft-runtime/socket
WEFT_SETTINGS
echo "WEFT_ROUTER_URL=http://127.0.0.1:$http_port" >> /etc/weft/agent.env
chown root:weft /etc/weft/agent.env
chmod 0640 /etc/weft/agent.env
# The key an agent kept through a change of the control plane's secret key gives way to this one (decision 0176), and
# the agent makes a new call key, which this install's key binds (decision 0181).
rm -f /var/lib/weft/server-key /var/lib/weft/call-key
umask 022
cat > /etc/weft/router.env <<WEFT_PORTS
WEFT_DATA_DIR=/var/lib/weft
WEFT_ROUTER_LISTEN=0.0.0.0:$http_port
WEFT_ROUTER_TLS_LISTEN=0.0.0.0:$https_port
WEFT_PORTS
# Apps share this server's network, and most listen on every address it has: the ports Weft gives them are closed
# to everything but the server itself, so nothing reaches an app around the router (decision 0076). Loaded before
# the agent starts any app, at every boot, and again now as one change, so the ports are never open meanwhile.
cat > /etc/weft/firewall.nft <<'WEFT_FIREWALL'
{firewall}WEFT_FIREWALL
{lockdown}cat > /etc/systemd/system/weft-firewall.service <<'WEFT_UNIT'
[Unit]
Description=Weft firewall: this server's apps are reached through its router alone
Before=network-pre.target
Wants=network-pre.target
After=nftables.service
DefaultDependencies=no

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/sbin/nft -f /etc/weft/firewall.nft

[Install]
WantedBy=multi-user.target
WEFT_UNIT
cat > /etc/systemd/system/weft-agent.service <<'WEFT_UNIT'
[Unit]
Description=Weft agent: builds and runs this server's apps
After=network-online.target weft-firewall.service weft-runtime.service
Wants=network-online.target weft-runtime.service
# No app starts on a server whose apps' ports are open.
Requires=weft-firewall.service
# Never given up on: a release that will not start goes back by itself before the next start.
StartLimitIntervalSec=0

[Service]
User=weft
EnvironmentFile=/etc/weft/agent.env
ExecStartPre=/usr/local/lib/weft/agent-trial
ExecStart=/var/lib/weft/releases/current/weft-agent
# Stopping or restarting the agent signals the agent alone: the apps it runs keep serving, and the next agent
# takes them over (decision 0034). systemd's default would kill every process the agent started.
KillMode=process
# Its cgroup is its own, though it is not root (decision 0078): systemd starts it in a subgroup of it, agent, and
# its containers' cgroups are made beside that one, each held to its app's limits.
Delegate=cpu memory pids
DelegateSubgroup=agent
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
WEFT_UNIT
{runtime}cat > /etc/systemd/system/weft-router.service <<'WEFT_UNIT'
[Unit]
Description=Weft router: serves this server's apps
After=network-online.target
Wants=network-online.target

[Service]
User=weft
EnvironmentFile=/etc/weft/router.env
AmbientCapabilities=CAP_NET_BIND_SERVICE
ExecStart=/var/lib/weft/releases/current/weft-router
Restart=always
RestartSec=2
# The router moves to each new release by handing its sockets to the next one, which tells systemd it is the main
# process now (decision 0115).
NotifyAccess=all

[Install]
WantedBy=multi-user.target
WEFT_UNIT
# The team's edge address, on this server while it is one of the edge's two (decision 0086): the agent is not root, so
# it lists the address in its data folder, and this unit, which watches that folder, puts it on the server as root.
cat > /usr/local/lib/weft/edge-addresses <<'WEFT_EDGE'
{edge_addresses}WEFT_EDGE
chmod 0755 /usr/local/lib/weft/edge-addresses
cat > /etc/systemd/system/weft-edge.service <<'WEFT_UNIT'
[Unit]
Description=Weft edge: the address this server holds for its team's edge
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/local/lib/weft/edge-addresses /var/lib/weft/edge/addresses

[Install]
WantedBy=multi-user.target
WEFT_UNIT
cat > /etc/systemd/system/weft-edge.path <<'WEFT_UNIT'
[Unit]
Description=Weft edge: starts weft-edge.service when the agent changes the addresses it lists

[Path]
PathChanged=/var/lib/weft/edge
Unit=weft-edge.service

[Install]
WantedBy=multi-user.target
WEFT_UNIT
# What takes Weft off this server again, by hand or when it is removed (decision 0063).
cat > /usr/local/bin/weft-uninstall <<'WEFT_UNINSTALL'
{uninstall}WEFT_UNINSTALL
chmod 0755 /usr/local/bin/weft-uninstall
# Whether the router serving may hand itself over, as systemd loaded its unit (install_router.rs).
router_follows="$(systemctl show -p NotifyAccess --value weft-router 2>/dev/null || true)"
systemctl daemon-reload
systemctl enable weft-firewall weft-runtime weft-agent weft-router weft-edge.path weft-edge.service >/dev/null 2>&1
# A new release takes over at once: the agent's apps keep serving through its restart (KillMode=process).
systemctl restart weft-firewall weft-runtime weft-agent weft-edge.path
{router}systemctl start weft-edge.service || echo "this server cannot hold an edge address: journalctl -u weft-edge says why" >&2
echo "Weft is installed: this server's agent calls {control_plane} as {server}"
if [ "$http_port" != 80 ] || [ "$https_port" != 443 ]; then
  echo "Weft's router listens on $http_port for HTTP and $https_port for HTTPS: send the names Weft serves there"
  echo "from whatever holds ports 80 and 443 (/.well-known/acme-challenge/ too, which HTTPS certificates need),"
  echo "or free 80 and 443, remove /etc/weft/router.env and run this again."
fi
}
install_weft </dev/null
"#;

/// The install script for one server, or which setting it could not carry safely.
pub fn install_script(settings: &InstallSettings<'_>) -> Result<String, UnsafeSetting> {
    for (name, value) in [
        ("the control plane's address", settings.control_plane),
        ("WEFT_AGENT_TOKEN", settings.agent_token),
        ("the releases address", settings.releases),
        ("the release version", settings.version),
    ] {
        if !plain(value) {
            return Err(UnsafeSetting(name));
        }
    }
    let release_key = match settings.release_key {
        None => String::new(),
        Some(key) if key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()) => {
            key.to_ascii_lowercase()
        }
        Some(_) => return Err(UnsafeSetting("Weft's release key (32 bytes in hexadecimal)")),
    };
    // First, so the release it names is this one.
    Ok(SCRIPT
        .replace("{runtime}", crate::install_runtime::RUNTIME)
        .replace("{releases}", settings.releases.trim_end_matches('/'))
        .replace("{version}", settings.version)
        .replace("{control_plane}", settings.control_plane.trim_end_matches('/'))
        .replace("{server}", settings.server.as_str())
        .replace("{agent_token}", settings.agent_token)
        .replace("{release_key}", &release_key)
        .replace("{firewall}", &firewall_rules(FIREWALL_TABLE))
        // Last, so nothing in them is taken for a setting.
        .replace("{lockdown}", &crate::lockdown::section(settings.locked_down))
        .replace("{agent_trial}", AGENT_TRIAL)
        .replace("{edge_addresses}", EDGE_ADDRESSES)
        .replace("{apt}", crate::install_apt::APT)
        .replace("{fetch_release}", crate::install_release::FETCH_RELEASE)
        .replace("{criu}", crate::install_criu::CRIU)
        .replace("{router}", crate::install_router::ROUTER)
        .replace("{uninstall}", UNINSTALL))
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "install_uninstall_tests.rs"]
mod uninstall_tests;

#[cfg(test)]
#[path = "install_lockdown_tests.rs"]
mod lockdown_tests;

#[cfg(test)]
#[path = "install_runtime_tests.rs"]
mod runtime_tests;

#[cfg(test)]
#[path = "install_apt_tests.rs"]
mod apt_tests;

#[cfg(test)]
#[path = "install_pasta_tests.rs"]
mod pasta_tests;
