#!/bin/sh
# Whether a pull request's author may contribute (CLA.md, decision 0110): the repository's owners, members and
# collaborators may; anyone else once their GitHub login is a line of the signatures file, as the pull request has
# it. GitHub's logins are letters, digits and hyphens, and the same whatever their case.
# Usage: tools/cla-check.sh <login> <association> [signatures file]
set -eu
login=${1:-}
association=${2:-}
file=${3:-.github/cla-signatures.txt}
case $login in
  '' | *[!A-Za-z0-9-]*)
    echo "::error::the pull request's author ($login) is not a GitHub login this check can read"
    exit 1
    ;;
esac
case $association in
  OWNER | MEMBER | COLLABORATOR)
    echo "$login is one of the repository's own ($association): no signature needed"
    exit 0
    ;;
esac
if grep -v '^#' "$file" | tr -d ' \t\r' | grep -Fxiq -- "$login"; then
  echo "$login has signed CLA.md"
  exit 0
fi
echo "::error::$login has not signed CLA.md. To agree to it, add a line with your GitHub login, $login, to .github/cla-signatures.txt in this pull request (CONTRIBUTING.md)."
exit 1
