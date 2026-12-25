#!/usr/bin/env bash
# Which moto tools/lib/moto.sh takes, with which Python, and what the scripts that need it say when there is none. Run by
# `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "moto_test: $1" >&2; exit 1; }

# A made-up moto in a virtualenv: its Python says what it is and runs nothing.
moto() {
  mkdir -p "$1/bin"
  printf '#!/bin/sh\necho "the Python of %s"\n' "$1" >"$1/bin/python3"
  printf '#!%s/bin/python3\n' "$1" >"$1/bin/moto_server"
  chmod +x "$1/bin/python3" "$1/bin/moto_server"
}
# Only what the scripts call before they need moto: a machine whose system has neither moto nor boto3.
mkdir -p "$tmp/tools" "$tmp/home" "$tmp/elsewhere"
for tool in dirname env sed; do ln -s "$(command -v "$tool")" "$tmp/tools/$tool"; done
bash=$(command -v bash)
printf '#!/bin/sh\necho "the system Python"\n' >"$tmp/tools/python3"
chmod +x "$tmp/tools/python3"

# <PATH> <MOTO_SERVER> <command>: the command with the helper there, in the made-up home.
with() {
  # shellcheck disable=SC2016
  env -i HOME="$tmp/home" PATH="$1" MOTO_SERVER="$2" "$bash" --norc -euc '. "$0"; eval "$1"' "$here/moto.sh" "$3"
}
is() { [ "$2" = "$3" ] || fail "$1: \"$2\", not \"$3\""; }

# None: one message, the same from the helper and both scripts, whose command makes what the helper looks for.
version=$(sed -n "s/.*install --quiet 'moto\[server\]==\([0-9.]*\)'.*/\1/p" "$root/.github/workflows/heavy.yml")
[ -n "$version" ] || fail "heavy.yml pins no moto"
command="python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==$version'"
if said=$(with "$tmp/tools" "" weft_moto_server 2>&1); then fail "found a moto where there is none: $said"; fi
grep -qF "$command" <<<"$said" || fail "the message does not give heavy.yml's version: $said"
for script in "e2e/route53.sh start" "e2e/route53.sh records" chaos-test.sh; do
  # shellcheck disable=SC2086
  if out=$(cd "$tmp" && env -i HOME="$tmp/home" PATH="$tmp/tools" "$bash" --norc "$root/tools/"$script 2>&1); then
    fail "$script went on without moto: $out"
  fi
  is "$script without moto" "$out" "$said"
done
for file in "$root"/{tools/e2e/route53.sh,tools/chaos-test.sh,docs/e2e/{24,37}-*.md,docs/working/commands.md,docs/decisions/0121-chaos.md}; do
  grep -qF "$command" "$file" || fail "$file does not give the command: $command"
done

# PATH, then the virtualenv before it, then MOTO_SERVER before both.
moto "$tmp/system"
path=$tmp/system/bin:$tmp/tools
is "on PATH" "$(with "$path" "" weft_moto_server)" "$tmp/system/bin/moto_server"
venv=$tmp/home/.cache/weft-moto
moto "$venv"
is "in the virtualenv" "$(with "$path" "" weft_moto_server)" "$venv/bin/moto_server"
moto "$tmp/named"
is "named" "$(with "$path" "$tmp/named/bin/moto_server" weft_moto_server)" "$tmp/named/bin/moto_server"
if said=$(with "$path" "$tmp/nowhere" weft_moto_server 2>&1); then fail "took another than the one named: $said"; fi
grep -qF "MOTO_SERVER is $tmp/nowhere" <<<"$said" || fail "does not say that MOTO_SERVER is wrong: $said"

# Its Python: the one its first line names, also through a link, else the one beside it (pip starts the script with
# /bin/sh when the path is too long for a first line).
ln -s "$tmp/named/bin/moto_server" "$tmp/elsewhere/moto_server"
is "through a link" "$(with "$path" "" "weft_moto_python '$tmp/elsewhere/moto_server'")" "$tmp/named/bin/python3"
printf '#!/bin/sh\n' >"$tmp/named/bin/moto_server"
is "beside it" "$(with "$path" "" "weft_moto_python '$tmp/named/bin/moto_server'")" "$tmp/named/bin/python3"
said=$(cd "$tmp" && env -i HOME="$tmp/home" PATH="$tmp/tools" "$bash" --norc "$root/tools/e2e/route53.sh" records)
is "route53.sh records" "$said" "the Python of $venv"
