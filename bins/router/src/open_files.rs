//! How many files the router may have open at once (decision 0204). Every visitor takes one, and another to the app
//! they asked, so the 1,024 systemd gives a service that asks for no more are too few for a busy server.

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// The most the router asks for: as many as the agent, a build and an app may have.
const OPEN_FILES: u64 = 65_536;

/// Raises what this process may have open to [`OPEN_FILES`], or as near as its hard limit lets it, and how many that
/// is. At every start, so a server gets it with its next release, whatever its unit file says.
pub fn raise() -> std::io::Result<u64> {
    let now = getrlimit(Resource::Nofile);
    let Some(soft) = wanted(now.current, now.maximum) else { return Ok(limit()) };
    setrlimit(Resource::Nofile, Rlimit { current: Some(soft), maximum: now.maximum })?;
    Ok(soft)
}

/// How many this process may have open now.
pub(crate) fn limit() -> u64 {
    getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX)
}

/// The soft limit to ask for, when it is more than the one there is. No limit is `None`.
fn wanted(soft: Option<u64>, hard: Option<u64>) -> Option<u64> {
    let most = hard.map_or(OPEN_FILES, |hard| hard.min(OPEN_FILES));
    soft.filter(|soft| *soft < most).map(|_| most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_as_many_as_it_may_have_and_never_for_fewer_than_it_has() {
        assert_eq!(wanted(Some(1_024), Some(524_288)), Some(OPEN_FILES), "as systemd starts a service");
        assert_eq!(wanted(Some(1_024), None), Some(OPEN_FILES));
        assert_eq!(wanted(Some(1_024), Some(4_096)), Some(4_096), "all a locked-down server lets it");
        for enough in [Some(OPEN_FILES), Some(1_000_000), None] {
            assert_eq!(wanted(enough, None), None, "{enough:?}");
        }
    }

    #[test]
    fn has_what_it_asked_for_once_it_has_asked() {
        let raised = raise().unwrap();
        assert_eq!(limit(), raised);
        assert!(raised > 1_024, "{raised}");
    }
}
