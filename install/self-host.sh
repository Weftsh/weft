#!/bin/bash
# Self-hosts Weft on this server in one command (decision 0060): the control plane with Postgres, then this server's
# own agent and router, installed by the control plane's own install script as any server is.
#   curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash
# As root, on Ubuntu 24.04 or Debian 13 or later (decision 0091). Running it again keeps the token, the key, the data and the ports, and
# installs the release asked for. Settings go after sudo (`... | sudo WEFT_DOMAIN=example.com bash`):
#   WEFT_VERSION       the release to install (the one this script came with, unless set)
#   WEFT_DOMAIN        apps at <project>.<domain> and previews at <branch>--<project>.preview.<domain>
#                      (default: <address>.sslip.io, which reaches this server with no DNS to set up)
#   WEFT_PREVIEWS_DOMAIN  previews at <branch>--<project>.<this> instead: a domain of their own keeps their
#                      cookies apart from the apps' and the dashboard's (default: preview.<domain>)
#   WEFT_ADDRESS       this server's public address (default: the one it reaches the internet from); behind NAT say it,
#                      and its agent is told, now and at every later install
#   WEFT_DATABASE_URL  a Postgres database to keep the data in (default: Postgres installed here)
#   WEFT_LISTEN        where the control plane listens (default: every address, on 4700 or the next free port)
#   WEFT_PUBLIC_URL    where browsers and agents reach the control plane (default: http://<address>:<port>)
#   WEFT_RELEASES_URL  where releases are: <url>/v<version>/<file> (a mirror, or a folder as a file:// URL)
#   WEFT_RELEASE_PUBLIC_KEY  the key they are signed with, for builds of your own (Weft's, unless set)
# With `rotate-secret-key` it changes the secret key that seals what the control plane keeps (decision 0176), and
# installs nothing: `curl -fsSL .../self-host.sh | sudo bash -s rotate-secret-key`.
set -euo pipefail

fail() {
  echo "weft self-host: $*" >&2
  exit 1
}

say() {
  echo "==> $*"
}

# Which program listens on TCP `port`: nothing when the port is free.
port_holder() {
  local line name
  line="$(ss -Htlnp "sport = :$1" 2>/dev/null | head -n 1)"
  [ -n "$line" ] || return 0
  name="$(printf '%s\n' "$line" | sed -n 's/.*users:(("\([^"]*\)".*/\1/p')"
  echo "${name:-another program}"
}

# Puts what comes on standard input in the place of $1, with the mode $2 or else 0644: all of it, or else what was there
# stays.
whole() {
  writing="$1.new"
  if cat > "$writing" && chmod "${2:-0644}" "$writing" && mv -Tf "$writing" "$1"; then return 0; fi
  rm -f "$writing"
  echo "could not write $1" >&2
  return 1
}

env_file=/etc/weft/control-plane.env

# A setting this script wrote last time.
kept() {
  if [ -f "$env_file" ]; then sed -n "s/^$1=//p" "$env_file" | tail -n 1; fi
}

# A setting: as given now, else as kept, else `default`.
setting() {
  local given="${!1:-}" was
  if [ -n "$given" ]; then
    echo "$given"
    return
  fi
  was="$(kept "$1")"
  echo "${was:-$2}"
}

random_hex() {
  od -An -N32 -tx1 /dev/urandom | tr -d ' \n'
}

# The key the release must be signed with (decision 0189), raw Ed25519 in hexadecimal: the one the release wrote into this
# script, or WEFT_RELEASE_PUBLIC_KEY for builds of your own. Nothing for a copy from the repository that is given none:
# its release is checked by its sums alone, and it says so. A published script without its key stops here.
release_key() {
  key="${WEFT_RELEASE_PUBLIC_KEY:-@WEFT_RELEASE_PUBLIC_KEY@}"
  case "$key" in
    @*)
      case "$came_with" in @*) return 0 ;; esac
      fail "this script came with Weft $came_with and without Weft's release key, so it can check nothing: nothing was installed"
      ;;
    *[!0-9A-Fa-f]*) key="" ;;
  esac
  [ "${#key}" -eq 64 ] || fail "the release key to check with is not 32 bytes in hexadecimal: nothing was installed"
  printf '%s' "$key"
}

