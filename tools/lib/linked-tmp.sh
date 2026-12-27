#!/bin/sh
# TMPDIR is a link on purpose, as on a Mac, where /var leads to /private/var. git, cargo and node answer with the path
# without the link: compare a path after `canonicalize` (Rust), `realpath` (Python) or `fs.realpathSync` (node).
#
# nextest runs this before the tests of what people run on a Mac (`.config/nextest.toml`), so that a test or a tool that
# works only where that folder is no link fails on every machine, before the merge (issue 887).
set -eu

# Not `pwd -P`: `cargo xtask shake` finds what a run left running by the folder it gave it, as it wrote it.
tmp=$(cd "${TMPDIR:-/tmp}" && pwd)
# A folder for each run, so that no run can take another's link away.
dir=$(mktemp -d "$tmp/weft-XXXXXX")
mkdir "$dir/real"
ln -s real "$dir/link"
echo "TMPDIR=$dir/link" >> "$NEXTEST_ENV"
# On stderr: nextest's stdout may be JSON that a program reads.
echo "TMPDIR is a link on purpose, as on a Mac: compare a path after canonicalize, realpath or fs.realpathSync" >&2
