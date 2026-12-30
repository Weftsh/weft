use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
use weft_testkit::TempDir;

use crate::Agent;
use crate::claimed::tests::config;
use crate::kept_file::tests::unreadable;

/// Each file an agent takes over from, as the one before it wrote it.
const LEFT: [(&str, &str); 6] = [
    (
        "apps.json",
        r#"{"listening":{"prj_1.rev_1.web":["prj_1/rev_1",4001]},"sent":{"prj_1.rev_1.web":12},"replicas":{}}"#,
    ),
    ("frozen.json", r#"["prj_1/rev_2"]"#),
    ("filled-disk.json", r#"["prj_1/rev_3"]"#),
    ("callers.json", r#"{"ports":[{"port":4101,"revision":"rev_1"}],"services":[]}"#),
    ("service-ports.json", r#"{"ports":{"svc_db":4201}}"#),
    ("service-ports-given.json", r#"{"ports":{"svc_db":4201,"svc_stopped":4202}}"#),
];

/// What the router was last sent: nothing listens on it, so an agent that goes on takes it out.
const UPSTREAMS: &str = r#"{"generation":7,"upstreams":{"prj_1/rev_1":["127.0.0.1:1"]}}"#;

fn left(name: &str) -> TempDir {
    let data = TempDir::new(name);
    for (file, holds) in LEFT.into_iter().chain([("upstreams.json", UPSTREAMS)]) {
        std::fs::write(data.path().join(file), holds).unwrap();
    }
    data
}

/// Everything in `data`: each file's name, and what it holds where it can be read.
fn all_of(data: &Path) -> BTreeMap<String, Option<String>> {
    let entries = std::fs::read_dir(data).unwrap().map(Result::unwrap);
    entries.map(|e| (e.file_name().into_string().unwrap(), std::fs::read_to_string(e.path()).ok())).collect()
}

fn next_agent(data: &TempDir) -> std::io::Result<Agent> {
    let source = Box::new(FixtureSource::new("acme/shop", &[]));
    let runner = Box::new(ScriptedRunner::default());
    Agent::new(config(data, "http://127.0.0.1:1"), source, runner, Box::new(MemoryRuntime::default()))
}

#[test]
fn an_agent_does_not_start_and_changes_nothing_while_a_file_it_takes_over_from_cannot_be_read() {
    for (file, _) in LEFT {
        let data = left("agent-left-unreadable");
        let path = data.path().join(file);
        unreadable(&path);
        let before = all_of(data.path());
        let refused = Agent::standard(config(&data, "http://127.0.0.1:1"));
        let said = refused.expect_err(&format!("it started without {file}")).to_string();
        // The folder a runtime keeps its processes in would be there too.
        assert_eq!(all_of(data.path()), before, "{file}");
        assert_eq!(std::fs::read_link(&path).unwrap(), path, "{file} is as it was");
        let reason = std::fs::read(&path).unwrap_err().to_string();
        for words in [path.to_str().unwrap(), &reason, "mend the file, or remove it"] {
            assert!(said.contains(words), "{file}: `{words}` is not in: {said}");
        }
    }
}

#[test]
fn once_the_files_can_be_read_again_the_next_agent_takes_over_all_they_say() {
    let data = left("agent-left-mended");
    for (file, holds) in LEFT {
        let path = data.path().join(file);
        unreadable(&path);
        assert!(next_agent(&data).is_err(), "it started without {file}");
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, holds).unwrap();
    }
    let apps = next_agent(&data).unwrap().apps;
    let web = "prj_1.rev_1.web".to_owned();
    assert_eq!(*apps.listening(), BTreeMap::from([(web.clone(), ("prj_1/rev_1".to_owned(), 4001))]));
    assert_eq!(*apps.sent.lock().unwrap(), BTreeMap::from([(web, 12)]));
    assert_eq!(apps.frozen.list(), ["prj_1/rev_2"]);
    assert_eq!(apps.filled.list(), ["prj_1/rev_3"]);
    assert_eq!(apps.callers.ports(), BTreeSet::from([4101]));
    assert_eq!(apps.services.all(), BTreeSet::from([4201, 4202]));
}

#[test]
fn a_file_that_is_missing_or_does_not_parse_says_nothing_and_stops_no_agent() {
    let data = TempDir::new("agent-left-nothing");
    for holds in [None, Some("{\"tor")] {
        if let Some(torn) = holds {
            LEFT.iter().for_each(|(file, _)| std::fs::write(data.path().join(file), torn).unwrap());
        }
        let apps = next_agent(&data).unwrap().apps;
        assert!(apps.listening().is_empty() && apps.sent.lock().unwrap().is_empty(), "{holds:?}");
        assert!(apps.frozen.list().is_empty() && apps.filled.list().is_empty(), "{holds:?}");
        assert!(apps.callers.ports().is_empty() && apps.services.all().is_empty(), "{holds:?}");
    }
}
