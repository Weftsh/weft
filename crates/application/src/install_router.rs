//! What an install does with a router already serving (decision 0175). Running the install again is how a server
//! is put on another release by hand: by `self-host.sh` for its own server, upgrading or going back, and by `weft
//! servers install` for a server that cannot update itself. The router there follows `current` by itself and hands its
//! sockets to the new release's router, which tells systemd it is the service's main process now (decision 0115), so
//! nobody is refused. Restarting it would refuse every visitor until the new one listens. It is restarted only when it
//! is not running (a first install), its unit as systemd loaded it does not let it hand over (installed before
//! `NotifyAccess=all`), or it has not moved within a minute (a release before 0115, which never looks).

/// Run after the other services are restarted, with `releases` the releases folder, `current` already moved, and
/// `router_follows` the router unit's `NotifyAccess` as systemd had it loaded before this install.
pub(crate) const ROUTER: &str = r#"# router: begin
# Whether the router systemd runs is release $1's.
router_on() {
  local pid
  pid="$(systemctl show -p MainPID --value weft-router 2>/dev/null || true)"
  [ -n "$pid" ] && [ "$pid" != 0 ] && [ "$(readlink "/proc/$pid/exe" 2>/dev/null || true)" = "$releases/$1/weft-router" ]
}
# Whether the router serving now moves to release $1 by itself, handing over its sockets (decision 0115).
router_moves() {
  local _
  systemctl is-active --quiet weft-router && [ "$router_follows" = all ] || return 1
  for _ in $(seq 60); do
    if router_on "$1"; then return 0; fi
    sleep 1
  done
  echo "the router did not move to $1 by itself within a minute, so it is restarted" >&2
  return 1
}
router_moves "$(readlink "$releases/current")" || systemctl restart weft-router
# router: end
"#;

#[cfg(test)]
#[path = "install_router_tests.rs"]
mod tests;
