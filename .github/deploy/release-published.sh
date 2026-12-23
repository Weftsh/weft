#!/usr/bin/env bash
# Refuses to deploy settings that name a release for the servers (WEFT_RELEASE_VERSION) which GitHub does not say is
# published: every server would be sent for what is not there (decision 0245). Settings that name none pass.
# Usage: release-published.sh <the settings>. It reads GITHUB_REPOSITORY and GH_TOKEN.
set -euo pipefail

conf=$1
# grep answers 1 when no line matches, and more when the file cannot be read.
line=$(grep -E '^[[:space:]]*WEFT_RELEASE_VERSION=' "$conf") || [ $? = 1 ]
[ -n "$line" ] || {
  echo "ok: no release is named in $conf; the servers run what they ran"
  exit 0
}
# The last one, without the spaces after it, as systemd reads the file.
version=$(tail -n 1 <<< "$line" | sed 's/^[[:space:]]*WEFT_RELEASE_VERSION=//; s/[[:space:]]*$//')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || {
  echo "::error::WEFT_RELEASE_VERSION in $conf is no version; not deploying" >&2
  exit 1
}

for try in 1 2 3; do
  [ "$try" = 1 ] || sleep "${RELEASE_PUBLISHED_EVERY:-5}"
  # gh fails for a release that is not there and for no answer alike: what it printed says which.
  answer=$(gh api "repos/$GITHUB_REPOSITORY/releases/tags/v$version" 2> /dev/null) || true
  state=$(jq -r --arg tag "v$version" 'if .status == "404" or .draft == true then "not published"
    elif .draft == false and .tag_name == $tag then "published" else empty end' <<< "$answer" 2> /dev/null) || true
  case $state in
    published)
      echo "ok: v$version, the release $conf names, is published"
      exit 0
      ;;
    "not published")
      echo "::error::v$version is not a published release of $GITHUB_REPOSITORY, and $conf names it: not deploying." \
        "Publish it first, or name one that is" >&2
      exit 1
      ;;
  esac
done
echo "::error::GitHub did not say whether v$version, the release $conf names, is published: not deploying." \
  "Run this deploy again" >&2
exit 1
