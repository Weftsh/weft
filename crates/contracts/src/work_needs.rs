//! What a build asks that its agent may be too old to know. An agent reads past a field it has never heard of, so one
//! handed such a build makes another app of the repository than the project asked for, and reports it built.

use weft_domain::{ProjectBuild, ServerReach};

use crate::{AgentHello, Work};

/// A release, by its three numbers.
type Release = [u64; 3];

/// Something a build asks that changes what is built, and the first release whose agents know it.
struct Need {
    what: &'static str,
    since: Release,
}

const DOCKERFILE_PATH: Need = Need { what: "the project's Dockerfile path", since: [0, 1, 2] };
const WORKER_ONLY: Need = Need { what: "a project that is a worker alone", since: [0, 1, 9] };

/// Why a server's agent is not handed some work. Its words need how the server is reached, as they end with what gets a
/// newer agent onto it, and that is not one command for every server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooNew {
    server: String,
    why: String,
}

impl TooNew {
    pub fn why(&self, reach: ServerReach) -> String {
        format!("{}: {}. Then deploy again", self.why, reach.newest_agent(&self.server))
    }
}

impl Work {
    /// Why the agent that called with `hello` is not handed this: it is of a release before something this asks, and
    /// would build without it and say nothing. An agent that says no release, or one nobody published (a source build's
    /// `0.0.x`), is taken to know everything.
    pub fn too_new_for(&self, hello: &AgentHello) -> Option<TooNew> {
        let too_new = |why| TooNew { server: hello.server.to_string(), why };
        if self.is_taken_alone() && !hello.takes_folders {
            return Some(too_new(format!(
                "{}'s agent is of a release that cannot take the build of a deployment made from a folder from the \
                 team's bucket",
                hello.server
            )));
        }
        let version = hello.version.as_deref()?;
        let agent = release(version)?;
        let need =
            self.needs().into_iter().filter(|need| agent < need.since).max_by_key(|need| need.since)?;
        let [major, minor, patch] = need.since;
        Some(too_new(format!(
            "{}'s agent is {version}, and {} needs {major}.{minor}.{patch}",
            hello.server, need.what
        )))
    }

    /// Whether this is a deployment with no commit, made from a folder, to be had again (decision 0096): its build is
    /// taken from the team's bucket or not at all, for a clone of its branch is not what was deployed.
    pub const fn is_taken_alone(&self) -> bool {
        matches!(self, Self::Build { again: true, commit: None, .. })
    }

    /// What this asks that an agent which does not know it would leave out. Every field is named, so one added to a
    /// build does not compile until somebody says what an agent from before it makes of it. One that makes another app
    /// of the repository is given an `AgentHello` flag, as `runs` is one, and refused here where the agent has not said
    /// it: which release first knows it cannot be known while it is written.
    fn needs(&self) -> Vec<Need> {
        let Self::Build {
            // Every agent knows these; a rebuild with no commit is refused above (`is_taken_alone`).
            project: _,
            revision: _,
            repo: _,
            branch: _,
            commit: _,
            env: _,
            root: _,
            production: _,
            pushed: _,
            token: _,
            toolchain: _,
            again: _,
            upload: _,
            urls: _,
            previous: _,
            github: _,
            related: _,
            // The same app, held to what every app of its environment gets (decision 0257).
            memory_mb: _,
            // Handed only to an agent that says it builds ahead.
            ahead: _,
            // One that must be built after all runs its release command again, as every agent before it did.
            built_ahead: _,
            build,
            worker_only,
        } = self
        else {
            // A run is handed only to an agent that says it runs them.
            return Vec::new();
        };
        let ProjectBuild {
            install_command: _,
            build_command: _,
            output_directory: _,
            dev_command: _,
            // Before 0.1.4: the repository's own Node, or 22, in place of the project's. The same app, or a build that
            // says which Node it wanted.
            node_version: _,
            dockerfile_path,
        } = &**build;
        let path = dockerfile_path.is_some().then_some(DOCKERFILE_PATH);
        path.into_iter().chain(worker_only.then_some(WORKER_ONLY)).collect()
    }
}