# The release for this server's processor, fetched into $3 and checked before any of it is unpacked (decisions 0069
# and 0189): SHA256SUMS against Weft's signature with the key this script was written with ($4, raw Ed25519 in
# hexadecimal), then the archive against SHA256SUMS. Called on its own, never in a condition, so set -e holds in it.
fetch_release() {
  local release="$1" archive="$2" dir="$3" key="$4" expected actual
  curl -fsSL "$release/$archive" -o "$dir/$archive" || { echo "no $archive in $release" >&2; return 1; }
  curl -fsSL "$release/SHA256SUMS" -o "$dir/SHA256SUMS" || { echo "no SHA256SUMS in $release" >&2; return 1; }
  if [ -n "$key" ]; then
    if ! curl -fsSL "$release/SHA256SUMS.sig" -o "$dir/SHA256SUMS.sig"; then
      echo "$release has no SHA256SUMS.sig to check against Weft's signature: nothing was installed" >&2
      return 1
    fi
    # The key as openssl reads it: DER, Ed25519's fixed prefix and then its 32 bytes.
    printf "$(printf '302a300506032b6570032100%s' "$key" | sed 's/../\\x&/g')" > "$dir/weft-release.der"
    if ! openssl pkeyutl -verify -pubin -keyform DER -inkey "$dir/weft-release.der" -rawin -in "$dir/SHA256SUMS" \
      -sigfile "$dir/SHA256SUMS.sig" >/dev/null 2>&1; then
      echo "$release/SHA256SUMS is not signed with Weft's release key: nothing was installed" >&2
      return 1
    fi
  else
    echo "this script was made without Weft's release key: SHA256SUMS alone checks the release" >&2
  fi
  expected="$(awk -v name="$archive" '$2 == name || $2 == "*" name { print $1 }' "$dir/SHA256SUMS")"
  actual="$(sha256sum "$dir/$archive" | cut -d ' ' -f 1)"
  if [ -z "$expected" ] || [ "$actual" != "$expected" ]; then
    echo "$archive does not match $release/SHA256SUMS: nothing was installed" >&2
    return 1
  fi
}

# Why the system cannot run Weft, one problem a line, each with what to do about it; nothing when it can (decision
# 0091: Ubuntu 24.04 or Debian 13, or later, with systemd 254 or later). The words are the check's before an install
# over SSH. `os_release` names the system; `systemd` is the first line `systemctl --version` says.
system_problem() {
  local os_release="$1" systemd="$2" id version name major minor found
  [ -r "$os_release" ] || os_release=/dev/null
  id="$(sed -n 's/^ID=//p' "$os_release" | tr -d '"' | head -n 1)"
  version="$(sed -n 's/^VERSION_ID=//p' "$os_release" | tr -d '"' | head -n 1)"
  name="$(sed -n 's/^PRETTY_NAME=//p' "$os_release" | tr -d '"' | head -n 1)"
  id="${id:-unknown}"
  name="${name:-$id}"
  major="${version%%.*}"
  minor=0
  case "$version" in *.*) minor="${version#*.}" minor="${minor%%.*}" ;; esac
  case "$major" in '' | *[!0-9]*) major=0 ;; esac
  case "$minor" in '' | *[!0-9]*) minor=0 ;; esac
  major=$((10#$major)) minor=$((10#$minor))
  local needs="Weft needs Ubuntu 24.04 or later, or Debian 13 or later, to hold each app to its own limits and to run"
  needs="$needs apps from a Dockerfile"
  case "$id" in
    ubuntu)
      if [ "$major" -lt 24 ] || { [ "$major" -eq 24 ] && [ "$minor" -lt 4 ]; }; then
        echo "the system is $name: $needs: upgrade it with \`do-release-upgrade\`, or reinstall it with Ubuntu 24.04"
      fi
      ;;
    debian)
      if [ "$major" -lt 13 ]; then
        echo "the system is $name: $needs: upgrade it to Debian 13 (trixie) as Debian's release notes describe, or" \
          "reinstall it with Debian 13"
      fi
      ;;
    *)
      echo "the system is $name: Weft supports Ubuntu 24.04 or later and Debian 13 or later first; reinstall the" \
        "server with one of them"
      ;;
  esac
  found="$(printf '%s\n' "$systemd" | sed -n 's/^systemd \([0-9][0-9]*\).*/\1/p')"
  if [ -n "$found" ] && [ "$found" -lt 254 ]; then
    echo "systemd is $found: Weft needs systemd 254 or later, which holds each app to its own limits without root" \
      "(Ubuntu 24.04 and Debian 13 have it); upgrade the system, or reinstall it with one of them"
  fi
}

