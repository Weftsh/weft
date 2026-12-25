# For tools/e2e/up.sh: whether the ports it is about to use are free, and who holds one that is not. A stand-in that finds
# its port taken ends with a word in its own log alone, and the stack then talks to another checkout's.
#
# Usage:
#   # shellcheck source=tools/lib/e2e-ports.sh
#   . "$ROOT/tools/lib/e2e-ports.sh"

# weft_e2e_held <port>/<tcp|udp>...: those that are held, one on a line. Found by taking each and letting go of it, as the
# stack would take it, so it needs no tool a machine may lack. Fails when it cannot tell.
weft_e2e_held() {
  node -e '
    for (const which of process.argv.slice(1)) {
      const [port, protocol] = which.split("/");
      const socket = protocol === "udp" ? require("dgram").createSocket("udp4") : require("net").createServer();
      socket.on("error", (error) => {
        if (error.code !== "EADDRINUSE") throw error;
        console.log(which);
      });
      const taken = () => socket.close();
      if (protocol === "udp") socket.bind(Number(port), "127.0.0.1", taken);
      else socket.listen(Number(port), "127.0.0.1", taken);
    }' "$@"
}

# weft_e2e_say_held <port>/<tcp|udp>...: a line for each, with the program that holds it and what to run.
weft_e2e_say_held() {
  local which pid first second program tree
  for which; do
    # The process ids alone go to its standard output.
    pid=$(fuser "$which" 2>/dev/null | tr -s ' ' '\n' | grep -m 1 '^[0-9]')
    if [ -z "$pid" ]; then
      echo "  $which: held, and \`fuser\` (of psmisc, as root) does not say by what. Next: tools/e2e/down.sh in the checkout whose stack is up"
      continue
    fi
    # No more than its first words: another program may have a secret after them.
    read -r first second _ < <(ps -o args= -p "$pid" 2>/dev/null)
    program=$first tree=
    case "$first $second" in
      /*/target/*/weft-*) tree=${first%/target/*} ;;
      "node /"*/tools/e2e/*.mjs) program=$second tree=${second%/tools/e2e/*} ;;
    esac
    if [ -x "$tree/tools/e2e/down.sh" ]; then
      echo "  $which: $program (pid $pid). Next: $tree/tools/e2e/down.sh"
    else
      echo "  $which: ${program:-a program that has just ended} (pid $pid). Next: stop that program"
    fi
  done
}