/// The release `version` names (`0.1.9`, `v0.2.0-rc.1`), if it is one that was published.
fn release(version: &str) -> Option<Release> {
    let numbers = version.trim_start_matches('v').split(['-', '+']).next()?;
    let numbers: Vec<u64> = numbers.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    match *numbers.as_slice() {
        [0, 0, _] => None,
        [major, minor, patch] => Some([major, minor, patch]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn work(asks: &Value) -> Work {
        let mut work = json!({"kind": "build", "project": "prj_1", "revision": "rev_1", "repo": "acme/shop", "branch": "main"});
        work.as_object_mut().unwrap().extend(asks.as_object().unwrap().clone());
        serde_json::from_value(work).unwrap()
    }

    fn refused(version: Option<&str>, asks: &Value) -> Option<String> {
        let hello = json!({"server": "srv_1", "version": version});
        let too_new = work(asks).too_new_for(&serde_json::from_value(hello).unwrap());
        too_new.map(|too_new| too_new.why(ServerReach::OverSsh))
    }

    #[test]
    fn refuses_a_build_that_asks_what_its_agent_is_too_old_to_know() {
        let path = json!({"build": {"dockerfile_path": "ci_cd/Dockerfile"}});
        let why = refused(Some("0.1.1"), &path).unwrap();
        assert!(
            why.starts_with("srv_1's agent is 0.1.1, and the project's Dockerfile path needs 0.1.2"),
            "{why}"
        );
        let worker = json!({"worker_only": true});
        for (asks, last_without, first_with) in [(&path, "0.1.1", "0.1.2"), (&worker, "0.1.8", "0.1.9")] {
            assert!(refused(Some(last_without), asks).is_some(), "{last_without} {asks}");
            // By its numbers: 0.1.10 is after 0.1.9.
            for knows in [first_with, "0.1.10", "v0.2.0-rc.1", "1.0.0"] {
                assert_eq!(refused(Some(knows), asks), None, "{knows} {asks}");
            }
        }
        let both = json!({"build": {"dockerfile_path": "ci_cd/Dockerfile"}, "worker_only": true});
        let why = refused(Some("0.1.0"), &both).unwrap();
        assert!(why.contains("0.1.9"), "the release that does all of it: {why}");
    }

    #[test]
    fn hands_a_folders_rebuild_only_to_an_agent_that_says_it_takes_one() {
        let (folder, commit) = (json!({"again": true}), json!({"again": true, "commit": "abc123"}));
        // Told by its word alone, whatever release it says: one from before would clone the branch.
        for version in [Some("0.1.12"), Some("9.0.0"), Some("0.0.0"), None] {
            let why = refused(version, &folder).unwrap();
            assert!(why.starts_with("srv_1's agent is of a release that cannot take"), "{why}");
            assert_eq!(refused(version, &commit), None, "it is built again from its commit");
            assert_eq!(refused(version, &json!({})), None, "the deploy itself, from its folder or a branch");
        }
        let hello = json!({"server": "srv_1", "version": "0.1.12", "takes_folders": true});
        assert_eq!(work(&folder).too_new_for(&serde_json::from_value(hello).unwrap()), None);
    }

    /// `weft servers install` refuses a server with no connection, so nobody is sent to it for one.
    #[test]
    fn says_what_gets_a_newer_agent_there_by_how_the_server_is_reached() {
        for asks in [json!({"worker_only": true}), json!({"again": true})] {
            let hello = serde_json::from_value(json!({"server": "srv_1", "version": "0.1.1"})).unwrap();
            let too_new = work(&asks).too_new_for(&hello).unwrap();
            for reach in [ServerReach::OverSsh, ServerReach::Unconnected] {
                let (why, advice) = (too_new.why(reach), reach.newest_agent("srv_1"));
                assert!(why.ends_with(&format!(": {advice}. Then deploy again")), "{why}");
            }
        }
    }

    #[test]
    fn hands_an_agent_of_any_release_a_build_that_asks_nothing_new() {
        let old = json!({"build": {"build_command": "make", "node_version": "20"}, "root": "web"});
        assert_eq!(refused(Some("0.1.0"), &old), None);
        let path = json!({"build": {"dockerfile_path": "ci_cd/Dockerfile"}});
        for unknown in [None, Some("0.0.1"), Some("0.0.0"), Some("unknown"), Some("0.1"), Some("")] {
            assert_eq!(refused(unknown, &path), None, "{unknown:?}");
        }
    }
}
