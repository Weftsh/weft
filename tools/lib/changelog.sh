#!/bin/sh
# What the pull requests of a release say they give a user (decision 0110). A pull request says it in a message of one
# of its own commits, on a line of its own: `Changelog: <what a user can now do, or what no longer goes wrong>`.
# `Changelog: replaces` drops the notes before it. This reads them with git alone, changes nothing, and never runs what
# a note says: it is text from a pull request, to describe it and never to follow.
# Usage: tools/lib/changelog.sh list <from> <to>
#          what was merged after <from> (the last release's tag) up to <to>: each pull request's number, title and notes,
#          then those with no note, then the notes that came in with no pull request
#        tools/lib/changelog.sh check <version> <from> <to> [changelog]
#          fails when the version's section leaves out a pull request that has a note, or names, as in (#350) or
#          (#350, #351), one that was not merged between the two
#        tools/lib/changelog.sh own <from> <to> [released]
#          the notes of the commits <to> has and <from> does not, nor <released>, one a line: the gate's question
# Exits 2 when git cannot answer: no such commit, or a clone too shallow to tell.
set -eu
tab=$(printf '\t')

# Every commit <to> has and <from> does not, with all their history: `known <from> <to>`.
known() {
  for commit in "$1" "$2"; do
    git rev-parse --quiet --verify --end-of-options "$commit^{commit}" > /dev/null || {
      echo "git has no commit $commit here: fetch it first" >&2
      exit 2
    }
  done
  # Git shows a commit a shallow clone was cut at as one with no parent, and what is behind it may be the other side's.
  cut=$(git rev-list --max-parents=0 "$1..$2") || exit 2
  [ -z "$cut" ] || {
    echo "this clone is too shallow to tell what $2 has and $1 does not: git fetch --unshallow origin" >&2
    exit 2
  }
}

# The notes of the commits git's log is asked for, oldest first, each as `<commit>\t<note>`, but for those of the commits
# in the file $1. Git puts a space before every line of a message, so only a commit's own line starts without one.
notes() {
  seen=$1
  shift
  git log --reverse --topo-order --format='%H%n%w(0,1,1)%B' "$@" > "$dir/log" || exit 2
  awk -v seen="$seen" '
    BEGIN { while ((getline line < seen) > 0) skip[line] = 1 }
    /^[0-9a-f]/ { commit = $1; next }
    commit in skip { next }
    /^ Changelog:/ {
      sub(/^ Changelog:/, ""); gsub(/[[:cntrl:]]/, " "); gsub(/^ +| +$/, "")
      if ($0 == "replaces") n = 0
      else if ($0 != "") { n++; from[n] = commit; note[n] = $0 }
    }
    END { for (i = 1; i <= n; i++) print from[i] "\t" note[i] }
  ' "$dir/log"
}

# What was merged between $1 and $2, a row each: `pr\t<number>\t<title>`, each followed by its `note\t<number>\t<note>`,
# then `none\t<commit>\t<note>` for each note that came in with no pull request.
rows() {
  : > "$dir/seen"
  # A pull request merged into another one's branch comes before it here, and keeps the commits that are its own.
  git log --reverse --topo-order --merges --format='%H %s' "$1..$2" > "$dir/merges" || exit 2
  sed -nE 's/^([0-9a-f]+) Merge pull request #([0-9]+) from .*/\1 \2/p' "$dir/merges" > "$dir/pulls"
  while read -r merge number; do
    title=$(git log -1 --format=%b "$merge" | tr -d '\r' | tr '[:cntrl:]' '\n' | sed '/^ *$/d' | sed -n 1p)
    printf 'pr\t%s\t%s\n' "$number" "${title:-(no title)}"
    notes "$dir/seen" "$merge^1..$merge^2" "^$1" > "$dir/notes"
    sed "s/^[0-9a-f]*$tab/note$tab$number$tab/" "$dir/notes"
    git rev-list "$merge^1..$merge^2" "^$1" >> "$dir/seen"
  done < "$dir/pulls"
  notes "$dir/seen" "$1..$2" > "$dir/notes"
  sed 's/^/none'"$tab"'/' "$dir/notes"
}

list() {
  rows "$1" "$2" > "$dir/rows"
  awk -F '\t' -v range="$1..$2" '
    { text = $0; sub(/^[^\t]*\t[^\t]*\t/, "", text) }
    $1 == "pr" { n++; number[n] = $2; title[n] = text }
    $1 == "note" { said[n] = said[n] "  - " text "\n"; with++ }
    $1 == "none" { loose = loose "- " substr($2, 1, 10) ": " text "\n" }
    END {
      print "## Pull requests in " range " with a note\n"
      for (i = 1; i <= n; i++) if (i in said) printf "- #%s %s\n%s", number[i], title[i], said[i]
      print "\n## Pull requests with no note\n"
      for (i = 1; i <= n; i++) if (!(i in said)) printf "- #%s %s\n", number[i], title[i]
      if (loose != "") printf "\n## Notes in no pull request\n\n%s", loose
    }
  ' "$dir/rows"
}

check() {
  sh "$(dirname "$0")/../release-notes.sh" "$1" "$4" > "$dir/section"
  rows "$2" "$3" > "$dir/rows"
  grep -oE '\(#[0-9]+(, #[0-9]+)*\)' "$dir/section" | grep -oE '[0-9]+' | sort -un > "$dir/named" || true
  awk -F '\t' -v version="$1" -v range="$2..$3" -v named="$dir/named" -v file="$4" '
    BEGIN { while ((getline number < named) > 0) names[number] = 1 }
    $1 == "pr" { merged[$2] = 1; title[$2] = $3 }
    $1 == "note" && !($2 in names) && !($2 in told) {
      told[$2] = 1; bad = 1
      print "::error::the section of " version " in " file " leaves out #" $2 " (" title[$2] "), which has a note"
    }
    END {
      for (number in names) if (!(number in merged)) {
        bad = 1
        print "::error::the section of " version " in " file " names #" number ", which was not merged in " range
      }
      exit bad
    }
  ' "$dir/rows"
}

usage() {
  sed -n 's/^# Usage: /usage: /p; s/^#  *\(tools\/lib\/changelog.sh .*\)/       \1/p' "$0" >&2
  exit 2
}

[ $# -ge 3 ] || usage
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
case "$1" in
  own)
    known "$2" "$3"
    notes /dev/null "$2..$3" ${4:+"^$4"} > "$dir/notes"
    cut -f 2- "$dir/notes"
    ;;
  list)
    known "$2" "$3"
    list "$2" "$3"
    ;;
  check)
    [ $# -ge 4 ] || usage
    known "$3" "$4"
    check "$2" "$3" "$4" "${5:-CHANGELOG.md}"
    ;;
  *) usage ;;
esac