check_server() {
  [ "$(id -u)" -eq 0 ] || fail "run this as root: curl -fsSL .../self-host.sh | sudo bash"
  case "$(uname -m)" in
    x86_64 | amd64) target=x86_64-unknown-linux-musl ;;
    aarch64 | arm64) target=aarch64-unknown-linux-musl ;;
    *) fail "Weft runs on x86-64 and arm64 servers, not $(uname -m)" ;;
  esac
  command -v systemctl >/dev/null || fail "Weft runs as systemd services, and systemd is not here"
  command -v apt-get >/dev/null || fail "this script installs with apt, on Ubuntu or Debian"
  local problems problem
  problems="$(system_problem /etc/os-release "$(systemctl --version 2>/dev/null | sed -n 1p || true)")"
  if [ -n "$problems" ]; then
    while IFS= read -r problem; do echo "weft self-host: $problem" >&2; done <<<"$problems"
    exit 1
  fi
  came_with="@WEFT_VERSION@"
  version="${WEFT_VERSION:-$came_with}"
  case "$version" in
    @*) fail "say which release to install: WEFT_VERSION=0.1.0" ;;
    v*) version="${version#v}" ;;
  esac
  signed_with="$(release_key)"
}

# The archive's indexes. A mirror part way through a sync serves some of them a moment apart, and apt-get says so
# ("Mirror sync in progress?"); a little later they agree. Tried five times over two minutes, then the install stops
# with apt's own words.
archive_indexes() {
  local try wait
  for try in 1 2 3 4 5; do
    apt-get update -qq && return 0
    [ "$try" -lt 5 ] || break
    case "$try" in 1) wait=10 ;; 2) wait=20 ;; 3) wait=40 ;; *) wait=60 ;; esac
    echo "the archive's indexes did not all download, so they are fetched again in $wait s" >&2
    sleep "$wait"
  done
  echo "the archive's indexes did not download after $try tries: apt-get says why above" >&2
  return 1
}

# The packages named, once the archive's indexes are in. apt-get waits up to five minutes for another apt or dpkg run
# to let go of the package lock (a fresh server often takes its first updates as Weft's install starts), where on its
# own it stops at once; and a download a mirror part way through a sync refuses is tried again with the indexes
# fetched afresh, three times in all, then the install stops with apt's own words.
archive_packages() {
  local try
  for try in 1 2 3; do
    apt-get install -y -qq -o DPkg::Lock::Timeout=300 "$@" >/dev/null && return 0
    [ "$try" -lt 3 ] || break
    echo "the packages did not all install, so they are tried again in 15 s, the archive's indexes fetched afresh" >&2
    sleep 15
    archive_indexes
  done
  echo "the packages did not install after $try tries: apt-get says why above" >&2
  return 1
}

