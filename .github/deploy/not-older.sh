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
case $(gh api "repos/$GITHUB_REPOSITORY/compare/$live...$DEPLOY_SHA" 2> /dev/null | jq -r '.status // empty') in
  ahead | identical) echo "ok: $DEPLOY_SHA is not older than $live, which is live" ;;
  behind | diverged)
    echo "::error::$DEPLOY_SHA is older than $live, which is live: not deploying it. Deploy main's newest commit instead." >&2
    exit 1
    ;;
  *) echo "::warning::GitHub does not know $live, the commit that is live; deploying $DEPLOY_SHA" ;;
esac
