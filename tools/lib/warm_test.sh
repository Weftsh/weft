#!/usr/bin/env bash
# What tools/warm.sh promises, with stand-ins for the download and for `gh`: no network. For cargo-nextest it runs from a
# copy with no checkout around it, as a cloud environment's setup script may; for the dependencies from one in a checkout.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
fail() { echo "warm_test: $*" >&2; exit 1; }

# One release everywhere: gates.sh and warm.sh each hold their own copy, because each runs as one file alone.
pins() { grep -oE 'cargo-nextest [0-9.]+ +(x86_64|aarch64) +[0-9a-f]{64} [^ ]+\.tar\.gz' "$ROOT/$1"; }
[ "$(pins tools/warm.sh | wc -l)" = 2 ] || fail "warm.sh does not pin x86_64 and aarch64"
[ "$(pins tools/warm.sh)" = "$(pins tools/factory/gates.sh)" ] || fail "warm.sh and gates.sh pin different cargo-nextests"
release=$(pins tools/warm.sh | awk 'NR == 1 { print $2 }')

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir -p "$dir/stand-ins" "$dir/made" "$dir/tmp"

# A cargo-nextest that says it is the release given, and the archive GitHub serves with the pinned one in it.
nextest() { printf '#!/bin/sh\necho "cargo-nextest %s (0123abc 2026-12-14)"\n' "$1" >"$2" && chmod 755 "$2"; }
nextest "$release" "$dir/made/cargo-nextest"
tar -czf "$dir/archive" -C "$dir/made" cargo-nextest
cat >"$dir/stand-ins/curl" <<'CURL'
#!/usr/bin/env bash
echo "$*" >>"$FAKE/asked"
for address; do :; done
while [ "$1" != -o ]; do shift; done
[[ "$address" != */warm-dependencies/* ]] || exec "$FAKE/release" "${address##*/}" "$2"
[ ! -e "$FAKE/breaks-off" ] || { head -c 100 "$FAKE/archive" >"$2"; echo "curl: (18) transfer closed" >&2; exit 18; }
cp "$FAKE/archive" "$2"
CURL
printf '#!/bin/sh\n[ "$1" = -m ] && echo "${MACHINE:-x86_64}" || echo Linux\n' >"$dir/stand-ins/uname"
chmod +x "$dir/stand-ins/"*

sum=$(sha256sum "$dir/archive" | cut -d' ' -f1)
sed -E "s/[0-9a-f]{64}/$sum/" "$ROOT/tools/warm.sh" >"$dir/warm.sh"

# `warm <what its line on cargo-nextest says> [<name>=<value>...]`: always one line for it and one for the dependencies,
# always success, nothing left behind.
bin=$dir/home/.cargo/bin
warm() {
  local says=$1 out
  shift
  : >"$dir/asked"
  out=$(cd / && env -u CARGO_HOME FAKE="$dir" HOME="$dir/home" TMPDIR="$dir/tmp" PATH="$dir/stand-ins:/usr/bin:/bin" "$@" \
    bash "$dir/warm.sh" 2>&1) || fail "it failed: $out"
  [ "$(wc -l <<<"$out")" = 2 ] || fail "not two lines: $out"
  sed 1q <<<"$out" | grep -q -e "$says" || fail "it does not say '$says': $out"
  sed 1d <<<"$out" | grep -q 'no checkout' || fail "it does not say that there is no checkout: $out"
  [ -z "$(ls -A "$dir/tmp")" ] || fail "it left $(ls -A "$dir/tmp") in the temporary folder"
}
holds() {
  [ "$(ls -A "$1")" = cargo-nextest ] || fail "$1 holds $(ls -A "$1"), not cargo-nextest alone"
  grep -q " $2 " <<<"$("$1/cargo-nextest")" || fail "$1 does not hold $2"
}
nothing() { [ -z "$(ls -A "$bin" 2>/dev/null)" ] || fail "something was installed: $(ls -A "$bin")"; }

# Nothing is installed when it cannot be the pinned one.
touch "$dir/breaks-off"
warm 'could not be downloaded.*transfer closed'
nothing
rm "$dir/breaks-off"
warm 'no ready-made cargo-nextest .*riscv64' MACHINE=riscv64
nothing
[ ! -s "$dir/asked" ] || fail "it downloaded for a system it pins nothing for"
cp "$dir/archive" "$dir/good" && echo changed >>"$dir/archive"
warm 'checksum'
nothing
mkdir -p "$bin" && nextest 0.9.1 "$bin/cargo-nextest"
warm 'checksum'
holds "$bin" 0.9.1
mv "$dir/good" "$dir/archive"

# Another version is replaced; the pinned one is left alone, with no download.
warm "cargo-nextest $release is now"
holds "$bin" "$release"
grep -q "github.com/nextest-rs/nextest/releases/download/cargo-nextest-$release/.*x86_64" "$dir/asked" || fail "asked: $(cat "$dir/asked")"
before=$(stat -c '%i %y' "$bin/cargo-nextest")
warm "cargo-nextest $release is already"
[ ! -s "$dir/asked" ] || fail "the second run downloaded"
[ "$(stat -c '%i %y' "$bin/cargo-nextest")" = "$before" ] || fail "the second run changed the binary"

# From nothing, and in the folder CARGO_HOME names.
warm "cargo-nextest $release is now" CARGO_HOME="$dir/other"
holds "$dir/other/bin" "$release"

# Cargo takes the first on the PATH when its own folder is on it, and its own folder first when it is not.
mkdir "$dir/early" && nextest 0.9.1 "$dir/early/cargo-nextest"
warm "is already in $bin" PATH="$dir/early:$dir/stand-ins:/usr/bin:/bin"
holds "$dir/early" 0.9.1
warm "is now in $dir/early" PATH="$dir/early:$dir/stand-ins:/usr/bin:/bin:$bin"
holds "$dir/early" "$release"

# No place to put it.
touch "$dir/file"
warm 'could not be installed' CARGO_HOME="$dir/file"

# The dependencies, in a checkout. The pinned cargo-nextest is there by now.
tree=$dir/tree half=$dir/tree/target.warm
mkdir -p "$tree/tools/lib" "$tree/.cargo" "$dir/made/target/debug" "$dir/up"
cp "$dir/warm.sh" "$tree/tools/warm.sh"
cp "$ROOT/tools/lib/warm-name.sh" "$ROOT/tools/lib/sigstore-trusted-root.jsonl" "$tree/tools/lib/"
touch "$tree/rust-toolchain.toml" "$tree/.cargo/config.toml" "$tree/Cargo.lock" "$tree/Cargo.toml"
git -C "$tree" init -q && git -C "$tree" add .
name=$(PATH="$dir/stand-ins:$PATH" "$tree/tools/lib/warm-name.sh")
seq 100000 >"$dir/made/target/debug/compiled"
tar -czf "$dir/whole" -C "$dir/made" target

# The release `warm-dependencies`: `up` holds its files, and `goes` says what becomes of the archive while it is downloaded.
# Of its bundle `bundle-goes` says it, while there is one.
cat >"$dir/release" <<'RELEASE'
#!/usr/bin/env bash
missing() { echo "curl: (22) The requested URL returned error: 404" >&2; exit 22; }
[ -e "$FAKE/up/$1" ] || missing
[[ "$1" != *.jsonl ]] || case $(cat "$FAKE/bundle-goes" 2>/dev/null) in
  "") cp "$FAKE/up/$1" "$2"; exit ;;
  short) head -c 20 "$FAKE/up/$1" >"$2"; exit ;;
  unreachable) echo "curl: (7) Failed to connect to github.com port 443" >&2; exit 7 ;;
  slow) exit 124 ;; # as `timeout` ends when it stopped curl
