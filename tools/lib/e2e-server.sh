# Shared by tools/e2e/up.sh, server.sh, router.sh and edge.sh: what a server of the test stack is started with.
#
# Usage (after ROOT and E are set):
#   # shellcheck source=tools/lib/e2e-stop.sh
#   . "$ROOT/tools/lib/e2e-stop.sh"
#   # shellcheck source=tools/lib/e2e-server.sh
#   . "$ROOT/tools/lib/e2e-server.sh"

# weft_e2e_given <user data> <variable>: what a server's first boot gives its agent for it.
weft_e2e_given() { sed -n "s/^$2=//p" "$1" | head -1; }

# weft_e2e_put_edge_tool <user data>: puts the program there that edge mode asks a server for, as the install script in the
# user data would, unless one is there. down.sh takes it away again. Fails when there is none and none can be put there.
weft_e2e_put_edge_tool() {
  local tool=$WEFT_E2E_EDGE_TOOL
  [ ! -e "$tool" ] || return 0
  sed -n "/^cat > ${tool//\//\\/} <<'WEFT_EDGE'/,/^WEFT_EDGE/p" "$1" | sed '1d;$d' >"$E/edge-addresses"
  [ -s "$E/edge-addresses" ] && mkdir -p "${tool%/*}" 2>/dev/null &&
    install -m 0755 "$E/edge-addresses" "$tool" 2>/dev/null && return
  rm -f "$E/edge-addresses"
  return 1
}

# weft_e2e_open_tun: before an agent that may run containers, or tests that do (open-tun.sh). pasta, which makes each app
# its network, gives root up before it opens this device. udev has it open to every user on a server; a cloud sandbox may
# hold it for root alone, and there the agent would run every app as a plain process. Never fails: an agent whose device
# stays closed says so itself.
weft_e2e_open_tun() {
  local tun=/dev/net/tun why
  [ -e "$tun" ] && [ -z "$(find -L "$tun" -prune -perm -0666)" ] || return 0
  if why=$(chmod 0666 "$tun" 2>&1); then
    echo "$tun is now open to every user, as it is on a server: apps in containers get their network through it"
  else
    echo "$tun is not open to every user, and could not be opened ($why), so apps may not run in containers: sudo chmod 0666 $tun"
  fi
}

# weft_e2e_https <address:port>: has a router started after this serve HTTPS there too, with WEFT_E2E_HTTPS=1. Its ACME
# directory leads nowhere, or, with WEFT_E2E_ACME=1, to the ACME stand-in (tools/e2e/router.sh says more).
weft_e2e_https() {
  if [ "${WEFT_E2E_HTTPS:-0}" = 1 ]; then
    export WEFT_ROUTER_TLS_LISTEN=$1 WEFT_ROUTER_SCHEME=http WEFT_ACME_DIRECTORY=http://127.0.0.1:9/directory
  fi
  if [ "${WEFT_E2E_ACME:-0}" = 1 ]; then
    export WEFT_ROUTER_TLS_LISTEN=$1 WEFT_ROUTER_SCHEME=http \
      WEFT_ACME_DIRECTORY=https://localhost:14000/directory WEFT_ACME_ROOT=$E/ca/ca.pem
  fi
}
