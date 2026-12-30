#!/usr/bin/env bash
# tools/e2e/down.sh stops the stack's programs and never the shell that asked for it, though that shell's command names
# every one of them, as an agent's does (`bash -c "<all it was told to run>"`). Run by `cargo xtask check` and by hand.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$tmp"' EXIT
fail() { echo "e2e-stop_test: $1" >&2; exit 1; }

# A tree of its own, with the scripts as they are and made-up programs that wait until they are stopped.
tree=$tmp/weft
mkdir -p "$tree/tools" "$tree/target/debug" "$tree/target/release" "$tmp/bin"
cp -r "$root/tools/lib" "$root/tools/e2e" "$tree/tools/"
mkfifo "$tmp/never"
program=$tree/target/debug/weft-made-up
cp "$(command -v bash)" "$program"
# One of a profile that is not the one asked for: it held the next stack's ports (issue 470).
released=$tree/target/release/weft-made-up
cp "$program" "$released"
echo "read -r _ <>'$tmp/never'" | tee "$tree/tools/e2e/github.mjs" "$tree/tools/e2e/acme.mjs" \
  "$tree/tools/e2e/far-database.mjs" >"$tmp/bin/moto_server"

# Only what this test started can be stopped by it: a stack that is up beside it has a moto on the same port.
stops=$(command -v pkill) || fail "it takes pkill (procps)"
printf '#!/bin/sh\nexec "%s" -P %s "$@"\n' "$stops" $$ >"$tmp/bin/pkill"
chmod +x "$tmp/bin/pkill"

moto="$tmp/bin/moto_server -H 127.0.0.1 -p 4705"
"$program" "$tmp/bin/moto_server" & started=("$!")
"$released" "$tmp/bin/moto_server" & started+=("$!")
(exec -a node bash "$tree/tools/e2e/github.mjs" 4701) & started+=("$!")
(exec -a node bash "$tree/tools/e2e/acme.mjs" 14000) & started+=("$!")
(exec -a node bash "$tree/tools/e2e/far-database.mjs" 13433 13432 70) & started+=("$!")
# shellcheck disable=SC2086
(exec -a python3 bash $moto) & started+=("$!")
for pid in "${started[@]}"; do
  # Until then it is a copy of this shell, about to become the program.
  for _ in $(seq 3000); do grep -qz e2e-stop_test "/proc/$pid/cmdline" || break; sleep 0.02; done
done

said=$(PATH="$tmp/bin:$PATH" WEFT_E2E="$tmp/e2e" bash -c "$tree/tools/e2e/down.sh; ls $program
  : node $tree/tools/e2e/github.mjs, node $tree/tools/e2e/acme.mjs, python3 $moto
  echo lived") || fail "down.sh ended the shell that ran it ($?)"
grep -qx lived <<<"$said" || fail "the shell that ran down.sh did not go on: $said"
for pid in "${started[@]}"; do
  for _ in $(seq 3000); do kill -0 "$pid" 2>/dev/null || continue 2; sleep 0.02; done
  fail "down.sh left this running: $(tr '\0' ' ' <"/proc/$pid/cmdline")"
done
