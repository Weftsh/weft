#!/usr/bin/env bash
# Puts the cargo-nextest CI uses where `cargo nextest` finds it: the ready-made release, held to the checksum below, in
# seconds where `cargo install` compiles for minutes. The pinned one is there already: nothing is done. It cannot be
# had: one line says why, nothing is changed, and `cargo install cargo-nextest --locked` still works.
#
#   tools/warm.sh
#
# It can be a Claude cloud environment's setup script, which runs as root before a session starts: so it needs no
# checkout around it, never takes more than about two minutes, and always ends with success, because a setup script
# that fails can keep the session from starting.

# As in tools/factory/gates.sh; tools/lib/warm_test.sh holds the two to each other.
PINNED='
cargo-nextest 0.9.154 x86_64  4168dffaa1d41dd9490c7027e4f59fe654d0a139cebcc96bf418d42c7c4b0e31 nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-x86_64-unknown-linux-gnu.tar.gz
cargo-nextest 0.9.154 aarch64 991bd6d0abb41769429936b95e3ae3f925e61a6098cc205d73aca3b1bffabe80 nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-aarch64-unknown-linux-gnu.tar.gz
'

say() { echo "warm: $1"; exit 0; }
why() { tail -n 1 "$work/why"; }
trap 'rm -rf "$work" "$half"; exit 0' EXIT
work='' half=''

machine="$(uname -s) $(uname -m)"
read -r name release _ sum address < <(grep -E "^cargo-nextest +[^ ]+ +${machine#Linux } " <<<"$PINNED") ||
  say "there is no ready-made cargo-nextest pinned for $machine: nothing was installed"

# Where cargo looks: along the PATH, and before it in its own folder when that is not on it.
home=${CARGO_HOME:-${HOME:-/root}/.cargo}/bin
case ":$PATH:" in *":$home:"*) ;; *) PATH=$home:$PATH ;; esac
at=$(type -P "$name") || at=$home/$name
is_pinned() { [[ "$("$1" --version 2>/dev/null)" == "$name $release "* ]]; }
if is_pinned "$at"; then say "$name $release is already in ${at%/*}"; fi

work=$(mktemp -d) || say "no temporary folder could be made: $name $release was not installed"
timeout 120 curl -fsSL --connect-timeout 10 --retry 3 -o "$work/archive" "https://github.com/$address" 2>"$work/why" || {
  [ $? != 124 ] || echo "two minutes were not enough" >"$work/why"
  say "$name $release could not be downloaded, and was not installed: $(why)"
}
got=$(sha256sum "$work/archive" | cut -d' ' -f1)
[ "$got" = "$sum" ] || say "$name $release has another checksum, $got and not $sum: it was not installed"

# Beside its place first, then renamed onto it: whoever runs it meanwhile finds the old one or the new one, never half.
half=${at%/*}/.$name.$$
{ tar -xzf "$work/archive" -C "$work" "$name" && mkdir -p "${at%/*}" && install -m 755 "$work/$name" "$half" &&
  { is_pinned "$half" || { echo "it does not run here" >&2; false; }; } && mv -f "$half" "$at"; } 2>"$work/why" ||
  say "$name $release could not be installed in ${at%/*}: $(why)"
say "$name $release is now in ${at%/*}"
