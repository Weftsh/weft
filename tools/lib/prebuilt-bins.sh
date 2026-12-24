# Shared by the heavy-suite scripts: use release binaries from WEFT_BIN_DIR when a prep job built them
# once (decision 0208), otherwise build the named packages into CARGO_TARGET_DIR/release.
#
# Usage (from a suite script after ROOT and CARGO_TARGET_DIR are set):
#   # shellcheck source=tools/lib/prebuilt-bins.sh
#   . "$ROOT/tools/lib/prebuilt-bins.sh"
#   B=$(weft_release_bins weft-control-plane weft-agent weft-router weft)
# Optional extras (verified on the prebuilt path too): weft_release_bins --also weft-load -- weft-control-plane ...
weft_release_bins() {
  # `${also[@]+...}`: under `set -u`, bash before 4.4 (a Mac's is 3.2) takes an empty array for one that is not set.
  local also=() bins=()
  while [ $# -gt 0 ]; do
    case "$1" in
      --also) shift; also+=("$1"); shift ;;
      --) shift; break ;;
      *) bins+=("$1"); shift ;;
    esac
  done
  bins+=("$@")
  if [ -n "${WEFT_BIN_DIR:-}" ]; then
    local bin
    for bin in "${bins[@]}" ${also[@]+"${also[@]}"}; do
      [ -x "$WEFT_BIN_DIR/$bin" ] || {
        echo "WEFT_BIN_DIR=$WEFT_BIN_DIR is missing executable $bin" >&2
        return 1
      }
    done
    echo "using prebuilt binaries in $WEFT_BIN_DIR" >&2
    printf '%s\n' "$WEFT_BIN_DIR"
    return 0
  fi
  local packages=() p
  for p in "${bins[@]}" ${also[@]+"${also[@]}"}; do
    case "$p" in
      weft) packages+=(-p weft-cli) ;;
      weft-load) packages+=(-p weft-load) ;;
      *) packages+=(-p "$p") ;;
    esac
  done
  echo "building this tree as a release" >&2
  (cd "$ROOT" && cargo build --release --locked -q "${packages[@]}")
  printf '%s\n' "${CARGO_TARGET_DIR:-$ROOT/target}/release"
}
