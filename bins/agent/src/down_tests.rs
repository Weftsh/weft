use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::Upstreams;
use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessSpec, Runtime};
use weft_testkit::TempDir;

use super::super::remembered::{Keeper, Remembered};
use super::*;

fn process(id: &str) -> ProcessSpec {
    ProcessSpec {
        id: id.to_owned(),
        command: "serve".to_owned(),
        build: "/builds".into(),
        dir: "/builds".into(),
        env: Vec::new(),
        limits: AppLimits::for_environment(EnvTarget::Production),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

fn apps(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> Apps {
    let runtime = Box::new(Arc::clone(runtime));
    Apps::new(data.path().to_path_buf(), runtime, Duration::from_secs(2), Box::new(ManualClock::at(1_000)))
}

/// Where the router is sent each app's requests.
fn sent(data: &TempDir) -> Vec<(String, Vec<String>)> {
    let bytes = std::fs::read(data.path().join("upstreams.json")).unwrap();
    let upstreams: Upstreams = serde_json::from_slice(&bytes).unwrap();
    upstreams.upstreams.into_iter().collect()
}

/// The stack restarted, its apps gone with it: the router had gone on sending shop's requests to the port it had
/// before, where nothing listened, and answered 502 until shop was started again.
#[test]
fn sends_the_router_none_of_what_the_agent_before_remembered_and_went_with_it() {
    let data = TempDir::new("agent-down-remembered");
    let listening = [
        ("prj_1.rev_1.web".to_owned(), ("prj_1/rev_1".to_owned(), 3001)),
        ("prj_2.rev_2.web".to_owned(), ("prj_2/rev_2".to_owned(), 3002)),
    ];
    let remembered = || Remembered { listening: listening.into(), ..Remembered::default() };
    Keeper::default().save(data.path(), remembered).unwrap();
    let runtime = Arc::new(MemoryRuntime::default());
    runtime.start(&process("prj_2.rev_2.web")).unwrap();
    let apps = apps(&data, &runtime);
    apps.publish_what_runs().unwrap();
    assert_eq!(sent(&data), [("prj_2/rev_2".to_owned(), vec!["127.0.0.1:3002".to_owned()])]);
}

/// A process that exits is no longer sent to while it waits to start again; one the runtime could not list for a
/// moment is sent to again, on its port, once it is listed running.
#[test]
fn leaves_out_a_web_process_that_exits_and_sends_it_again_once_it_runs() {
    let data = TempDir::new("agent-down-exits");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps = apps(&data, &runtime);
    runtime.start(&process("prj_1.rev_1.web")).unwrap();
    apps.listening().insert("prj_1.rev_1.web".to_owned(), ("prj_1/rev_1".to_owned(), 3001));
    apps.publish_what_runs().unwrap();
    let serving = vec![("prj_1/rev_1".to_owned(), vec!["127.0.0.1:3001".to_owned()])];
    assert_eq!(sent(&data), serving);
    runtime.exit("prj_1.rev_1.web", Some(1), "crashed");
    assert!(
        apps.follow_running(&runtime.processes().unwrap(), &apps.turns.look()),
        "an exit changes what is sent"
    );
    apps.write_upstreams().unwrap();
    assert_eq!(sent(&data), [], "still sent to a process that exited");
    assert!(!apps.follow_running(&runtime.processes().unwrap(), &apps.turns.look()), "nothing more changed");
    runtime.start(&process("prj_1.rev_1.web")).unwrap();
    assert!(apps.follow_running(&runtime.processes().unwrap(), &apps.turns.look()));
    apps.write_upstreams().unwrap();
    assert_eq!(sent(&data), serving);
}

/// The server booted: nothing listens where the agent before this one had its apps, and this one takes seconds to ask
/// its runtime what runs. It first leaves out what answers nothing, keeping what does.
#[test]
fn leaves_out_at_once_an_address_nothing_answers_on() {
    let data = TempDir::new("agent-down-unanswered");
    let listening = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed = weft_testkit::closed_port();
    let (up, gone) = (listening.local_addr().unwrap().to_string(), closed.address().to_string());
    let before = Upstreams {
        upstreams: [
            ("prj_1/rev_1".to_owned(), vec![up.clone(), gone.clone()]),
            ("prj_2/rev_2".to_owned(), vec![gone]),
        ]
        .into(),
        generation: 41,
        filled_disk: ["prj_3/rev_3".to_owned()].into(),
    };
    send(data.path(), &before).unwrap();
    leave_out_the_unanswered(data.path()).unwrap();
    assert_eq!(sent(&data), [("prj_1/rev_1".to_owned(), vec![up])]);
    let after: Upstreams =
        serde_json::from_slice(&std::fs::read(data.path().join("upstreams.json")).unwrap()).unwrap();
    assert_eq!(after.generation, 41, "this agent's own first write comes after");
    assert_eq!(
        after.filled_disk, before.filled_disk,
        "what the disk floor stopped stays stopped (decision 0185)"
    );
}

#[test]
fn sends_nothing_where_the_agent_before_sent_nothing() {
    let data = TempDir::new("agent-down-first");
    leave_out_the_unanswered(data.path()).unwrap();
    assert!(!data.path().join("upstreams.json").exists());
}