# Installs the control plane, the weft command and the dashboard from the release at `releases`, checked. Its
# downloads go in `tmp`, removed however the script ends.
install_release() {
  local releases="$1" file
  file="weft-control-plane-$version-$target.tar.gz"
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  say "Downloading Weft $version for $target"
  fetch_release "$releases/v$version" "$file" "$tmp" "$signed_with"
  mkdir "$tmp/release"
  tar -xzf "$tmp/$file" -C "$tmp/release"
  install -m 0755 "$tmp/release/weft-control-plane" "$tmp/release/weft" /usr/local/bin/
  install -d -m 0755 /usr/local/share/weft
  rm -rf /usr/local/share/weft/dashboard.new
  cp -R "$tmp/release/dashboard" /usr/local/share/weft/dashboard.new
  rm -rf /usr/local/share/weft/dashboard
  mv /usr/local/share/weft/dashboard.new /usr/local/share/weft/dashboard
  rm -rf "$tmp"
}

# Postgres from the system's packages, with a database and a role for Weft: its address.
local_database() {
  local port password
  archive_packages postgresql
  systemctl enable --now postgresql >/dev/null 2>&1 || true
  port="$(runuser -u postgres -- psql -tAXc 'SHOW port')"
  password="$(random_hex)"
  # On standard input, so the password is never on a command line.
  runuser -u postgres -- psql -qX -v ON_ERROR_STOP=1 >/dev/null <<SQL
SELECT 'CREATE ROLE weft LOGIN' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'weft')\gexec
ALTER ROLE weft LOGIN PASSWORD '$password';
SELECT 'CREATE DATABASE weft OWNER weft' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'weft')\gexec
SQL
  echo "postgres://weft:$password@127.0.0.1:$port/weft"
}

# The control plane's port: as given or kept, else 4700, or the next one free.
control_plane_listen() {
  local listen port=4700 holder
  listen="$(setting WEFT_LISTEN '')"
  if [ -n "$listen" ]; then
    echo "$listen"
    return
  fi
  holder="$(port_holder "$port")"
  if [ -n "$holder" ]; then
    while [ -n "$(port_holder "$port")" ]; do port=$((port + 1)); done
    echo "port 4700 is held by $holder, so the control plane takes $port instead" >&2
  fi
  echo "0.0.0.0:$port"
}

# Where previews are named: WEFT_PREVIEWS_DOMAIN, else the domain kept from the last run when it was one of their own,
# else preview.<the apps' domain>, which follows WEFT_DOMAIN when that changes.
previews_domain_for() {
  local domain="$1" kept_previews
  kept_previews="$(kept WEFT_PREVIEWS_DOMAIN)"
  if [ -n "${WEFT_PREVIEWS_DOMAIN:-}" ]; then
    echo "$WEFT_PREVIEWS_DOMAIN"
  elif [ -n "$kept_previews" ] && [ "$kept_previews" != "preview.$(kept WEFT_PLATFORM_DOMAIN)" ]; then
    echo "$kept_previews"
  else
    echo "preview.$domain"
  fi
}

write_settings() {
  local releases="$1" kept_lines
  kept_lines="$(grep -vE '^(WEFT_TOKEN|WEFT_SECRET_KEY|WEFT_DATABASE_URL|WEFT_LISTEN|WEFT_PUBLIC_URL|WEFT_DASHBOARD_DIR|WEFT_PLATFORM_DOMAIN|WEFT_PREVIEWS_DOMAIN|WEFT_RELEASES_URL|WEFT_RELEASE_VERSION)=' "$env_file" 2>/dev/null || true)"
  umask 077
  {
    echo "# Weft's control plane (decision 0060). Written by self-host.sh, which keeps lines of your own here."
    echo "WEFT_TOKEN=$token"
    echo "WEFT_SECRET_KEY=$secret_key"
    echo "WEFT_DATABASE_URL=$database_url"
    echo "WEFT_LISTEN=$listen"
    echo "WEFT_PUBLIC_URL=$public_url"
    echo "WEFT_DASHBOARD_DIR=/usr/local/share/weft/dashboard"
    echo "WEFT_PLATFORM_DOMAIN=$domain"
    echo "WEFT_PREVIEWS_DOMAIN=$previews_domain"
    echo "WEFT_RELEASES_URL=$releases"
    echo "WEFT_RELEASE_VERSION=$version"
    if [ -n "$kept_lines" ]; then printf '%s\n' "$kept_lines" | grep -v '^# Weft.s control plane' || true; fi
  } > "$env_file.new"
  mv "$env_file.new" "$env_file"
  whole /etc/weft/token 0600 <<<"$token"
  umask 022
}