esac
case $(cat "$FAKE/goes") in
  whole | half-unpacked | signalled | built) cp "$FAKE/up/$1" "$2" ;;
  short) head -c 9000 "$FAKE/up/$1" >"$2" ;;
  removed) head -c 9000 "$FAKE/up/$1" >"$2"; rm "$FAKE/up/$1"; echo "curl: (18) transfer closed" >&2; exit 18 ;;
  stopped) head -c 9000 "$FAKE/up/$1" >"$2"; kill -KILL -- "-$(cat "$FAKE/group")" ;;
  # The run alone is stopped, which is what started `timeout`, and the download goes on until `goes` says otherwise.
  alone)
    head -c 9000 "$FAKE/up/$1" >"$2"
    kill -KILL "$(ps -o ppid= -p "$PPID" | tr -d ' ')"
    for _ in {1..1200}; do [ "$(cat "$FAKE/goes")" = alone ] || break; sleep 0.05; done ;;
esac
RELEASE
# `gh` with no login, and GitHub's API out of reach: it can only check a file, with the trusted root and the bundle it is
# given, and it holds the file to its signer and its branch only when it is told them. The bundle has a line for each
# attestation: digest, workflow, branch.
cat >"$dir/stand-ins/gh" <<'GH'
#!/usr/bin/env bash
echo "gh $*" >>"$FAKE/asked"
case "$1 $2" in
  "api "*) echo "To get started with GitHub CLI, please run:  gh auth login" >&2; exit 4 ;;
  "attestation verify")
    digest=$(sha256sum "$3" | cut -d' ' -f1) by='[^ ]*' ref='[^ ]*' repo='' bundle='' root=''
    shift 3
    while [ $# -gt 0 ]; do
      case $1 in
        --repo) repo=$2 ;; --bundle) bundle=$2 ;; --custom-trusted-root) root=$2 ;;
        --signer-workflow) by=$2 ;; --source-ref) ref=$2 ;;
        *) echo "never to be asked: $1" >&2; exit 1 ;;
      esac
      shift 2
    done
    [[ "$bundle" == *.jsonl ]] || { echo "Error: bundle file extension not supported" >&2; exit 1; }
    [ "$repo" = Weftsh/weft ] && grep -q '"certificateAuthorities"' "$root" || { echo "Error: refused host" >&2; exit 1; }
    grep -qx "$digest $by $ref" "$bundle" || { echo "Error: expected another signer or branch" >&2; exit 1; } ;;
  *) echo "never to be asked: gh $*" >&2; exit 1 ;;
