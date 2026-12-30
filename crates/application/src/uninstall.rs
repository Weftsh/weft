//! The script that takes Weft off a server (decision 0063), which every install leaves at
//! `/usr/local/bin/weft-uninstall`, and the runtime service of every release after it: Weft runs it over SSH when the server is removed, and a person runs it as root
//! when Weft could not. It stops the agent, its runtime service and the router for good, then every process of the
//! `weft` user, which is every app and build they ran (an app's container maps its root to `weft`, and apps outlive
//! their agent by design, decision 0034), and removes what they kept, the settings with the server's key, the
//! services, the rules that closed the apps' ports (decision 0076), root's choice for the SSH guard
//! (`weft_domain::ssh::guard`) and its firewall table, the runtime service's containers and the builds it
//! mounted for them (decision 0132), the team's edge address it held (decision 0086), the AppArmor profile it gave
//! pasta while it is still Weft's own (decision 0166), CRIU's PPA where it added it (decision 0168), where buildah looks
//! for images, the open-file limits the runtime service added to the units (decision 0204), the binaries, the command
//! that turns SSH passwords off (decision 2034; its setting stays, and is named), the one for the SSH guard, the user
//! and itself. The team's marketplace services go with the containers and their data with the agent's folder, and it says
//! how many there were (decision 2051). Nothing else: one-command self-host keeps the control plane's own settings in `/etc/weft`
//! (decision 0060), so that folder goes only when nothing else is left in it.
//!
//! When a control plane is co-located (`/etc/weft/control-plane.env` or `weft-control-plane.service`), the `weft`
//! user/group and `/etc/weft` as `root:weft` `0750` stay: the control plane reads secrets there (decision 0205). Whose
//! those are is left as it was: the agent and every app run as `weft`, so none of them is given to its group.

/// Where a server has [`UNINSTALL`].
pub const UNINSTALL_FILE: &str = "/usr/local/bin/weft-uninstall";

pub const UNINSTALL: &str = r#"#!/bin/sh
# Takes Weft off this server (decision 0063): its agent and router, every app and build they ran, and all they
# kept. Weft runs it over SSH when the server is removed; run it as root to do the same by hand.
# WEFT_UNINSTALL_ROOT, when set, prefixes every path Weft owns (tests only).
set -u
root=${WEFT_UNINSTALL_ROOT:-}
if [ "$(id -u)" -ne 0 ]; then echo "run this as root, or with sudo" >&2; exit 1; fi
if command -v systemctl >/dev/null 2>&1; then
  systemctl disable --now weft-agent weft-runtime weft-router weft-firewall weft-edge.path weft-edge.service >/dev/null 2>&1 || true
fi
# The team's edge address, if the server held it (decision 0086): with no list, every address of Weft's comes off.
if [ -x "$root/usr/local/lib/weft/edge-addresses" ]; then "$root/usr/local/lib/weft/edge-addresses" /nonexistent || true; fi
# The apps outlive their agent (decision 0034): every one ran as weft, so none is left once weft runs nothing.
if id weft >/dev/null 2>&1; then
  pkill -KILL -u weft 2>/dev/null || true
  for _ in 1 2 3 4 5 6 7 8 9 10; do pgrep -u weft >/dev/null 2>&1 || break; sleep 0.5; done
fi
# The containers the runtime service made for those apps (decision 0132), with their cgroups, then the builds it
# mounted for them, before its folder goes.
if command -v runc >/dev/null 2>&1; then
  for id in $(runc --root "$root/var/lib/weft-runtime/containers/state" list -q 2>/dev/null); do
    runc --root "$root/var/lib/weft-runtime/containers/state" delete --force "$id" >/dev/null 2>&1 || true
  done
fi
for pin in $(awk '$5 ~ "^/var/lib/weft-runtime/" { print $5 }' /proc/self/mountinfo 2>/dev/null); do
  umount -l "$pin" 2>/dev/null || true
done
# The apps' ports were closed for the apps alone (decision 0076): with none left, the rules go too. So does the
# lockdown of a server Weft made (decision 0108), whose unit goes below; its SSH and update settings stay. And the
# table that shuts addresses out of SSH, which the runtime service, stopped above, kept there.
if command -v nft >/dev/null 2>&1; then
  nft delete table inet weft 2>/dev/null || true
  nft delete table inet weft_lockdown 2>/dev/null || true
  nft delete table inet weft_ssh_guard 2>/dev/null || true
