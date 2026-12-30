//! The script systemd runs before every start of a server's agent (decision 0069), which the install puts at
//! `/usr/local/lib/weft/agent-trial`. A release the agent took is on trial until it calls in (`trial` holds its
//! version, then how many times it has been started); started three times without calling in, it goes back to the
//! release before, so a release that will not start goes back without its own help, and the next claim says why
//! (`went-back`). A trial of a release that is not `current` is dropped: the agent notes the trial first, and the
//! power may go between the two. One that cannot be read counts for `current`, as in the agent (`Releases::on_trial`),
//! its starts from none. It never fails: a start it held back would leave the server with no agent at all.

pub(crate) const AGENT_TRIAL: &str = r#"#!/bin/sh
# Run by systemd before every start of Weft's agent (decision 0069). A release the agent took is on trial until it
# calls in; started three times without doing so, it goes back to the release before, and its next claim says why.
set -u
releases="${1:-/var/lib/weft/releases}"
trial="$releases/trial"
# One that is there and cannot be read may be the running release's: `current` counts as on trial, or nothing would
# take it back.
[ -f "$trial" ] || { [ -L "$trial" ] && [ ! -e "$trial" ]; } || exit 0
version="$(sed -n 1p "$trial")" || version="$(readlink "$releases/current")" || exit 0
if [ "$(readlink "$releases/current")" != "$version" ]; then
  # The power went after the trial was noted and before the release became current: it never ran.
  rm -f "$trial"
  exit 0
fi
starts="$(sed -n 2p "$trial")"
case "$starts" in ''|*[!0-9]*) starts=0 ;; esac
if [ "$starts" -lt 3 ]; then
  printf '%s\n%s\n' "$version" "$((starts + 1))" > "$trial.new" && mv -f "$trial.new" "$trial"
  exit 0
fi
previous="$(readlink "$releases/previous")" || previous=""
if [ -n "$previous" ]; then
  ln -sfn "$previous" "$releases/.current.new" && mv -Tf "$releases/.current.new" "$releases/current"
  rm -f "$releases/previous"
  echo "release $version was started three times and never called in: went back to $previous" >&2
else
  echo "release $version was started three times and never called in, and there is none to go back to" >&2
fi
rm -f "$trial"
printf '%s\n%s\n' "$version" "it was started three times and never called in" > "$releases/went-back"
exit 0
"#;

#[cfg(test)]
#[path = "agent_trial_tests.rs"]
mod tests;
