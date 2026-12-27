#!/usr/bin/env bash
# Model-checks every TLA+ spec in specs/tla with TLC. Each `<Name>MC.cfg` beside its `<Name>MC.tla` must hold,
# and each `<Name>MC.must-fail.cfg` (the naive or previous version) must break an invariant or property, so a
# check that could never fail does not pass for proof. Adapted from Unslop's tools/check-specs.sh.
#
#   tools/check-specs.sh            (or: cargo xtask specs)
#   tools/check-specs.sh CloudLimitMC UptimeMC   (only these models, with their must-fail configs: what CI
#                                                 checks when only the specs they reach changed)
#   tools/check-specs.sh --drop CloudLimitMC [<folder>]   (each rule of CloudLimit.tla taken away once: which losses no
#                                                 claim notices, a list to read. tools/drop-rules/drop_rules.py.
#                                                 The folder is read in place of specs/tla: a small model of a
#                                                 test, or an older commit's. Every other run checks specs/tla, and no
#                                                 variable says otherwise: one left set would pass for the gate)
#   tools/check-specs.sh --part 2/5 [<model>...]   (of their configs only every fifth, from the second on: what each
#                                                 of CI's runners checks when this script changed)
#   WEFT_WRITE=1 tools/check-specs.sh AppMemoryMC   (writes the rows it prints, see below)
#
# A model whose step stands for one pure function prints what that step answers: `ACTION_CONSTRAINT Rows` in its
# `<Name>MC.cfg`, `<<"ROW", ...>>` in its output. Those rows must be the ones of `<Name>MC.rows`, which a test in
# weft-domain asks the function for (#1480).
#
# Configurations are checked side by side, one per processor (`TLC_JOBS=1` for one at a time), and reported in
# order. Needs Java 11 or later (`JAVA=/path/to/java` to choose one; a script there ends with `exec`, or it looks like a
# run that stands still, which is ended after `TLC_STILL` seconds, 60). TLC is fetched once, at a pinned release, into a
# cache outside the repo, and refused unless its hash matches. Never pin a TLA+ pre-release: those are rebuilt
# nightly under the same name, so their hash changes. Deadlock checking is on: a state with no way on fails the
# run unless the spec says it is a place to rest.
set -euo pipefail

# Ends a run of TLC that stands still: the process whose id is in the file $1, once it has used no whole second of
# processor time between two looks, $3 seconds apart, and says so with the file $2. TLC 1.7.4 can lose a wake-up: its main
# thread waits for a worker that waits already, for ever (#1377). A slow run is left alone: it uses the processor.
watch() {
  local before="" now pid
  trap 'kill "$!" 2>/dev/null; exit 0' TERM
  while :; do
    sleep "$3" &
    wait "$!"
    pid=$(cat "$1")
    now=$(ps -o time= -p "$pid") || return 0
    now=${now%%.*} # a Mac's has hundredths, and a JVM that waits uses a few
    if [ "$now" = "$before" ]; then
      touch "$2"
      kill -9 "$pid"
      return 0
    fi
    before=$now
  done
}

# One configuration checked, for the run below, which starts several at once: $2 the config, $3 the module. TLC's
# output and exit code go beside the config in the working copy, and each run keeps its own metadata folder, so two
# started in the same second never share one, and its own temp folder: TLC copies its standard modules (Naturals,
# FiniteSets) there, and two runs writing the same /tmp/Naturals.tla at once read it half written. Most runs are a JVM
# starting up for a model checked in seconds, so it starts light: one garbage collector thread, and the quick compiler
# alone (with 134 configs, 74 s where it took 91, and a quarter less processor time, with the same answers). The 684 of
# December 2026 take 16 minutes on four processors, SpreadsMC alone almost three, and 28 on a runner of GitHub's: CI
# divides them over several (`xtask/src/tlc.rs`).
#
# A run that stood still gave no answer, so it is started again, once: that hides none.
if [ "${1:-}" = "--one" ]; then
  cd "$WEFT_TLC_WORK"
  still=${TLC_STILL:-60}
  for _ in 1 2; do
    rm -rf "$2.still" "meta-$2"
    mkdir -p "tmp-$2"
    status=0
    : >"$2.pid"
    watch "$2.pid" "$2.still" "$still" </dev/null >/dev/null 2>&1 &
    watcher=$!
    # In the foreground, so that Ctrl-C ends it too; the shell that writes its process id becomes it. What this one says
    # of a run that was killed goes beside the output.
    {
      sh -c 'echo $$ >"$0"; exec "$@"' "$2.pid" \
        "$WEFT_TLC_JAVA" -XX:+UseSerialGC -XX:TieredStopAtLevel=1 -Xss4m -Djava.io.tmpdir="$WEFT_TLC_WORK/tmp-$2" \
        -cp "$WEFT_TLC_JAR" tlc2.TLC -workers 1 -cleanup -metadir "meta-$2" -config "$2.cfg" "$3.tla" >"$2.out" 2>&1 || status=$?
    } 2>>"$2.out"
    kill "$watcher" 2>/dev/null || true
    # One that ended by itself as the watcher looked has its answer.
    [ "$status" = 137 ] || rm -f "$2.still"
    [ -f "$2.still" ] || break
    echo "$2: TLC stood still for $still s and was ended" >&2
  done
  echo "$status" >"$2.code"
  exit 0
