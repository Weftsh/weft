//! A command in a service of a team's, asked of the runtime service: nobody runs one in an app this way, and nothing
//! waits for it.

use super::*;
use crate::service_commands::tests::{going_on, nothing_left};
use crate::services::tests::{ID, kept, service_in, started};

const SERVES: &str = "trap 'exit 0' INT; echo up; while :; do sleep 0.1; done";
const GOES_ON: &str = "trap '' INT TERM HUP
beats() { while :; do echo beat >>/data/beats; sleep 0.05; done; }; (beats & beats) & beats";

fn run_in(id: &str, script: &str) -> Request {
    let words = ["/bin/sh", "-c", script].map(str::to_owned).into();
    Request::RunIn { id: id.to_owned(), words, limit_ms: 60_000 }
}

/// Asks `request` on a connection of its own, as the agent does.
fn asked(service: &Arc<RuntimeService>, request: &Request) -> UnixStream {
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    service_wire::send(&mut ours, request).unwrap();
    let service = Arc::clone(service);
    std::thread::spawn(move || service.answer(&theirs));
    ours
}

fn answered(stream: &UnixStream) -> Answer {
    service_wire::receive(BufReader::new(stream)).unwrap()
}

#[test]
fn runs_no_command_in_an_app_or_under_an_id_that_is_no_services() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real\n");
    let answer = fixture.service().handle(Request::Start(spec("prj_1.rev_1.web", "sleep 60", &build)));
    assert_eq!(answer, Answer::Done);
    for (id, why) in [
        ("prj_1.rev_1.web", "no service runs under this id"),
        ("svc_unknown", "no service runs under this id"),
        ("../containers/bundles/prj_1.rev_1.web", "is not a process id"),
    ] {
        refused(fixture.service().handle(run_in(id, "echo ran >said")), why);
    }
    assert_eq!(std::fs::read_to_string(build.join("said")).unwrap(), "real\n");
}

/// Its agent dies in the middle: the next one's command finds it gone. Nothing else waits for one either, the service's
/// move to a new release (`quiet`) and a stop of the same service least of all.
#[test]
fn a_command_makes_way_for_the_next_agents_and_keeps_nothing_waiting() {
    let fixture = Fixture::new(0);
    let service = fixture.service.as_ref().unwrap();
    let runtime = &service.runtime;
    let spec = started(runtime, &service_in(fixture.dir.path(), "image", SERVES, (AGENT, AGENT)));
    let first = crate::network::first_pid(runtime, ID);

    drop(asked(service, &run_in(ID, GOES_ON)));
    let left = going_on(runtime);
    let counts = "wc() { n=0; while read -r _; do n=$((n+1)); done </data/beats; echo $n; }
a=$(wc); sleep 0.5; [ $a = $(wc) ]";
    let ended = answered(&asked(service, &run_in(ID, counts)));
    assert!(matches!(ended, Answer::Ran { code: Some(0), .. }), "it went on beside the next: {ended:?}");
    nothing_left(runtime, &spec, &left, first);

    let command = asked(service, &run_in(ID, GOES_ON));
    going_on(runtime);
    drop(service.quiet());
    assert!(matches!(answered(&asked(service, &Request::Usage(ID.to_owned()))), Answer::Usage(Some(_))));
    let beats = kept(&spec, "beats").len();
    // All that was answered while it ran.
    crate::runtime::tests::eventually(|| kept(&spec, "beats").len() > beats);
    assert_eq!(answered(&asked(service, &Request::Stop(ID.to_owned()))), Answer::Done);
    refused(answered(&command), "the service stopped meanwhile");
}