esac
GH
# Only what unpacks the dependencies is told of. When `goes` says so, it is stopped in the middle, or a build makes a
# `target` meanwhile.
cat >"$dir/stand-ins/tar" <<'TAR'
#!/usr/bin/env bash
echo "tar $*" >>"$FAKE/asked"
PATH=/usr/bin:/bin tar "$@" || exit
case $(cat "$FAKE/goes") in
  half-unpacked) kill -KILL -- "-$(cat "$FAKE/group")" ;;
  built) mkdir "$FAKE/tree/target" && touch "$FAKE/tree/target/ours" ;;
esac
TAR
# A signal comes while the dependencies are renamed onto `target`, and what it sets off has time to happen first.
cat >"$dir/stand-ins/mv" <<'MV'
#!/usr/bin/env bash
[ "$(cat "$FAKE/goes" 2>/dev/null)" != signalled ] || { kill -TERM "$PPID"; sleep 0.3; }
PATH=/usr/bin:/bin exec mv "$@"
MV
chmod +x "$dir/release" "$dir/stand-ins/"*

ours=Weftsh/weft/.github/workflows/warm.yml main=refs/heads/main
# Where the bundle lies beside its archive, as warm-publish.sh sends it.
grep -qF 'send "$file.jsonl"' "$ROOT/tools/lib/warm-publish.sh" || fail "warm-publish.sh sends the bundle under another name"
# `up <workflow> <branch> [<file>]`: the archive is in the release, whole, with a bundle that attests it, or `file`, so;
# with no arguments, without a bundle.
up() {
  cp "$dir/whole" "$dir/up/$name" && echo whole >"$dir/goes" && rm -f "$dir/up/$name.jsonl" "$dir/bundle-goes"
  [ $# = 0 ] || echo "$(sha256sum "${3:-$dir/whole}" | cut -d' ' -f1) $1 $2" >"$dir/up/$name.jsonl"
}
# `timeout` gives it a process group of its own, `group`, which a stand-in can stop as a whole.
run() {
  : >"$dir/asked"
  (cd / && env -u CARGO_HOME FAKE="$dir" HOME="$dir/home" TMPDIR="$dir/tmp" PATH="$dir/stand-ins:${TOOLS:-/usr/bin:/bin}" \
    bash -c 'echo $$ >"$FAKE/group"; exec timeout 60 bash "$0"' "$tree/tools/warm.sh" 2>&1)
}
# `deps <what its line on the dependencies says>`: one line, success, and nothing beside `target`.
deps() {
  local out
  out=$(run) || fail "it failed: $out"
  [ "$(wc -l <<<"$out")" = 2 ] || fail "not two lines: $out"
  sed 1d <<<"$out" | grep -q -e "$1" || fail "it does not say '$1': $out"
  [ ! -e "$half" ] || fail "it left $(ls -A "$half") beside target"
}
refused() {
  deps "$1"
  [ ! -e "$tree/target" ] || fail "there is a target after '$1'"
  ! grep -q ^tar "$dir/asked" || fail "it unpacked before '$1'"
}
stopped() {
  local out
  echo "$1" >"$dir/goes"
  # Without what bash says of a program that was killed.
  ! out=$(run 2>/dev/null) || fail "$1: it was not stopped: $out"
  [ -n "$(ls -A "$half")" ] || fail "$1: it was stopped before it had begun"
  [ ! -e "$tree/target" ] || fail "$1: a half-unpacked target is there"
  [ -z "$(git -C "$tree" status --porcelain | grep -v '^A ')" ] || fail "$1: git would add what it left"
}
is_warm() {
  cmp -s "$dir/made/target/debug/compiled" "$tree/target/debug/compiled" || fail "target is not what main compiled"
}

# A session of specs/tla/WarmDependencies.tla: `Look` finds no file, and `Download` one that is cut short or that goes.
refused "main has no compiled dependencies .*$name"
up "$ours" "$main" && echo short >"$dir/goes"
refused 'refused, it is not known to be made'
up "$ours" "$main" && echo removed >"$dir/goes"
refused 'could not be downloaded.*transfer closed'

# Whole, but its bundle is missing, out of reach, too slow, cut short, or of another archive.
up
refused 'refused, no attestation.*curl: (22).* 404'
up "$ours" "$main" && echo unreachable >"$dir/bundle-goes"
refused 'refused, no attestation.*curl: (7) Failed to connect'
up "$ours" "$main" && echo slow >"$dir/bundle-goes"
refused 'refused, no attestation.*15 seconds were not enough'
up "$ours" "$main" && echo short >"$dir/bundle-goes"
refused 'refused, it is not known to be made'
up "$ours" "$main" "$dir/archive"
refused 'refused, it is not known to be made'

# Whole, but not known to be made by warm.yml on main.
up "$ours" refs/heads/claude/another
refused 'refused.*another signer or branch'
up Weftsh/weft/.github/workflows/release.yml "$main"
refused 'refused.*another signer or branch'

# Stopped in the middle, and the next one clears that away, whatever becomes of it.
up "$ours" "$main"
stopped stopped
stopped half-unpacked
rm "$dir/up/$name" "$dir/up/$name.jsonl"
refused 'main has no compiled dependencies'
up "$ours" "$main"
stopped half-unpacked
echo whole >"$dir/goes"

# From here on what runs share in one checkout: specs/tla/WarmCheckout.tla.
# While another run is at it, its folder is left alone.
another_run() {
  local out
  out=$(run) || fail "it failed: $out"
  # Its own line: of a run that was killed, bash prints the code, these words included.
  grep -q '^warm: another run' <<<"$out" || fail "it does not say that another run is at it: $out"
}
exec 8<"$tree" && flock 8
another_run
[ -d "$half/target" ] && [ ! -e "$tree/target" ] || fail "it touched what another run unpacks"
exec 8<&-

# So it is while a download goes on whose run was stopped without it.
echo alone >"$dir/goes"
run >"$dir/said" 2>&1 || fail "it failed: $(cat "$dir/said")"
another_run
[ -e "$half/archive" ] && [ ! -e "$tree/target" ] || fail "it touched what a stopped run still downloads"
echo whole >"$dir/goes"
flock -w 60 "$tree" true || fail "the download did not end"

# With no `flock`, as on a Mac, it says so and not that another run is at it.
mkdir "$dir/no-flock" && ln -s /usr/bin/* "$dir/no-flock/" && rm "$dir/no-flock/flock"
out=$(TOOLS=$dir/no-flock run) || fail "it failed: $out"
[ "$(wc -l <<<"$out")" = 2 ] && sed 1d <<<"$out" | grep -q 'no flock here' || fail "it does not say that there is no flock: $out"
[ ! -e "$tree/target" ] && [ ! -s "$dir/asked" ] || fail "it went on without a lock"

# With no login and no API, which nothing asks for.
deps "main's compiled dependencies are now in $tree/target"
is_warm
! grep -E '^gh api|api\.github\.com' "$dir/asked" || fail "it asked GitHub's API"

# A signal that comes while it renames finds it too late to stop: `rm` would take a part of what is renamed.
rm -r "$tree/target" && echo signalled >"$dir/goes"
deps "main's compiled dependencies are now in $tree/target"
is_warm
echo whole >"$dir/goes"

# One that a build made meanwhile stays as it is.
rm -r "$tree/target" && echo built >"$dir/goes"
deps 'could not be unpacked'
[ "$(ls -A "$tree/target")" = ours ] || fail "it changed the target that a build made: $(ls -A "$tree/target")"
echo whole >"$dir/goes"

# A `target` that comes just before the run has the lock counts as there. Only this once `flock` is not the real one.
printf '#!/bin/sh\nmkdir "%s"\nexec /usr/bin/flock "$@"\n' "$tree/target" >"$dir/stand-ins/flock"
chmod +x "$dir/stand-ins/flock" && rm -r "$tree/target"
deps 'is there already'
[ ! -s "$dir/asked" ] || fail "it asked for what is there: $(cat "$dir/asked")"
rm -r "$dir/stand-ins/flock" "$tree/target"
deps "main's compiled dependencies are now in $tree/target"

# What a run left that was stopped after the rename is cleared away, though `target` is there.
mkdir "$half" && touch "$half/archive"
deps 'is there already'
is_warm

# What is there is left alone, with nothing asked: the second run, and a target of the session's own.
deps 'is there already'
is_warm
[ ! -s "$dir/asked" ] || fail "the second run asked: $(cat "$dir/asked")"
rm -r "$tree/target" && mkdir "$tree/target"
deps 'is there already'
[ -z "$(ls -A "$tree/target")" ] && [ ! -s "$dir/asked" ] || fail "it did not leave the target that was there alone"

echo "warm_test: ok"