write_unit() {
  whole /etc/systemd/system/weft-control-plane.service <<'WEFT_UNIT'
[Unit]
Description=Weft control plane: the API, the dashboard and the agents' calls
After=network-online.target postgresql.service
Wants=network-online.target

[Service]
User=weft-control-plane
EnvironmentFile=/etc/weft/control-plane.env
ExecStart=/usr/local/bin/weft-control-plane
Restart=always
RestartSec=2
# Each connection is an open file, and systemd's own limit is 1,024 (decision 0204).
LimitNOFILE=65536
NoNewPrivileges=yes
ProtectSystem=full
ProtectHome=yes
PrivateTmp=yes

[Install]
WantedBy=multi-user.target
WEFT_UNIT
}

# The control plane's address on this server, for the weft command: where it listens, 127.0.0.1 for every address.
control_plane_api() {
  local host="${listen%:*}"
  if [ "$host" = 0.0.0.0 ]; then host=127.0.0.1; fi
  api="http://$host:${listen##*:}"
}

start_control_plane() {
  local _
  control_plane_api
  systemctl daemon-reload
  systemctl enable weft-control-plane >/dev/null 2>&1
  systemctl restart weft-control-plane
  say "Waiting for the control plane on $api"
  # Answering with this token is this control plane answering, not some other program on the port.
  for _ in $(seq 60); do
    if cli servers list >/dev/null 2>&1; then return 0; fi
    sleep 1
  done
  fail "the control plane did not answer on $api: journalctl -u weft-control-plane says why"
}

# The weft command, as the operator, against this control plane: the token in its environment, never its arguments.
cli() {
  WEFT_API_URL="$api" WEFT_TOKEN="$token" weft --json "$@"
}

# Where the internet reaches this server, when its operator said so in WEFT_ADDRESS: behind NAT that address is on no
# interface its agent could find it on (decision 0050). Nothing when WEFT_ADDRESS is a name, which no agent can use.
told_address() {
  local ipv4='^([0-9]+\.){3}[0-9]+$' ipv6='^[0-9a-fA-F.:]*:[0-9a-fA-F.:]*:[0-9a-fA-F.:]*$'
  if [[ "${WEFT_ADDRESS:-}" =~ $ipv4 || "${WEFT_ADDRESS:-}" =~ $ipv6 ]]; then echo "$WEFT_ADDRESS"; fi
}

# Connects this server to the control plane, once, and installs its agent and router with the control plane's own
# install script.
install_this_server() {
  local server listed _
  server="$(cat /etc/weft/server 2>/dev/null || true)"
  listed="$(cli servers list | tr -d '\n ')"
  # A server removed from its team is still listed, but Weft forgot its key (decision 0063): connect it afresh.
  if [ -z "$server" ] || ! grep -q "\"id\":\"$server\"" <<<"$listed" \
    || grep -q "\"id\":\"$server\",[^}]*\"status\":\"removed\"" <<<"$listed"; then
    server="$(cli servers connect "$address" | grep -o '"id": *"srv_[A-Za-z0-9_]*"' | head -n 1 | cut -d '"' -f 4)"
    [ -n "$server" ] || fail "the control plane did not connect this server"
    whole /etc/weft/server <<<"$server"
  fi
  say "Installing this server's agent and router ($server)"
  WEFT_API_URL="$api" WEFT_TOKEN="$token" weft servers install-script "$server" \
    | WEFT_PUBLIC_ADDRESS="${WEFT_PUBLIC_ADDRESS:-$(told_address)}" bash
  say "Waiting for this server to call in"
  for _ in $(seq 60); do
    if cli servers list | tr -d '\n ' | grep -q "\"id\":\"$server\",[^}]*\"status\":\"online\""; then return 0; fi
    sleep 2
  done
  fail "this server's agent did not call in: journalctl -u weft-agent says why"
}

