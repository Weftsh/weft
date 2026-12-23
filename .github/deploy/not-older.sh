#!/usr/bin/env bash
# Refuses to put a commit on weft-sh that is older than the one there: a run of CI from last week, run again, passes
# again, and would take its fixes back out (decision 0215). Usage: not-older.sh <the commit that is live, or nothing>
# It reads GITHUB_REPOSITORY, DEPLOY_SHA and GH_TOKEN.
set -euo pipefail

live=${1:-}
[[ "$live" =~ ^[0-9a-f]{40}$ ]] || {
  echo "::notice::weft-sh does not say which commit is live; deploying $DEPLOY_SHA"
  exit 0
}
for try in 1 2 3; do
  [ "$try" = 1 ] || sleep "${NOT_OLDER_EVERY:-5}"
  # gh fails for a commit that is not there and for no answer alike: what it printed says which.
  answer=$(gh api "repos/$GITHUB_REPOSITORY/compare/$live...$DEPLOY_SHA" 2> /dev/null) || true
  status=$(jq -r '.status // empty' <<< "$answer" 2> /dev/null) || true
  case $status in
    ahead | identical)
      echo "ok: $DEPLOY_SHA is not older than $live, which is live"
      exit 0
      ;;
    behind | diverged)
      echo "::error::$DEPLOY_SHA is older than $live, which is live: not deploying it. Deploy main's newest commit instead." >&2
      exit 1
      ;;
    404)
      echo "::warning::GitHub does not know $live, the commit that is live; deploying $DEPLOY_SHA"
      exit 0
      ;;
  esac
done
echo "::error::GitHub did not say whether $DEPLOY_SHA is older than $live, which is live: not deploying it." \
  "Run this deploy again" >&2
exit 1
