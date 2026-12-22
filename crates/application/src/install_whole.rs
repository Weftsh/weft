//! How the install replaces a file of the server's (decision 0069). The agent starts from a script, settings, rules and
//! units that root writes: one a full disk or a stopped install left empty is an agent that never starts again.

/// What the rest of the script writes through, whose `agent_back` (`install_releases.rs`) removes what it was on.
/// `install/self-host.sh` has the same function, held by the CLI's tests, and `cargo xtask check` refuses a script that
/// writes in place.
pub(crate) const WHOLE: &str = r#"# whole: begin
# Puts what comes on standard input in the place of $1, with the mode $2 or else 0644: all of it, or else what was there
# stays.
whole() {
  writing="$1.new"
  if cat > "$writing" && chmod "${2:-0644}" "$writing" && mv -Tf "$writing" "$1"; then return 0; fi
  rm -f "$writing"
  echo "could not write $1" >&2
  return 1
}
# whole: end
"#;
