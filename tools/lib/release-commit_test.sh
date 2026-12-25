#!/usr/bin/env bash
# release-commit.sh in a clone without trees, as the Release workflow's first job has one, of a repository made here with
# each kind of commit a release may be asked for. Needs no network. Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com

git init -q -b main "$tmp/origin"
cd "$tmp/origin"
git config uploadpack.allowFilter true
git config uploadpack.allowAnySHA1InWant true
# A commit on top of what is checked out, that writes a line in each file.
commit() {
  for file in "$@"; do mkdir -p "$(dirname "$file")"; echo "$RANDOM $file" >>"$file"; done
  git add -A && git commit -qm "$*" && git rev-parse HEAD
}
on() { git checkout -q -B "$1" "$2"; }
merge() { git merge -q --no-ff -m "Merge $1" "$1" && git rev-parse HEAD; }

old=$(commit CHANGELOG.md src/a.rs .github/workflows/release.yml)
on work main; inside=$(commit src/b.rs)
on main main; merged=$(merge work)
on release/v1.0.0 main; section=$(commit CHANGELOG.md)
on source main; source=$(commit CHANGELOG.md src/a.rs)
on workflow main; workflow=$(commit .github/workflows/release.yml)
on removed main; git rm -q src/b.rs; removed=$(commit CHANGELOG.md)
on renamed main; git mv CHANGELOG.md src/CHANGELOG.md; renamed=$(commit src/CHANGELOG.md)
on main "$merged"; newer=$(commit src/c.rs)
on release/v1.0.0 "$section"; caught_up=$(merge main)
on spoiled "$section"; git merge -q --no-ff --no-commit main 2>/dev/null; spoiled=$(commit src/c.rs)
git checkout -q --orphan alone; alone=$(commit CHANGELOG.md)
git checkout -q main
git tag -a -m "a tag has an id too" v0.9.0; tag=$(git rev-parse v0.9.0)

git clone -q --no-tags --single-branch --no-checkout --filter=tree:0 "file://$tmp/origin" "$tmp/clone"
cd "$tmp/clone"

fail() { printf 'release-commit_test: %s: %s\n%s\n' "$case" "$1" "$said" >&2; exit 1; }
asks() { code=0; said=$(bash "$here/release-commit.sh" "$@" 2>&1) || code=$?; }
takes() { # <case> <commit> [<main>, or any]
  case=$1
  asks "$2" "${3:-$newer}"
  [ "$code" = 0 ] || fail "it was refused"
}
refuses() { # <case> <commit> <main, or any> <what it says>...
  case=$1
  asks "$2" "$3"
  [ "$code" = 1 ] || fail "it ended in $code, not 1"
  shift 3
  for says in "$@"; do grep -qF -- "$says" <<<"$(grep '^::error::' <<<"$said")" || fail "it does not say: $says"; done
}

takes "main's newest commit" "$newer"
takes "an older commit of main" "$old"
takes "main's commit with the changelog's section on top" "$section"
takes "a merge of a newer main into it" "$caught_up"

refuses "a changed source file" "$source" "$newer" "$source" "$merged" ": src/a.rs"
refuses "a changed workflow file" "$workflow" "$newer" ": .github/workflows/release.yml"
refuses "a file taken away" "$removed" "$newer" ": src/b.rs"
refuses "the changelog moved" "$renamed" "$newer" ": src/CHANGELOG.md"
refuses "a merge of a newer main that changes one of its files" "$spoiled" "$newer" "$newer" ": src/c.rs"
refuses "a commit that is only inside a merged branch" "$inside" "$newer" "$inside is not on main" "$old" ": src/b.rs"
refuses "a commit that main got after the run was started" "$newer" "$merged" ": src/c.rs"
refuses "no history in common with main" "$alone" "$newer" "$alone" "holds no commit of main"

absent=1111111111111111111111111111111111111111
for main in "$newer" any; do
  refuses "no commit ($main)" "" "$main" "full id"
  refuses "a branch's name ($main)" release/v1.0.0 "$main" "release/v1.0.0 is not" "full id"
  refuses "a short id ($main)" "${newer:0:10}" "$main" "${newer:0:10} is not" "full id"
  refuses "two lines ($main)" "$newer"$'\n'"$newer" "$main" "full id"
  refuses "a commit nobody has ($main)" $absent "$main" "$absent"
  refuses "a tag's id ($main)" "$tag" "$main" "$tag"
done
for commit in "$source" "$inside" "$alone"; do takes "a rehearsal of any commit" "$commit" any; done

case="no word of what to compare it with"
asks "$newer"
[ "$code" != 0 ] || fail "it was taken"
case="a clone without main's history"
git clone -q --depth 1 "file://$tmp/origin" "$tmp/shallow"
cd "$tmp/shallow"
asks "$section" "$newer"
[ "$code" != 0 ] && grep -qF "too shallow" <<<"$said" || fail "it did not say that the clone is too shallow"
