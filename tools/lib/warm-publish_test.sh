#!/usr/bin/env bash
# warm-publish.sh does what specs/tla/WarmDependencies.tla says, one step at a time, against a stand-in for GitHub that
# keeps a release's files and refuses every call that is not about this one. Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export HERE GITHUB_REPOSITORY=Weftsh/weft REFUSES=''
HERE=$(mktemp -d)
trap 'rm -rf "$HERE"' EXIT

cat >"$HERE/gh" <<'GH'
#!/usr/bin/env bash
# The release is there once `release` is, and `files` holds its files.
set -euo pipefail
echo "$*" >>"$HERE/asked"
[ -z "$REFUSES" ] || [[ "$*" != *"$REFUSES"* ]] || { echo '{"status":"403"}'; echo "gh: not now (HTTP 403)" >&2; exit 1; }
change() { jq -c "$@" "$HERE/files" >"$HERE/files.new" && mv "$HERE/files.new" "$HERE/files"; }
api=repos/Weftsh/weft/releases
case "$*" in
  "api $api/tags/warm-dependencies")
    [ -e "$HERE/release" ] || { echo '{"message":"Not Found","status":"404"}'; echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    echo '{"id":7}' ;;
  "api $api/7/assets?per_page=100") cat "$HERE/files" ;;
  "api -X DELETE $api/assets/"*)
    jq -e --argjson id "${4##*/}" 'any(.id == $id)' "$HERE/files" >/dev/null || { echo "removes a file of another release" >&2; exit 1; }
    change --argjson id "${4##*/}" 'map(select(.id != $id))' ;;
  "release create warm-dependencies --repo Weftsh/weft --prerelease --latest=false "*) touch "$HERE/release" ;;
  "release upload warm-dependencies $HERE/"*" --repo Weftsh/weft")
    [ -e "$HERE/release" ] || { echo "release not found" >&2; exit 1; }
    name=$(basename "$4")
    jq -e --arg name "$name" 'all(.name != $name)' "$HERE/files" >/dev/null || { echo "the name is taken" >&2; exit 1; }
    change --arg name "$name" '. + [{id: 50, name: $name, state: "uploaded", created_at: "2026-12-24T00:00:00Z"}]' ;;
  *) echo "never to be asked: gh $*" >&2; exit 1 ;;
esac
GH
chmod +x "$HERE/gh"
export PATH="$HERE:$PATH"

fail() { echo "warm-publish_test: $1" >&2; exit 1; }
# `has [<id>:<name>:<state>:<day it was sent>]...`: the release is there, with these files.
has() {
  touch "$HERE/release"
  printf '%s\n' "$@" | jq -Rnc '[inputs | select(. != "") | split(":") |
    {id: (.[0] | tonumber), name: .[1], state: .[2], created_at: "2026-12-\(.[3])T00:00:00Z"}]' >"$HERE/files"
  : >"$HERE/asked"
}
ids() { jq -r 'map(.id) | join(" ")' "$HERE/files"; }
changes() { grep -cE '^release|-X' "$HERE/asked" || true; }
there() { "$here/warm-publish.sh" there new; }
up() { "$here/warm-publish.sh" up "$HERE/new" >"$HERE/said" 2>&1; }
echo packed >"$HERE/new"

# A whole file with this name is there.
has 1:other:uploaded:01 2:new:uploaded:02
[ "$(there)" = true ] || fail "it does not see the whole file"
up || fail "with the file there it failed: $(cat "$HERE/said")"
[ "$(ids) $(changes)" = "1 2 0" ] || fail "with the file there it changed something: $(cat "$HERE/asked")"

# One whose sending broke off does not count. It alone is removed, and then the new one is sent.
has 1:other:uploaded:01 2:new:starter:02 3:else:starter:03
[ "$(there)" = false ] || fail "a broken-off file counts as there"
up || fail "it does not get past a broken-off file: $(cat "$HERE/said")"
[ "$(ids)" = "1 3 50" ] || fail "after a broken-off file the release holds $(ids)"

# The newest three whole files stay, whatever order GitHub lists them in, and broken-off ones do not count.
has 4:c:uploaded:03 9:a:uploaded:01 6:x:starter:04 5:b:uploaded:02
up || fail "it failed with four whole files: $(cat "$HERE/said")"
[ "$(ids)" = "4 6 5 50" ] || fail "of a (the oldest), c, x (broken off), b and the new one it keeps $(ids)"

# No release yet: it is made, and nothing takes it for one of Weft's.
has && rm "$HERE/release"
[ "$(there)" = false ] || fail "with no release the file is there"
[ "$(changes)" = 0 ] || fail "asking whether the file is there made something"
up || fail "it does not make the release: $(cat "$HERE/said")"
[ "$(ids)" = 50 ] || fail "the new release holds $(ids)"
made=$(grep '^release create' "$HERE/asked")
[[ "$made" == *" --prerelease --latest=false "*"Not a release of Weft"* ]] || fail "the release does not say what it is: $made"
tag=$(cut -d' ' -f3 <<<"$made")
[[ "$tag" != v* ]] || fail "the tag $tag starts as a version's does"
[ "$(sh "$here/release-before.sh" newest v0.1.9 "$tag" v0.1.10)" = v0.1.10 ] || fail "$tag is taken for a release of Weft"
[ -z "$(sh "$here/release-before.sh" newest "$tag")" ] || fail "$tag alone is taken for a release of Weft"

# GitHub refuses a call: it fails there and names the call.
for call in tags/warm-dependencies '/7/assets?' 'DELETE repos/Weftsh/weft/releases/assets/2' 'release upload' \
  'DELETE repos/Weftsh/weft/releases/assets/1'; do
  has 1:a:uploaded:01 2:new:starter:02 3:b:uploaded:03 4:c:uploaded:04
  if REFUSES=$call up; then fail "GitHub refused '$call' and it succeeded"; fi
  grep -qF "::error::GitHub refused: gh " "$HERE/said" && grep -F "::error::" "$HERE/said" | grep -qF -- "$call" ||
    fail "GitHub refused '$call' and it says: $(cat "$HERE/said")"
  grep -qF -- "$call" <<<"$(tail -n 1 "$HERE/asked")" || fail "GitHub refused '$call' and it went on: $(cat "$HERE/asked")"
done
rm "$HERE/release"
if REFUSES='release create' up; then fail "GitHub refused to make the release and it succeeded"; fi
grep -q '::error::GitHub refused: gh release create' "$HERE/said" || fail "it says: $(cat "$HERE/said")"
if REFUSES=tags/ there >"$HERE/said" 2>/dev/null; then fail "GitHub did not say, and it said $(cat "$HERE/said")"; fi
echo "warm-publish_test: ok"
