#!/usr/bin/env bash
# Model-checks every TLA+ spec in specs/tla with TLC. Each `<Name>MC.cfg` beside its `<Name>MC.tla` must hold,
# and each `<Name>MC.must-fail.cfg` (the naive or previous version) must break an invariant or property, so a
# check that could never fail does not pass for proof. Adapted from Unslop's tools/check-specs.sh.
#
#   tools/check-specs.sh            (or: cargo xtask specs)
#   tools/check-specs.sh CloudLimitMC UptimeMC   (only these models, with their must-fail configs: what CI
#                                                 checks when only the specs they reach changed)
#   tools/check-specs.sh --drop CloudLimitMC     (each rule of CloudLimit.tla taken away once: which losses no
#                                                 claim notices, a list to read. tools/drop-rules/drop_rules.py)
#
# Configurations are checked side by side, one per processor (`TLC_JOBS=1` for one at a time), and reported in
# order. Needs Java 11 or later (`JAVA=/path/to/java` to choose one). TLC is fetched once, at a pinned release, into a
# cache outside the repo, and refused unless its hash matches. Never pin a TLA+ pre-release: those are rebuilt
# nightly under the same name, so their hash changes. Deadlock checking is on: a state with no way on fails the
# run unless the spec says it is a place to rest.
set -euo pipefail

# One configuration checked, for the run below, which starts several at once: $2 the config, $3 the module. TLC's
# output and exit code go beside the config in the working copy, and each run keeps its own metadata folder, so two
# started in the same second never share one, and its own temp folder: TLC copies its standard modules (Naturals,
# FiniteSets) there, and two runs writing the same /tmp/Naturals.tla at once read it half written. Most runs are a JVM
# starting up for a model checked in a second, so it starts light: one garbage collector thread, and the quick
# compiler alone (every model: 74 s where it took 91, and a quarter less processor time, with the same 134 answers).
if [ "${1:-}" = "--one" ]; then
  cd "$WEFT_TLC_WORK"
  mkdir -p "tmp-$2"
  status=0
  "$WEFT_TLC_JAVA" -XX:+UseSerialGC -XX:TieredStopAtLevel=1 -Xss4m -Djava.io.tmpdir="$WEFT_TLC_WORK/tmp-$2" \
    -cp "$WEFT_TLC_JAR" tlc2.TLC -workers 1 -cleanup -metadir "meta-$2" -config "$2.cfg" "$3.tla" >"$2.out" 2>&1 || status=$?
  echo "$status" >"$2.code"
  exit 0
fi

VERSION=1.7.4
SHA256=936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88
root=$(cd "$(dirname "$0")/.." && pwd)
specs="${WEFT_SPECS:-$root/specs/tla}" # another folder: a small model of a test, or an older commit's
jar="${XDG_CACHE_HOME:-$HOME/.cache}/weft/tla2tools-$VERSION.jar"
java="${JAVA:-java}"

if [ "${1:-}" = "--drop" ] && [ $# -ne 2 ]; then
  echo "usage: tools/check-specs.sh --drop <Name>MC" >&2
  exit 2
fi

shopt -s nullglob
models=("$specs"/*MC.cfg)
if [ ${#models[@]} -eq 0 ] && [ "${1:-}" != "--drop" ]; then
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

if [ "${1:-}" = "--drop" ]; then
  WEFT_TLC_JAVA="$java" WEFT_TLC_JAR="$jar" exec python3 "$root/tools/drop-rules/drop_rules.py" "$specs" "$2"
fi

# TLC writes state files beside the spec, so it works on a copy and nothing lands in the repo.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$specs"/*.tla "$specs"/*.cfg "$work"/
holds=()
breaks=()
if [ $# -gt 0 ]; then
  for name in "$@"; do
    if [ ! -f "$specs/$name.cfg" ]; then
      echo "no model $name in specs/tla" >&2
      exit 1
    fi
    holds+=("$work/$name.cfg")
    for cfg in "$work/$name".must-fail*.cfg; do breaks+=("$cfg"); done
  done
else
  holds=("$work"/*MC.cfg)
  breaks=("$work"/*MC.must-fail*.cfg)
fi
# Every configuration at once, as many at a time as there are processors: each is a JVM of its own, and most of
# the time each takes is the JVM starting.
for cfg in "${holds[@]}" ${breaks[@]+"${breaks[@]}"}; do
  config=$(basename "$cfg" .cfg)
  printf '%s %s\n' "$config" "${config%%.*}"
done | WEFT_TLC_WORK="$work" WEFT_TLC_JAVA="$java" WEFT_TLC_JAR="$jar" \
  xargs -P "${TLC_JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)}" -n 2 bash "$root/tools/check-specs.sh" --one

failed=0
for cfg in "${holds[@]}"; do
  name=$(basename "$cfg" .cfg)
  if [ "$(cat "$work/$name.code")" = 0 ] && grep -q "No error has been found" "$work/$name.out"; then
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
for cfg in ${breaks[@]+"${breaks[@]}"}; do
  config=$(basename "$cfg" .cfg)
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
