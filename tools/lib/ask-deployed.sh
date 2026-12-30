# Asks a router for an app that was just deployed, sourced by the scripts that do. A deployment reads `ready` before
# production moves to it, and the server takes the new routing table after that (specs/tla/GoingLive.tla): until then its
# router says that no app is deployed there, which says nothing of the app. As `serves` in tools/walk/lib.mjs does.
# Its test is ask-deployed_test.sh.

# <router's URL> <host> <file for the last answer's body> [<seconds>]: prints the last answer's status, 000 for none, and
# is true if an app gave it and it is under 500. While the router says there is no app it is asked again, for a minute.
weft_ask_deployed() {
  local by=$((SECONDS + ${4:-60})) code nowhere="No app is deployed at"
  while :; do
    # Emptied first: curl leaves the file as it was when nothing answers.
    : > "$3"
    code=$(curl -s --noproxy '*' --max-time 30 -o "$3" -w '%{http_code}' -H "Host: $2" "$1/") || code=000
    [ "$(head -c ${#nowhere} "$3" | tr -d '\0')" = "$nowhere" ] || break
    [ "$SECONDS" -lt "$by" ] || { echo "$code"; return 1; }
    sleep 0.5
  done
  echo "$code"
  [ "$code" -ge 200 ] && [ "$code" -lt 500 ]
}
