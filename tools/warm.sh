#!/usr/bin/env bash
# Two things a fresh cloud session would wait minutes for, each on its own. What is there already is left alone. What
# cannot be had: one line says why, nothing is changed, and the session installs or builds as it would without this.
#
#   tools/warm.sh
#
# 1. The cargo-nextest CI uses, where `cargo nextest` finds it: the ready-made release, held to the checksum below.
# 2. main's compiled dependencies as this checkout's `target` (decision 0253), so a build compiles only our own crates:
#    the file tools/lib/warm-name.sh names, unpacked only when .github/workflows/warm.yml made it on main, which the
#    bundle beside it proves: it asks GitHub's API nothing and needs no login. It is the session of
#    specs/tla/WarmDependencies.tla, and specs/tla/WarmCheckout.tla has several runs in one checkout.
#
# It can be a Claude cloud environment's setup script, which runs as root before a session starts: so the first needs no
# checkout around it, both together never take five minutes, after which what a setup script did is not kept, and it
# always ends with success, because a setup script that fails can keep the session from starting.

# As in tools/factory/gates.sh; tools/lib/warm_test.sh holds the two to each other.
PINNED='
cargo-nextest 0.9.154 x86_64  4168dffaa1d41dd9490c7027e4f59fe654d0a139cebcc96bf418d42c7c4b0e31 nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-x86_64-unknown-linux-gnu.tar.gz
cargo-nextest 0.9.154 aarch64 991bd6d0abb41769429936b95e3ae3f925e61a6098cc205d73aca3b1bffabe80 nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-aarch64-unknown-linux-gnu.tar.gz
'

# Each part runs in a shell of its own, which `say` ends.
say() { echo "warm: $1"; exit 0; }
why() { tail -n 1 "$work/why"; }

# `fetch <seconds> <to> <address>`. curl gives up a little earlier by itself, because only then it says what went wrong.
fetch() {
  timeout "$1" curl -fsSL --connect-timeout 10 --max-time $(($1 - 5)) --retry 3 --retry-max-time $(($1 / 2)) -o "$2" "$3" \
    2>"$work/why" || { [ $? != 124 ] || echo "$1 seconds were not enough" >"$work/why"; return 1; }
}

nextest() (
  trap 'rm -rf "$work" "$half"' EXIT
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
  fetch 120 "$work/archive" "https://github.com/$address" ||
    say "$name $release could not be downloaded, and was not installed: $(why)"
  got=$(sha256sum "$work/archive" | cut -d' ' -f1)
  [ "$got" = "$sum" ] || say "$name $release has another checksum, $got and not $sum: it was not installed"

  # Beside its place first, then renamed onto it: whoever runs it meanwhile finds the old one or the new one, never half.
  half=${at%/*}/.$name.$$
  { tar -xzf "$work/archive" -C "$work" "$name" && mkdir -p "${at%/*}" && install -m 755 "$work/$name" "$half" &&
    { is_pinned "$half" || { echo "it does not run here" >&2; false; }; } && mv -f "$half" "$at"; } 2>"$work/why" ||
    say "$name $release could not be installed in ${at%/*}: $(why)"
  say "$name $release is now in ${at%/*}"
)

dependencies() (
  tree=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd) && [ -e "$tree/tools/lib/warm-name.sh" ] ||
    say "there is no checkout of Weft around this script, so there are no dependencies to put in place"

  # One run at a time in a checkout, so what lies beside `target` now is what a stopped one left. What it started holds
  # the lock too, for as long as it still writes there. Only then it looks for a `target`: before, another run could
  # still put one there, and what a stopped one left beside it would stay.
  type -P flock >/dev/null || say "there is no flock here to keep two runs apart, as on a Mac: no dependencies were put in place"
  exec 9<"$tree"
  flock -n 9 || say "another run is putting the dependencies in place"
  work=$tree/target.warm
  trap 'rm -rf "$work"' EXIT
  if [ -e "$tree/target" ] || [ -L "$tree/target" ]; then say "$tree/target is there already"; fi
  { rm -rf "$work" && mkdir "$work" && echo '*' >"$work/.gitignore"; } 2>/dev/null ||
    say "there is no place for the dependencies beside $tree/target"

  name=$("$tree/tools/lib/warm-name.sh" 2>"$work/why") || say "the dependencies have no name here: $(why)"
  from=https://github.com/Weftsh/weft/releases/download/warm-dependencies/$name
  fetch 90 "$work/archive" "$from" || {
    if grep -q ' 404$' "$work/why"; then say "main has no compiled dependencies for this machine and these manifests: $name"; fi
    say "$name could not be downloaded: $(why)"
  }

  # The bundle is there before its archive (tools/lib/warm-publish.sh). Without --signer-workflow, what release.yml
  # attests would do too. `gh` would ask GitHub's API for the bundle, which takes a login, and Sigstore's hosts for the
  # trusted root, which a session may not reach: it is given both (docs/working/commands.md).
  fetch 15 "$work/bundle.jsonl" "$from.jsonl" || say "$name was refused, no attestation of it could be had: $(why)"
  timeout 15 gh attestation verify "$work/archive" --repo Weftsh/weft --bundle "$work/bundle.jsonl" \
    --custom-trusted-root "$tree/tools/lib/sigstore-trusted-root.jsonl" \
    --signer-workflow Weftsh/weft/.github/workflows/warm.yml --source-ref refs/heads/main >"$work/why" 2>&1 ||
    say "$name was refused, it is not known to be made by warm.yml on main: $(why)"

  # `-T`: onto `target` or not at all, never into one that a build began meanwhile. From there on no signal ends it: the
  # `rm` above would take away a part of what `mv` is about to rename.
  { tar -xzf "$work/archive" -C "$work" --no-same-owner target && trap '' HUP INT TERM &&
    mv -T "$work/target" "$tree/target"; } 2>"$work/why" ||
    say "$name could not be unpacked as $tree/target: $(why)"
  say "main's compiled dependencies are now in $tree/target"
)

nextest
dependencies
exit 0
