#!/usr/bin/env bash
# Publishes server.json to the official MCP registry, for the Release workflow (decision 2119). It speaks the registry's
# own API with curl, and openssl signs, so that no other project's program is handed the key (decision 0215).
#
#   tools/lib/mcp-registry.sh version <version>   write the release's version in server.json, and ask the registry whether
#                                                 it takes the file. It needs no key and publishes nothing
#   tools/lib/mcp-registry.sh publish             sign in as weft.sh and publish server.json as it stands. A version that
#                                                 the registry already has is left as it is, and passes
#
# `publish` reads MCP_REGISTRY_PRIVATE_KEY, the seed of an Ed25519 key in hex, whose public half is in weft.sh's TXT
# record. The key and the token it is traded for reach openssl and curl in files of this run alone, never as arguments.
set -euo pipefail
registry=${MCP_REGISTRY_URL:-https://registry.modelcontextprotocol.io}/v0.1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { printf '::error::%s\n' "${1//$'\n'/ }"; exit 1; }

# `ask <path> [<curl's options>]...`: sets `status`, and leaves the answer in $tmp/answer.
ask() {
  status=$(curl -sS --max-time 30 --retry 3 -o "$tmp/answer" -w '%{http_code}' "${@:2}" "$registry/$1") ||
    fail "no answer from $registry/$1"
}
# What the registry says is wrong, without the values it was sent.
why() { jq -r '[.detail, .errors[]?.message] | map(strings) | join("; ")' "$tmp/answer" 2>/dev/null || echo "no reason given"; }

case "${1-}" in
  version)
    jq --arg version "${2:?which version}" '.version = $version' server.json >"$tmp/server.json"
    cp "$tmp/server.json" server.json
    ask validate -H 'content-type: application/json' --data-binary @server.json
    [ "$status" = 200 ] || fail "the registry does not check server.json ($status): $(why)"
    jq -e '.valid == true' "$tmp/answer" >/dev/null ||
      fail "the registry does not take server.json: $(jq -r '[.issues[]? | "\(.path): \(.message)"] | join("; ")' "$tmp/answer")"
    echo "the registry takes server.json as version $2"
    ;;
  publish)
    key=${MCP_REGISTRY_PRIVATE_KEY-}
    [ -n "$key" ] || fail "the release environment has no MCP_REGISTRY_PRIVATE_KEY secret (an Ed25519 seed, hex)"
    [[ "$key" =~ ^[0-9A-Fa-f]{64}$ ]] || fail "MCP_REGISTRY_PRIVATE_KEY is not an Ed25519 seed in hex (64 digits)"
    name=$(jq -r .name server.json)
    version=$(jq -r .version server.json)
    there() {
      ask "servers/$(jq -r '.name | @uri' server.json)/versions/$version"
      case "$status" in
        200) echo "the registry already has $name $version: nothing to publish" ;;
        404) return 1 ;;
        *) fail "the registry does not say whether it has $name $version ($status): $(why)" ;;
      esac
    }
    if there; then exit 0; fi

    # A raw seed after the header that says it is an Ed25519 private key. The registry takes a time of the last seconds.
    # shellcheck disable=SC2059 # the format is the key's bytes, each written \xNN, checked to be hex above
    (umask 077 && printf "$(sed 's/../\\x&/g' <<<"302e020100300506032b657004220420$key")" >"$tmp/key.der")
    time=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    printf %s "$time" >"$tmp/time"
    openssl pkeyutl -sign -keyform DER -inkey "$tmp/key.der" -rawin -in "$tmp/time" -out "$tmp/time.sig"
    rm "$tmp/key.der"
    signature=$(od -An -tx1 "$tmp/time.sig" | tr -d ' \n')
    jq -n --arg time "$time" --arg signature "$signature" \
      '{domain: "weft.sh", timestamp: $time, signed_timestamp: $signature}' >"$tmp/sign-in.json"
    ask auth/dns -H 'content-type: application/json' --data-binary "@$tmp/sign-in.json"
    [ "$status" = 200 ] || fail "the registry did not sign weft.sh in ($status): $(why)"
    (umask 077 && jq -r '"authorization: Bearer \(.registry_token)"' "$tmp/answer" >"$tmp/token")

    ask publish -H 'content-type: application/json' -H "@$tmp/token" --data-binary @server.json
    if [ "$status" != 200 ]; then
      refused="the registry refused $name $version ($status): $(why)"
      # Its answer to the first try may have been lost, and curl asked again.
      if there; then exit 0; fi
      fail "$refused"
    fi
    echo "$name $version is on the registry now"
    ;;
  *)
    echo "usage: tools/lib/mcp-registry.sh version <version>|publish" >&2
    exit 2
    ;;
esac
