#!/bin/bash
# needs.sh: what a walk takes from the machine, looked at before anything is built or started.
#
#   needs.sh machine   whether it has a pasta new enough, runc, buildah and Postgres
#   needs.sh browser   whether the walk's own browser starts
#   needs.sh pasta     installs the pasta Weft's install puts on a server, by that install's own lines, as root
#
# The first two say all that is lacking, each with what mends it, and end in 2. tools/walk.sh asks both.
set -u
WALK=$(cd "$(dirname "$0")" && pwd); ROOT=$(cd "$WALK/../.." && pwd)
SINCE=crates/adapters/runc/src/network_version.rs
INSTALL=crates/application/src/install_pasta_keepalive.rs
# `pasta_says`, `pasta_keepalive_date` and `pasta_keeps_tcp_alive`, as a server's install has them.
if ! eval "$(sed -n '/pasta-keepalive: begin/,/pasta-keepalive: end/{/pasta-keepalive:/!p;}' "$ROOT/$INSTALL")" 2> /dev/null ||
  ! declare -F pasta_says pasta_keepalive_date pasta_keeps_tcp_alive > /dev/null; then
  echo "nothing walked: $INSTALL no longer has the install's lines on pasta between its two \`pasta-keepalive\` marks: put that right in tools/walk/needs.sh"
  exit 2
fi

case ${1:-} in
  machine)
    lacks=0
    lack() { echo "nothing walked: $*"; lacks=2; }
    here() { command -v "$1" > /dev/null; }
    for program in runc buildah; do here "$program" || lack "no $program on this path: sudo apt-get install -y $program"; done
    # As tools/e2e/up.sh finds the programs of the Postgres it starts.
    PGBIN=${WEFT_POSTGRES_BIN:-$(ls -d /usr/lib/postgresql/*/bin 2> /dev/null | sort -V | tail -1)}
    [ -x "$PGBIN/initdb" ] && [ -x "$PGBIN/pg_ctl" ] ||
      lack "no Postgres, no initdb and pg_ctl in ${PGBIN:-/usr/lib/postgresql}: sudo apt-get install -y postgresql, or name the folder they are in with WEFT_POSTGRES_BIN"
    # An agent replaces an old pasta itself, but cannot during a walk, whose own lies over it (own-view.sh).
    since=$(sed -n 's/^pub(crate) const SINCE: u32 = \([0-9]*\);$/\1/p' "$ROOT/$SINCE")
    mend="sudo tools/walk/needs.sh pasta"
    if [ -z "$since" ]; then lack "$SINCE no longer says the oldest pasta that will do on a line \`const SINCE\`: put that right in tools/walk/needs.sh"
    elif ! here pasta; then lack "no pasta on this path, which makes each app's network: $mend"
    else
      date=$(pasta_keepalive_date)
      [ "${date:-0}" -ge "$since" ] || lack "this machine has $(pasta_says), and Weft needs git$since or later (decision 0202): $mend"
    fi
    exit "$lacks" ;;
  browser)
    # shellcheck disable=SC2016
    why=$(node -e 'import(process.argv[1]).then(async ({ chromium, close }) => { await chromium(); await close(); })
      .catch((why) => { console.log(String(why.message).split("\n")[0]); process.exit(1); })' "$WALK/browser.mjs") && exit 0
    echo "nothing walked: the walk's browser does not start: $why"
    # shellcheck disable=SC2016
    echo 'Name one that does: sudo env "PATH=$PATH" CHROME_PATH=<a Chromium> tools/walk.sh. Or, in its place, PLAYWRIGHT_BROWSERS_PATH=<the folder Playwright keeps its own in>; and NODE_PATH=<the folder with a `playwright`> where that is what is not found.'
    exit 2 ;;
  pasta)
    . /etc/os-release
    command -v pasta > /dev/null || apt-get install -y -q passt || { apt-get update -q && apt-get install -y -q passt; } || exit 1
    pasta_keeps_tcp_alive "$ID:${VERSION_CODENAME:-}" "$(uname -m)" && pasta_says ;;
  *) sed -n '2,/^set/{/^set/d;s/^# \{0,1\}//;p;}' "$0"; exit 2 ;;
esac
