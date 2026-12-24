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
# The runner alone says that time is up (`SHOT_LIMIT`), and stops this then: ending here first, for any other reason than
# Chrome being gone, would tell its last line of log for why there is no picture.
ever=$((SECONDS + 86400))
part=
hear() { # <until, by SECONDS> <words>...: the first message that holds any of them, left in `heard`
  local until=$1 words
  while heard=; [ "$SECONDS" -lt "$until" ]; do
    IFS= read -r -d "" -t $((until - SECONDS)) heard <&5 || {
      # Chrome is gone, or time is up in the middle of a message: a picture of megabytes takes seconds to read, and
      # what came of it is kept for the next call.
      [ $? -gt 128 ] || exit 1
      part+=$heard
      continue
    }
    heard=$part$heard part=
    # A page that opens a dialog waits for whoever reads its events, and would never be drawn.
    [[ $heard != *"\"Page.javascriptDialogOpening\""* ]] ||
      in_page 0 Page.handleJavaScriptDialog "\"accept\":false"
    for words in "${@:2}"; do
      [[ $heard != *"$words"* ]] || return 0
    done
  done
  return 1
}
in_page() { ask "{\"id\":$1,\"sessionId\":\"$session\",\"method\":\"$2\",\"params\":{$3}}"; }

ask "{\"id\":1,\"method\":\"Target.createTarget\",\"params\":{\"url\":\"about:blank\",\"width\":1280,\"height\":800}}"
hear "$ever" "\"id\":1,"
target=${heard#*\"targetId\":\"}
ask "{\"id\":2,\"method\":\"Target.attachToTarget\",\"params\":{\"targetId\":\"${target%%\"*}\",\"flatten\":true}}"
hear "$ever" "\"id\":2,"
session=${heard#*\"sessionId\":\"} session=${session%%\"*}
# Each is answered before the next is asked: a page opened before its events are on loads unheard, and the empty page
# it takes the place of may still say that it has loaded.
in_page 3 Page.enable
hear "$ever" "\"id\":3,"
in_page 4 Page.navigate "\"url\":\"$url\""
# A page that has not loaded in ten seconds is drawn as far as it got.
until=$((SECONDS + 10))
hear "$until" "\"id\":4," && hear "$until" "\"Page.loadEventFired\""
# A picture asked of a page on its way to another (a redirect in the browser) is refused or never answered: it is asked
# again once that one has loaded, or after five seconds. Whichever answer comes first is the picture.
id=5 drawn="\"result\":{\"data\":\""
until [[ $heard == *"$drawn"* ]]; do
  [ "$id" -eq 5 ] || sleep 0.2
  in_page "$id" Page.captureScreenshot "\"format\":\"png\""
  hear $((SECONDS + 5)) "$drawn" "\"id\":$id,\"error\"" "\"Page.loadEventFired\""
  id=$((id + 1))
done
printf "%s" "$heard" | sed "s/.*\"data\":\"//;s/\".*//" | base64 -d > "$shot.part"
# Under its own name only once it is whole: Chrome may be stopped while it is written.
[ -s "$shot.part" ] && mv "$shot.part" "$shot"