fi
# The profile the install gave pasta where AppArmor wanted one (decision 0166), while it is still Weft's own.
if grep -qs "^# Weft's (decision 0166)" "$root/etc/apparmor.d/usr.bin.pasta"; then
  apparmor_parser -R "$root/etc/apparmor.d/usr.bin.pasta" >/dev/null 2>&1 || true
  rm -f "$root/etc/apparmor.d/usr.bin.pasta"
fi
# CRIU's PPA, where the install added it on Ubuntu 24.04 (decision 0168); CRIU itself stays, as every package does.
rm -f "$root/etc/apt/keyrings/weft-criu.asc" "$root/etc/apt/sources.list.d/weft-criu.sources" \
  "$root/etc/apt/preferences.d/weft-criu"
# Where buildah looks for an image named without a registry: the server's own podman reads it too.
rm -f "$root/etc/containers/registries.conf.d/99-weft-dockerhub.conf"
# What the runtime service, stopped above, added to the units (decision 0204); a folder that holds a setting of the
# operator's own stays, with it.
for unit in weft-agent weft-runtime weft-router; do
  rm -f "$root/etc/systemd/system/$unit.service.d/99-weft-nofile.conf"
  rmdir "$root/etc/systemd/system/$unit.service.d" 2>/dev/null || true
done
# The team's marketplace services (decision 2051), counted while they are there: their data goes with the rest.
services=0
for service in "$root/var/lib/weft/services"/*/; do [ -d "$service" ] && services=$((services + 1)); done
# Only what the install made: a self-hosted or hosted control plane keeps its own settings in /etc/weft
# (decisions 0060 and 0205). Never remove control-plane.env, token, github-app.pem or the control-plane unit.
rm -rf "$root/var/lib/weft" "$root/var/lib/weft-runtime" "$root/etc/weft/agent.env" "$root/etc/weft/router.env" \
  "$root/etc/weft/firewall.nft" "$root/etc/weft/ssh-guard" \
  "$root/etc/systemd/system/weft-agent.service" "$root/etc/systemd/system/weft-runtime.service" \
  "$root/etc/systemd/system/weft-router.service" \
  "$root/etc/systemd/system/weft-firewall.service" "$root/etc/systemd/system/weft-edge.service" \
  "$root/etc/systemd/system/weft-edge.path" \
  "$root/usr/local/bin/weft-agent" "$root/usr/local/bin/weft-router" "$root/usr/local/lib/weft" \
  "$root/usr/local/bin/weft-ssh-keys-only" "$root/usr/local/bin/weft-ssh-guard"
if command -v systemctl >/dev/null 2>&1; then systemctl daemon-reload >/dev/null 2>&1 || true; fi
# Co-located control plane (decision 0205): keep the weft user/group and the way into /etc/weft (root:weft 0750), so
# WEFT_GITHUB_APP_KEY and the rest stay reachable after the agent and router are gone. The files are left as they are:
# in weft's group, the apps of the next install here could read them.
if [ -f "$root/etc/weft/control-plane.env" ] \
  || [ -f "$root/etc/systemd/system/weft-control-plane.service" ]; then
  if getent group weft >/dev/null 2>&1 && [ -d "$root/etc/weft" ]; then
    chown root:weft "$root/etc/weft" 2>/dev/null || true
    chmod 0750 "$root/etc/weft" 2>/dev/null || true
  fi
  rm -f "$root/usr/local/bin/weft-uninstall"
  echo "Weft's agent and router are off this server; the control plane's /etc/weft was left as it was"
else
  userdel weft 2>/dev/null || true
  rmdir "$root/etc/weft" 2>/dev/null || chgrp root "$root/etc/weft" 2>/dev/null || true
  rm -f "$root/usr/local/bin/weft-uninstall"
  echo "Weft is off this server: its agent, router and apps are stopped, and what they kept is gone"
fi
if [ "$services" -gt 0 ]; then
  echo "Marketplace services taken off with it, and their data: $services. What was backed up is still in your bucket."
fi
# SSH stays as root set it (decision 2034): taking that off would let passwords in again without anybody asking.
if [ -e "$root/etc/ssh/sshd_config.d/00-weft-keys-only.conf" ]; then
  echo "SSH passwords stay off, as root here chose. To take them again: sudo rm /etc/ssh/sshd_config.d/00-weft-keys-only.conf && sudo systemctl reload ssh"
fi
"#;