self_host() {
  check_server
  # needrestart would restart this server's services after each apt run, as a server's install says (install.rs).
  export DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1
  say "Installing what Weft needs"
  archive_indexes
  archive_packages ca-certificates curl iproute2 openssl
  install -d -m 0755 /etc/weft
  local releases
  releases="$(setting WEFT_RELEASES_URL https://github.com/Weftsh/weft/releases/download)"
  releases="${releases%/}"
  install_release "$releases"
  address="${WEFT_ADDRESS:-$(ip -o route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')}"
  [ -n "$address" ] || fail "cannot tell this server's public address: set WEFT_ADDRESS"
  domain="${WEFT_DOMAIN:-$(kept WEFT_PLATFORM_DOMAIN)}"
  domain="${domain:-$(echo "$address" | tr '.:' '--').sslip.io}"
  previews_domain="$(previews_domain_for "$domain")"
  token="$(kept WEFT_TOKEN)"
  token="${token:-$(random_hex)}"
  secret_key="$(kept WEFT_SECRET_KEY)"
  secret_key="${secret_key:-$(random_hex)}"
  database_url="$(setting WEFT_DATABASE_URL '')"
  if [ -z "$database_url" ]; then
    say "Installing Postgres"
    database_url="$(local_database)"
  fi
  listen="$(control_plane_listen)"
  public_url="$(setting WEFT_PUBLIC_URL "http://$address:${listen##*:}")"
  id weft-control-plane >/dev/null 2>&1 \
    || useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin weft-control-plane
  write_settings "$releases"
  write_unit
  start_control_plane
  install_this_server
  cat <<DONE

Weft $version is running on this server.

  Dashboard   $public_url
  Apps        http://<project>.$domain, previews at http://<branch>--<project>.$previews_domain
  Token       /etc/weft/token, readable by root alone: the operator's, for the weft command
  Settings    $env_file (lines of your own are kept when this runs again)

Deploy from your own machine:
  curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
  export WEFT_API_URL=$public_url WEFT_TOKEN=<the token in /etc/weft/token>
  weft projects create hello --repo <owner>/<repo> && weft deploy hello

Sign in with GitHub (the dashboard, and previews kept to your team): make a GitHub OAuth app whose callback is
$public_url/v1/auth/github/callback, add WEFT_GITHUB_CLIENT_ID and WEFT_GITHUB_CLIENT_SECRET to $env_file,
run systemctl restart weft-control-plane, then let yourself in: weft members add <your GitHub login>.
DONE
  case "$public_url" in
    http://*) cat <<WARNING

The control plane answers over plain HTTP: the token and sign-in sessions cross the network unencrypted. Put it
behind HTTPS and set WEFT_PUBLIC_URL to that address, or keep it to this server with WEFT_LISTEN=127.0.0.1:${listen##*:}
and reach it over ssh -L.
WARNING
      ;;
  esac
}

# Writes the secret keys into the settings, readable by root alone, every other line kept where it was: `key` in
# WEFT_SECRET_KEY, and `before` in WEFT_SECRET_KEY_BEFORE beside it when given, with no WEFT_SECRET_KEY_NEXT.
write_secret_keys() {
  local key="$1" before="$2" line
  umask 077
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      WEFT_SECRET_KEY=*)
        echo "WEFT_SECRET_KEY=$key"
        if [ -n "$before" ]; then echo "WEFT_SECRET_KEY_BEFORE=$before"; fi
        ;;
      WEFT_SECRET_KEY_NEXT=* | WEFT_SECRET_KEY_BEFORE=*) ;;
      *) printf '%s\n' "$line" ;;
    esac
  done < "$env_file" > "$env_file.new"
  mv "$env_file.new" "$env_file"
  umask 022
}

