# Shared by tools/e2e/route53.sh and tools/chaos-test.sh: where moto is, which stands in for AWS. In a virtualenv of its
# own, never in the system's Python: there pip stops at a package the system installed ("Cannot uninstall blinker 1.7.0,
# RECORD file not found"), when it has already replaced others.
#
# Usage (after ROOT is set):
#   # shellcheck source=tools/lib/moto.sh
#   . "$ROOT/tools/lib/moto.sh"

# Moto's server: the one MOTO_SERVER names, else the virtualenv's, else the one on PATH. Fails when there is none, and
# says how to install it.
weft_moto_server() {
  local venv=$HOME/.cache/weft-moto/bin/moto_server
  if [ -n "${MOTO_SERVER:-}" ]; then
    command -v "$MOTO_SERVER" && return
    echo "MOTO_SERVER is $MOTO_SERVER, which is no program: unset it, or name moto's server" >&2
    return 1
  fi
  if [ -x "$venv" ]; then echo "$venv"; return; fi
  command -v moto_server && return
  # The version heavy.yml pins: moto_test.sh holds the two together.
  echo "moto's server is not installed: python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'" >&2
  return 1
}

# The Python that <server> belongs to, which has boto3 too: the one its first line names, else the one beside it.
weft_moto_python() {
  local python
  python=$(sed -n '1s|^#! *\(/[^ ]*python[^ ]*\).*|\1|p' "$1")
  if [ -x "$python" ]; then echo "$python"; else echo "$(dirname "$1")/python3"; fi
}