fi

VERSION=1.7.4
SHA256=936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88
root=$(cd "$(dirname "$0")/.." && pwd)
specs="$root/specs/tla"
jar="${XDG_CACHE_HOME:-$HOME/.cache}/weft/tla2tools-$VERSION.jar"
java="${JAVA:-java}"
nth=1 of=1
if [ "${1:-}" = "--part" ]; then
  if [[ ! "${2:-}" =~ ^[1-9][0-9]?/[1-9][0-9]?$ ]] || [ "${2%/*}" -gt "${2#*/}" ]; then
    echo "--part ${2:-}: want one like 1/2" >&2
    exit 2
  fi
  nth=${2%/*} of=${2#*/}
  shift 2
fi

if [ "${1:-}" = "--drop" ]; then
  if [ $# -lt 2 ] || [ $# -gt 3 ]; then
    echo "usage: tools/check-specs.sh --drop <Name>MC [<folder>]" >&2
    exit 2
  fi
  if [ $# -eq 3 ]; then specs=$3; fi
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
# This part's, dealt out one by one: the configs of one model, which take about as long as each other, stand side by side,
# and whole models left one runner with 13 minutes of work where another had 4.
at=0
mine=()
deal() {
  mine=()
  local cfg
  for cfg in "$@"; do
    at=$((at % of + 1))
    if [ "$at" = "$nth" ]; then mine+=("$cfg"); fi
  done
}
deal "${holds[@]}"
holds=(${mine[@]+"${mine[@]}"})
deal ${breaks[@]+"${breaks[@]}"}
breaks=(${mine[@]+"${mine[@]}"})
if [ $((${#holds[@]} + ${#breaks[@]})) -eq 0 ]; then
  echo "no config falls in part $nth/$of"
  exit 0
fi
# Every configuration at once, as many at a time as there are processors: each is a JVM of its own.
for cfg in ${holds[@]+"${holds[@]}"} ${breaks[@]+"${breaks[@]}"}; do
  config=$(basename "$cfg" .cfg)
  printf '%s %s\n' "$config" "${config%%.*}"
done | WEFT_TLC_WORK="$work" WEFT_TLC_JAVA="$java" WEFT_TLC_JAR="$jar" \
  xargs -P "${TLC_JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)}" -n 2 bash "$root/tools/check-specs.sh" --one

failed=0
# Whether the rows that the config $1 printed, each once, are those of its file. A row too long for one line of TLC's
# begins `<< "ROW"`: it is taken as it stands, and the test in weft-domain refuses it, so none is passed over.
rows_agree() {
  local file="$specs/$1.rows" printed="$work/$1.printed" kept="$work/$1.kept" what
  { grep -E '^<< ?"ROW"' "$work/$1.out" || true; } | LC_ALL=C sort -u >"$printed"
  if [ -n "${WEFT_WRITE:-}" ] && [ -s "$printed" ]; then
    if cmp -s "$printed" "$file"; then return 0; fi
    cp "$printed" "$file" || return 1
    echo "$1: wrote specs/tla/$1.rows"
    return 0
  fi
  if [ ! -f "$file" ]; then
    [ -s "$printed" ] || return 0
    : >"$kept"
    what="prints rows, and there is no specs/tla/$1.rows"
  else
    LC_ALL=C sort -u "$file" >"$kept"
    if [ ! -s "$printed" ]; then
      what="prints no rows, and there is a specs/tla/$1.rows"
    elif cmp -s "$kept" "$printed"; then
      return 0
    else
      what="its rows are not those of specs/tla/$1.rows"
    fi
  fi
  echo "$1: $what (- in the file, + printed):"
  LC_ALL=C comm -23 "$kept" "$printed" | sed 's/^/- /'
  LC_ALL=C comm -13 "$kept" "$printed" | sed 's/^/+ /'
  echo "read the step beside the function it stands for; when the model is right," \
    "\`WEFT_WRITE=1 tools/check-specs.sh $1\` writes the file, and the test in weft-domain says whether the code agrees"
  return 1
}
# Whether the last run of the config $1 stood still too: nothing is known of its model then.
no_answer() {
  [ -f "$work/$1.still" ] || return 1
  echo "$1: NO ANSWER: TLC stood still 2 times, which says nothing of the model" >&2
  failed=1
}
for cfg in ${holds[@]+"${holds[@]}"}; do
  name=$(basename "$cfg" .cfg)
  if no_answer "$name"; then continue; fi
  if [ "$(cat "$work/$name.code")" = 0 ] && grep -q "No error has been found" "$work/$name.out"; then
    states=$(grep -oE '[0-9,]+ distinct states found' "$work/$name.out" | tail -1 || true)
    echo "$name: holds ($states)"
    rows_agree "$name" >&2 || failed=1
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
  if no_answer "$config"; then continue; fi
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
