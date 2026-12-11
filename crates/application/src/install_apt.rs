//! The part of the install script that installs from the system's archive, shared word for word with self-host
//! (`install/self-host.sh`, held by the CLI's tests): the archive's indexes fetched again while a mirror is part way
//! through a sync, and the packages installed once another apt run lets go of the lock.

/// The functions every `apt-get` run of the install goes through: `archive_indexes`, then `archive_packages`.
pub(crate) const APT: &str = r#"# apt: begin
# The archive's indexes. A mirror part way through a sync serves some of them a moment apart, and apt-get says so
# ("Mirror sync in progress?"); a little later they agree. Tried five times over two minutes, then the install stops
# with apt's own words.
archive_indexes() {
  local try wait
  for try in 1 2 3 4 5; do
    apt-get update -qq && return 0
    [ "$try" -lt 5 ] || break
    case "$try" in 1) wait=10 ;; 2) wait=20 ;; 3) wait=40 ;; *) wait=60 ;; esac
    echo "the archive's indexes did not all download, so they are fetched again in $wait s" >&2
    sleep "$wait"
  done
  echo "the archive's indexes did not download after $try tries: apt-get says why above" >&2
  return 1
}
# The packages named, once the archive's indexes are in. apt-get waits up to five minutes for another apt or dpkg run
# to let go of the package lock (a fresh server often takes its first updates as Weft's install starts), where on its
# own it stops at once; and a download a mirror part way through a sync refuses is tried again with the indexes
# fetched afresh, three times in all, then the install stops with apt's own words.
archive_packages() {
  local try
  for try in 1 2 3; do
    apt-get install -y -qq -o DPkg::Lock::Timeout=300 "$@" >/dev/null && return 0
    [ "$try" -lt 3 ] || break
    echo "the packages did not all install, so they are tried again in 15 s, the archive's indexes fetched afresh" >&2
    sleep 15
    archive_indexes
  done
  echo "the packages did not install after $try tries: apt-get says why above" >&2
  return 1
}
# apt: end
"#;
