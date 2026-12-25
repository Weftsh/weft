# Shared by tools/e2e/up.sh, down.sh, router.sh and route53.sh: stops the test stack's own programs, and never the shell
# that asked for it. `pkill -f` looks for its pattern anywhere in a command line, and an agent's shell is
# `bash -c "<all it was told to run>"`: one that names target/debug/weft-agent beside down.sh was ended by it, with
# nothing said but exit code 143. So each pattern here starts where the program's own command line does.
#
# Usage (after ROOT is set):
#   # shellcheck source=tools/lib/e2e-stop.sh
#   . "$ROOT/tools/lib/e2e-stop.sh"

# Weft's programs of this tree, whatever profile they were built with: all of them, or the one named (`router`). Fails when
# none was running.
weft_e2e_stop_programs() { pkill -f "^$ROOT/target/[^/ ]+/weft-${1:-}" 2>/dev/null; }

# Moto, which plays Route 53: a Python script, so its command line starts with the Python that runs it.
weft_e2e_stop_moto() { pkill -f "^[^ ]*python[^ ]* [^ ]*moto_server -H 127.0.0.1 -p 4705" 2>/dev/null; }

# Every stand-in up.sh may have started. The others in tools/e2e/ are started and stopped by hand.
weft_e2e_stop_stand_ins() {
  local name
  for name in github cloud vercel cloudflare stripe webrisk dns smtp acme far-database; do
    pkill -f "^node $ROOT/tools/e2e/$name.mjs" 2>/dev/null
  done
  weft_e2e_stop_moto
}
