#!/usr/bin/env bash
# The name of the file that holds main's compiled dependencies for this machine and this tree (decision 0253). The job
# that makes the file and the session that looks for it both ask here, so they always mean the same one.
#
#   tools/lib/warm-name.sh            for the checkout this script is in
#   tools/lib/warm-name.sh <folder>   for another checkout
#
# Prints deps-<machine>-<system><version>-<16 hex digits>.tar.gz, such as
# deps-x86_64-ubuntu24.04-0123456789abcdef.tar.gz. The digits are a SHA-256 over what decides how the dependencies are
# compiled, as it is in the folder now: rust-toolchain.toml, .cargo/config.toml, Cargo.lock and every Cargo.toml git
# tracks, each with its path. Fails when one of them is missing. No file is made for a Mac, but it gets a name too, so
# the test runs there.
set -euo pipefail
tree=$(cd "${1:-$(dirname "$0")/../..}" && pwd)

# A git hook's variables name the hook's own repository, whatever folder git is told to look in.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
cd "$tree"

sha=(sha256sum)
command -v sha256sum >/dev/null || sha=(shasum -a 256)
sums=$(git ls-files -z --error-unmatch -- rust-toolchain.toml .cargo/config.toml Cargo.lock ':(glob)**/Cargo.toml' |
  LC_ALL=C sort -zu | xargs -0 "${sha[@]}" --)
digits=$("${sha[@]}" <<<"$sums" | cut -c1-16)
if [ -r /etc/os-release ]; then
  system=$(. /etc/os-release && echo "$ID${VERSION_ID:-}")
else
  system=$(uname -sr | tr -d ' ' | tr '[:upper:]' '[:lower:]')
fi
echo "deps-$(uname -m)-$system-$digits.tar.gz"
