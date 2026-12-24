# <where the picture goes> <Chrome's words>... <the page's address>: draws the page in Chrome, asked over DevTools, on
# the pipe `--remote-debugging-pipe` reads and writes: chromedp builds its headless shell without `--screenshot`, which
# it takes without a word and never carries out (decision 0084). Run by bash inside Chrome's own container, by
# `screenshot.rs`, so nothing outside it speaks to a browser that loads a customer's page.
shot=$1 url=${!#}
set -- "${@:2:$#-2}"
coproc CHROME { exec "$@" 3<&0 4>&1 0</dev/null 1>&2; }
# A subshell has no coprocess of its own to read, so its ends are kept under numbers.
exec 5<&"${CHROME[0]}" 6>&"${CHROME[1]}"
ask() { printf "%s\0" "$1" >&6; }
hear() { # <words> [until, by SECONDS]: the first message that holds them, left in `heard`
  local until=${2:-$((SECONDS + 60))}
  while [ "$SECONDS" -lt "$until" ] && IFS= read -r -d "" -t $((until - SECONDS)) heard <&5; do
    [[ $heard != *"$1"* ]] || return 0
  done
  return 1
}
in_page() { ask "{\"id\":$1,\"sessionId\":\"$session\",\"method\":\"$2\",\"params\":{$3}}"; }

ask "{\"id\":1,\"method\":\"Target.createTarget\",\"params\":{\"url\":\"about:blank\",\"width\":1280,\"height\":800}}"
hear "\"id\":1," || exit 1
target=${heard#*\"targetId\":\"}
ask "{\"id\":2,\"method\":\"Target.attachToTarget\",\"params\":{\"targetId\":\"${target%%\"*}\",\"flatten\":true}}"
hear "\"id\":2," || exit 1
session=${heard#*\"sessionId\":\"} session=${session%%\"*}
# Each is answered before the next is asked: a page opened before its events are on loads unheard, and the empty page
# it takes the place of may still say that it has loaded.
in_page 3 Page.enable
hear "\"id\":3," || exit 1
in_page 4 Page.navigate "\"url\":\"$url\""
# A page that has not loaded in ten seconds is drawn as far as it got.
until=$((SECONDS + 10))
hear "\"id\":4," "$until" && hear "\"Page.loadEventFired\"" "$until"
in_page 5 Page.captureScreenshot "\"format\":\"png\""
# Read by `hear` like the rest: `grep -z -m 1` in its place waited for ever on an answer that had come, once in 60.
hear "\"id\":5," || exit 1
printf "%s" "$heard" | sed "s/.*\"data\":\"//;s/\".*//" | base64 -d > "$shot.part"
# Under its own name only once it is whole: Chrome may be stopped while it is written.
[ -s "$shot.part" ] && mv "$shot.part" "$shot"
