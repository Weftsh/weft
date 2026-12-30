#!/usr/bin/env bash
# server.json says what Weft is on the official MCP registry, and mcp-registry.sh publishes it there, against a stand-in
# that checks the signature (mcp_registry_standin.py). Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
tmp=$(mktemp -d)
registry=''
trap '[ -z "$registry" ] || kill "$registry"; rm -rf "$tmp"' EXIT
fail() { echo "mcp-registry_test: $1" >&2; exit 1; }

# The name, the address and the licence's wording, which nobody changes by accident.
is() { jq -e "$1" "$root/server.json" >/dev/null || fail "server.json: not so: $1"; }
is '."$schema" == "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json"'
is '.name == "sh.weft/weft"'
is '.remotes == [{type: "streamable-http", url: "https://mcp.weft.sh/v1/mcp"}]'
is '.description | contains("FSL-1.1-ALv2")'
is '._meta["io.modelcontextprotocol.registry/publisher-provided"]["sh.weft"] |
  .license == "FSL-1.1-ALv2" and (.licenseDescription | contains("source-available under FSL-1.1-ALv2"))'
is '[.. | strings | select(test("open[ -]?source"; "i"))] == []'

# An openssl that signs with Ed25519, which macOS's own does not.
for openssl in openssl /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl ""; do
  [ -n "$openssl" ] || fail "no openssl here makes an Ed25519 key (Homebrew's openssl@3 does)"
  openssl=$(command -v "$openssl") || continue
  "$openssl" genpkey -algorithm ed25519 -outform DER -out "$tmp/key.der" 2>/dev/null && break
done
"$openssl" pkey -inform DER -in "$tmp/key.der" -pubout -out "$tmp/public.pem"
seed=$(tail -c 32 "$tmp/key.der" | od -An -tx1 | tr -d ' \n')
# Each program that is started says with what: the key and the token are never among it.
mkdir "$tmp/bin"
for program in "$openssl" "$(command -v curl)" "$(command -v jq)"; do
  printf '#!/bin/sh\necho "$*" >>"%s/ran"\nexec "%s" "$@"\n' "$tmp" "$program" >"$tmp/bin/$(basename "$program")"
done
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"

python3 "$here/mcp_registry_standin.py" "$tmp" &
registry=$!
# A minute only says that it hangs: beside all the other script tests, a Mac once took more than ten seconds (issue 2353).
for _ in $(seq 600); do
  [ ! -e "$tmp/port" ] || break
  kill -0 "$registry" 2>/dev/null || { registry=''; fail "the stand-in ended without writing its port"; }
  sleep 0.1
done
[ -e "$tmp/port" ] || fail "the stand-in still runs, and has not written its port after 60 seconds"
MCP_REGISTRY_URL=http://127.0.0.1:$(cat "$tmp/port")
export MCP_REGISTRY_URL

cp "$root/server.json" "$tmp/server.json"
run() { : >"$tmp/asked"; (cd "$tmp" && bash "$here/mcp-registry.sh" "$@") >"$tmp/said" 2>&1; }
publish() { MCP_REGISTRY_PRIVATE_KEY=$seed run publish; }
says() { grep -qF -- "$1" "$tmp/said" || fail "it does not say '$1': $(cat "$tmp/said")"; }
# `asked [<call and its answer>]...`: these calls and no others, in this order.
asked() { diff <(printf '%s\n' "$@") <(sed 's|/v0.1/||; s|servers/sh.weft%2Fweft/versions/||' "$tmp/asked") || fail "it asked something else"; }

# The release's version, in a file the registry takes, and nothing else of it changed.
run version 9.9.9 || fail "it does not set the version: $(cat "$tmp/said")"
asked "POST validate 200"
diff <(jq '.version = "9.9.9"' "$root/server.json") "$tmp/server.json" || fail "it changed more than the version"
if run version latest; then fail "a file the registry does not take passes"; fi
says "::error::the registry does not take server.json: version: not a version"
run version 9.9.9

# No key, and one that is no seed: nothing is asked of the registry.
if run publish; then fail "with no key it succeeded"; fi
says "::error::the release environment has no MCP_REGISTRY_PRIVATE_KEY"
if MCP_REGISTRY_PRIVATE_KEY=${seed}00 run publish; then fail "with half a key it succeeded"; fi
says "::error::MCP_REGISTRY_PRIVATE_KEY is not an Ed25519 seed"
[ ! -s "$tmp/asked" ] || fail "with no key it asked: $(cat "$tmp/asked")"

# Refused, in the registry's own words: another's key, and a name that is not ours.
if MCP_REGISTRY_PRIVATE_KEY=${seed//[0-9]/7} run publish; then fail "another's key published"; fi
says "::error::the registry did not sign weft.sh in (401): signature verification failed"
touch "$tmp/refuses"
if publish; then fail "refused, and it succeeded"; fi
says "::error::the registry refused sh.weft/weft 9.9.9 (403): You do not have permission"
rm "$tmp/refuses"
touch "$tmp/shut"
if publish; then fail "the registry does not say what it has, and it succeeded"; fi
says "::error::the registry does not say whether it has sh.weft/weft 9.9.9 (403): not from there"
rm "$tmp/shut"

# Published as it stands in the file, and once: a second run says so and passes.
publish || fail "it does not publish: $(cat "$tmp/said")"
asked "GET 9.9.9 404" "POST auth/dns 200" "POST publish 200"
says "sh.weft/weft 9.9.9 is on the registry now"
diff <(jq -S . "$tmp/server.json") <(jq -S . "$tmp/has-9.9.9") || fail "it published something else"
publish || fail "a version that is there fails: $(cat "$tmp/said")"
asked "GET 9.9.9 200"
says "the registry already has sh.weft/weft 9.9.9"

# The registry kept it and its answer was lost: asked again, it refuses the second one, and the version is there.
run version 9.9.10
touch "$tmp/loses"
publish || fail "a lost answer fails: $(cat "$tmp/said")"
asked "GET 9.9.10 404" "POST auth/dns 200" "POST publish 504" "POST publish 400" "GET 9.9.10 200"
says "the registry already has sh.weft/weft 9.9.10"

for secret in "$seed" made-up-token; do
  if grep -qF -- "$secret" "$tmp/ran"; then fail "a secret is on a command line"; fi
done
echo "mcp-registry_test: ok"