# Where a change of the secret key stands, as the control plane says it: its answer on one line, no spaces.
key_status() {
  cli secret-key status | tr -d ' \n'
}

# Changes the control plane's secret key (decision 0176) for a control plane alone on its database, as this script
# installs one: the new key in WEFT_SECRET_KEY and the old in WEFT_SECRET_KEY_BEFORE, so values are sealed again and
# servers handed new keys with the old still accepted; then, once `weft secret-key status` says nothing is left under
# the old key, the old key gone. What waits on people (a deployment to deploy again, a server to bring back) it
# names and leaves switched; run again, it carries on from there. A key in WEFT_SECRET_KEY_NEXT is the one it moves to.
rotate_secret_key() {
  [ "$(id -u)" -eq 0 ] || fail "run this as root: curl -fsSL .../self-host.sh | sudo bash -s rotate-secret-key"
  [ -f "$env_file" ] || fail "Weft is not self-hosted here: there is no $env_file"
  local key next before status new _
  token="$(kept WEFT_TOKEN)"
  listen="$(kept WEFT_LISTEN)"
  key="$(kept WEFT_SECRET_KEY)"
  next="$(kept WEFT_SECRET_KEY_NEXT)"
  before="$(kept WEFT_SECRET_KEY_BEFORE)"
  if [ -z "$token" ] || [ -z "$listen" ] || [ -z "$key" ]; then
    fail "$env_file lacks WEFT_TOKEN, WEFT_LISTEN or WEFT_SECRET_KEY: run this script without rotate-secret-key first"
  fi
  [ -z "$next" ] || [ -z "$before" ] || fail "$env_file names both WEFT_SECRET_KEY_NEXT and WEFT_SECRET_KEY_BEFORE:" \
    "keep the one the change is at, as decision 0176 says"
  control_plane_api
  # A release that knows the change answers this; one before it would start on the new key with every value sealed
  # under the old one unread.
  key_status >/dev/null 2>&1 || fail "the control plane on $api did not say where its secret key stands: upgrade" \
    "Weft first (this script with WEFT_VERSION), then run this again"
  if [ -z "$before" ]; then
    new="${next:-$(random_hex)}"
    say "Switching the control plane to a new secret key, with the key before still accepted"
    write_secret_keys "$new" "$key"
    start_control_plane
  else
    say "The control plane is switched to a new secret key already: carrying on"
    case "$(key_status)" in *'"phase":"switched"'*) ;; *) start_control_plane ;; esac
  fi
  say "Waiting for the values under the key before to be sealed again, and the servers to call in"
  for _ in $(seq 60); do
    status="$(key_status)"
    case "$status" in *'"may_end":true'* | *'"values":[],"servers":[]'*) break ;; esac
    sleep 2
  done
  case "$status" in
    *'"may_end":true'*)
      say "Nothing is left under the key before: removing it"
      write_secret_keys "$(kept WEFT_SECRET_KEY)" ''
      start_control_plane
      WEFT_API_URL="$api" WEFT_TOKEN="$token" weft secret-key status
      cat <<DONE

The secret key is changed, and the key before is no longer accepted: preview sign-ins made before it changed sign in
again, and share links made before it are made again.
DONE
      ;;
    *)
      echo
      WEFT_API_URL="$api" WEFT_TOKEN="$token" weft secret-key status
      cat <<LEFT

The control plane seals and signs under the new key and still accepts the key before, so everything goes on working.
Once what is listed above is done, run this again to remove the key before:
  curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash -s rotate-secret-key
LEFT
      ;;
  esac
}

# Read whole before any of it runs: piped into bash, nothing it runs reads the rest of it.
case "${1:-}" in
  '') self_host </dev/null ;;
  rotate-secret-key) rotate_secret_key </dev/null ;;
  *) fail "no command $1: run this with none to install or upgrade Weft, or with rotate-secret-key" ;;
esac
