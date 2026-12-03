#!/usr/bin/env bash
# Model-checks every TLA+ spec in specs/tla with TLC. Each `<Name>MC.cfg` beside its `<Name>MC.tla` must hold,
# and each `<Name>MC.must-fail.cfg` (the naive or previous version) must break an invariant or property, so a
# check that could never fail does not pass for proof. Adapted from Unslop's tools/check-specs.sh.
#
#   tools/check-specs.sh            (or: cargo xtask specs)
#
# Needs Java 11 or later (`JAVA=/path/to/java` to choose one). TLC is fetched once, at a pinned release, into a
# cache outside the repo, and refused unless its hash matches. Never pin a TLA+ pre-release: those are rebuilt
# nightly under the same name, so their hash changes. Deadlock checking is on: a state with no way on fails the
# run unless the spec says it is a place to rest.
set -euo pipefail
VERSION=1.7.4
SHA256=936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88
root=$(cd "$(dirname "$0")/.." && pwd)
specs="$root/specs/tla"
jar="${XDG_CACHE_HOME:-$HOME/.cache}/weft/tla2tools-$VERSION.jar"
java="${JAVA:-java}"

shopt -s nullglob
models=("$specs"/*MC.cfg)
if [ ${#models[@]} -eq 0 ]; then
  echo "no TLA+ models in specs/tla yet"
  exit 0
fi

if ! "$java" -version >/dev/null 2>&1; then
  echo "No Java: install one (Java 11 or later), or set JAVA." >&2
  exit 1
fi

sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
if [ ! -f "$jar" ] || [ "$(sha "$jar")" != "$SHA256" ]; then
  mkdir -p "$(dirname "$jar")"
  curl -fsSL -o "$jar.part" "https://github.com/tlaplus/tlaplus/releases/download/v$VERSION/tla2tools.jar"
  if [ "$(sha "$jar.part")" != "$SHA256" ]; then
    rm -f "$jar.part"
    echo "tla2tools.jar $VERSION is not the file it should be: refusing to run it." >&2
    exit 1
  fi
  mv "$jar.part" "$jar"
fi

# TLC writes state files beside the spec, so it works on a copy and nothing lands in the repo.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$specs"/*.tla "$specs"/*.cfg "$work"/
tlc() { (cd "$work" && "$java" -XX:+UseParallelGC -Xss4m -cp "$jar" tlc2.TLC -workers auto -cleanup "$@"); }

failed=0
for cfg in "$work"/*MC.cfg; do
  name=$(basename "$cfg" .cfg)
  if tlc -config "$name.cfg" "$name.tla" >"$work/$name.out" 2>&1 && grep -q "No error has been found" "$work/$name.out"; then
    states=$(grep -oE '[0-9,]+ distinct states found' "$work/$name.out" | tail -1 || true)
    echo "$name: holds ($states)"
  else
    echo "$name: FAILS" >&2
    grep -E "^Error|violated" "$work/$name.out" >&2 || true
    tail -60 "$work/$name.out" >&2
    failed=1
  fi
done

# A model may keep several naive versions: <Name>MC.must-fail.cfg, <Name>MC.must-fail-<what>.cfg, ...
for cfg in "$work"/*MC.must-fail*.cfg; do
  config=$(basename "$cfg" .cfg)
  name=${config%%.must-fail*}
  tlc -config "$config.cfg" "$name.tla" >"$work/$config.out" 2>&1 || true
  broken=$(grep -oE "Invariant [A-Za-z0-9_]+ is violated|Temporal properties were violated|Action property [A-Za-z0-9_]+ (.* )?is violated" "$work/$config.out" | head -1 || true)
  if [ -n "$broken" ]; then
    echo "$config: breaks, as it must ($broken)"
  else
    echo "$config: holds, but it must break: the check has lost its teeth" >&2
    tail -30 "$work/$config.out" >&2
    failed=1
  fi
done
exit "$failed"
