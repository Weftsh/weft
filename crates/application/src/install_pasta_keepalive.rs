//! The part of the install that puts a pasta new enough to acknowledge TCP keep-alives on the server (decision
//! 0200): Ubuntu 24.04's archive ships one that drops idle sockets ~10 s after the first `SO_KEEPALIVE` probe;
//! Debian 13 and Ubuntu 26.04 already have a fixed release. On 24.04 the install fetches Ubuntu 26.04's `passt`
//! package, checks its sum, and installs it before the AppArmor step.

/// Ubuntu 26.04's passt, which acknowledges keep-alive probes (passt 2024_11_21 and later).
pub(crate) const PASTA_KEEPALIVE: &str = r#"# pasta-keepalive: begin
# The first pasta that acknowledges TCP keep-alive probes (decision 0202; passt 2024_11_21.238c69f).
PASTA_KEEPALIVE_SINCE=20241121
# Ubuntu 26.04's passt on Ubuntu 24.04: libc6 (>= 2.38) as 24.04's own, and a pasta that keeps TCP alive.
PASTA_KEEPALIVE_VERSION=0.0~git20260120.386b5f5-1
# Debian 13's says nothing through a pipe (it leaves before its output is written): then its package's version.
pasta_says() {
  local said
  # Ambient PATH: the install's, or a test's stand-in ahead of /usr/bin.
  said="$(pasta --version 2>/dev/null | head -n 1)" || true
  if [ -z "$said" ]; then said="pasta $(dpkg-query -W -f '${Version}' passt 2>/dev/null)" || said=""; fi
  printf '%s\n' "${said:-pasta of no known version}"
}
pasta_keepalive_date() {
  pasta_says | sed -n 's/.*git\([0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]\).*/\1/p'
}
pasta_keeps_tcp_alive() {
  local system="$1" machine="$2" date arch mirror deb sum pasta_deb
  date="$(pasta_keepalive_date)"
  if [ -n "$date" ] && [ "$date" -ge "$PASTA_KEEPALIVE_SINCE" ]; then return 0; fi
  if [ "$system" != ubuntu:noble ]; then
    echo "$(pasta_says) does not acknowledge TCP keep-alives (need git$PASTA_KEEPALIVE_SINCE or later, decision 0202)" >&2
    return 1
  fi
  case "$machine" in
    x86_64|amd64)
      arch=amd64
      mirror=http://archive.ubuntu.com/ubuntu
      sum=49eaf773c120432bdf439d26d3de4d9867116580a819e6eba815b600c45b9840
      ;;
    aarch64|arm64)
      arch=arm64
      mirror=http://ports.ubuntu.com/ubuntu-ports
      sum=286241bcb83670aab48764820c4633b848c33d17ff56e20039b7ac52355930e4
      ;;
    *)
      echo "Weft upgrades pasta on x86-64 and arm64 only, not $machine" >&2
      return 1
      ;;
  esac
  deb="passt_${PASTA_KEEPALIVE_VERSION}_${arch}.deb"
  # Named pasta_deb so it is not the install's later tmp folder marker.
  pasta_deb="$(mktemp -d)"
  echo "Ubuntu 24.04's pasta drops TCP keep-alives: installing Ubuntu 26.04's $PASTA_KEEPALIVE_VERSION (decision 0202)" >&2
  if ! curl -fsSL -o "$pasta_deb/$deb" "$mirror/pool/universe/p/passt/$deb"; then
    rm -rf "$pasta_deb"
    echo "could not download $deb from $mirror: curl says why above" >&2
    return 1
  fi
  if ! printf '%s  %s\n' "$sum" "$pasta_deb/$deb" | sha256sum -c - >/dev/null; then
    rm -rf "$pasta_deb"
    echo "$deb did not match its sum ($sum): refusing to install it" >&2
    return 1
  fi
  if ! dpkg -i --force-confnew "$pasta_deb/$deb" >/dev/null; then
    rm -rf "$pasta_deb"
    echo "could not install $deb: dpkg says why above" >&2
    return 1
  fi
  rm -rf "$pasta_deb"
  date="$(pasta_keepalive_date)"
  if [ -z "$date" ] || [ "$date" -lt "$PASTA_KEEPALIVE_SINCE" ]; then
    echo "pasta is still too old after installing $deb ($(pasta_says))" >&2
    return 1
  fi
}
# pasta-keepalive: end
"#;
