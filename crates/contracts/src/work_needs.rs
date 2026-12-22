//! What a build asks that its agent may be too old to know. An agent reads past a field it has never heard of, so one
//! handed such a build makes another app of the repository than the project asked for, and reports it built.

use weft_domain::ProjectBuild;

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

impl Work {
    /// Why the agent that called with `hello` is not handed this: it is of a release before something this asks, and
    /// would build without it and say nothing. An agent that says no release, or one nobody published (a source build's
    /// `0.0.x`), is taken to know everything.
    pub fn too_new_for(&self, hello: &AgentHello) -> Option<String> {
        let version = hello.version.as_deref()?;
        let agent = release(version)?;
        let need =
            self.needs().into_iter().filter(|need| agent < need.since).max_by_key(|need| need.since)?;
        let [major, minor, patch] = need.since;
        Some(format!(
            "{}'s agent is {version}, and {} needs {major}.{minor}.{patch}: install Weft on that server again, then deploy",
            hello.server, need.what
        ))
    }

    /// What this asks that an agent which does not know it would leave out. Every field is named, so one added to a
    /// build does not compile until somebody says what an agent from before it makes of it. One that makes another app
    /// of the repository is given an `AgentHello` flag, as `runs` is one, and refused here where the agent has not said
    /// it: which release first knows it cannot be known while it is written.
    fn needs(&self) -> Vec<Need> {
        let Self::Build {
            // Every agent knows these.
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
            // Handed only to an agent that says it builds ahead.
            ahead: _,
            // Before it: the release command of a deploy built ahead runs once more here, as it did (decision 0094).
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
        work(asks).too_new_for(&serde_json::from_value(hello).unwrap())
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
    fn hands_an_agent_of_any_release_a_build_that_asks_nothing_new() {
        let old = json!({"build": {"build_command": "make", "node_version": "20"}, "root": "web"});
        assert_eq!(refused(Some("0.1.0"), &old), None);
        let path = json!({"build": {"dockerfile_path": "ci_cd/Dockerfile"}});
        for unknown in [None, Some("0.0.1"), Some("0.0.0"), Some("unknown"), Some("0.1"), Some("")] {
            assert_eq!(refused(unknown, &path), None, "{unknown:?}");
        }
    }
}
