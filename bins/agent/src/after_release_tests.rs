use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::Arc;

use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::Update;
use weft_testkit::{TempDir, traced};

use super::*;
use crate::kept_file::tests::{there_and_unreadable, unreadable, warned_of};
use crate::releases::tests::{Server, server};

/// What an app does when the router is asked for it.
#[derive(Debug, Clone, Copy)]
enum Does {
    Answers(u16),
    IsAsleep,
    /// Takes the request, and says nothing for as long as the test runs.
    Hangs,
    /// Answers 200 once `AT_ONCE` requests wait for it, and none before.
    AnswersTogether,
}

/// A router on a port of its own: each host does what it was last told to, and what it was asked is kept.
#[derive(Clone)]
struct Router {
    url: String,
    does: Arc<Mutex<BTreeMap<String, Does>>>,
    /// The headers of each request, their names in lowercase.
    asked: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    /// Done as each request comes, before it is answered.
    then: Arc<Mutex<Box<dyn Fn() + Send>>>,
}

impl Router {
    fn of(apps: &[(&str, Does)]) -> Self {
        let listener = weft_testkit::listener();
        let router = Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            does: Arc::default(),
            asked: Arc::default(),
            then: Arc::new(Mutex::new(Box::new(|| ()))),
        };
        for (host, does) in apps {
            router.now(host, *does);
        }
        let serving = router.clone();
        std::thread::spawn(move || {
            let (mut held, mut together) = (Vec::new(), Vec::new());
            for stream in listener.incoming().filter_map(Result::ok) {
                let lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let head: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                assert_eq!(head.first().map(String::as_str), Some("GET / HTTP/1.1"));
                let pairs = head.iter().skip(1).filter_map(|line| line.split_once(": "));
                let headers: BTreeMap<String, String> =
                    pairs.map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned())).collect();
                let does = serving.does.lock().unwrap().get(&headers["host"]).copied();
                serving.asked.lock().unwrap().push(headers);
                (serving.then.lock().unwrap())();
                let (status, more) = match does {
                    Some(Does::Answers(status)) => (status, "location: /elsewhere\r\n"),
                    Some(Does::IsAsleep) => (200, "x-weft-frozen: 1\r\n"),
                    Some(Does::Hangs) => {
                        held.push(stream);
                        continue;
                    }
                    Some(Does::AnswersTogether) => {
                        together.push(stream);
                        if together.len() == AT_ONCE {
                            together.drain(..).for_each(|stream| answer(&stream, 200, ""));
                        }
                        continue;
                    }
                    None => (404, ""),
                };
                answer(&stream, status, more);
            }
        });
        router
    }

    fn now(&self, host: &str, does: Does) {
        self.does.lock().unwrap().insert(host.to_owned(), does);
    }

    /// Which hosts were asked for since this was last called.
    fn asked(&self) -> BTreeSet<String> {
        self.asked.lock().unwrap().drain(..).map(|headers| headers["host"].clone()).collect()
    }
}

fn answer(mut stream: &TcpStream, status: u16, more: &str) {
    let answer = format!("HTTP/1.1 {status} X\r\n{more}content-length: 0\r\nconnection: close\r\n\r\n");
    let _ = stream.write_all(answer.as_bytes());
}

static NOT_STOPPING: AtomicBool = AtomicBool::new(false);
const MINUTE: Duration = Duration::from_secs(60);

/// The hour as it is, which a call is judged by.
fn clock() -> Arc<ManualClock> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    // Eleven minutes ago, for the looks a test makes to be over by now.
    Arc::new(ManualClock::at(u64::try_from(now.as_millis()).unwrap() - 11 * 60_000))
}

fn agent(data: &TempDir, router: &Router, clock: &Arc<ManualClock>) -> Agent {
    let runtime = Arc::new(MemoryRuntime::default());
    let mut agent =
        crate::tests::started_on(data, runtime, "http://127.0.0.1:1").with_clock(Arc::clone(clock));
    agent.config.router.clone_from(&router.url);
    agent
}

/// The routing table: a production for each project, at `<project>.test`, as `(project, revision)`.
fn route(data: &TempDir, apps: &[(&str, &str)]) {
    let routes: Vec<Value> = apps.iter().map(|(project, revision)| routed(project, revision)).collect();
    write_table(data, &json!({ "routes": routes }));
}

fn routed(project: &str, revision: &str) -> Value {
    json!({"host": format!("{project}.test"), "project": project, "revision": revision, "environment": "production"})
}

fn write_table(data: &TempDir, table: &Value) {
    std::fs::write(data.path().join("routes.json"), table.to_string()).unwrap();
}

fn note(data: &TempDir) -> Option<Note> {
    read(&path(data.path())).unwrap()
}

/// Which projects the note there names, of revision `rev_1`.
fn noted(data: &TempDir, projects: &[&str]) -> Vec<String> {
    let note = note(data).expect("a note");
    let app =
        |project: &str| Served { project: project.into(), revision: "rev_1".into(), host: String::new() };
    projects.iter().filter(|project| note.names(&app(project))).map(|project| (*project).to_owned()).collect()
}

fn both(shop: Does, blog: Does) -> Router {
    Router::of(&[("shop.test", shop), ("blog.test", blog)])
}

const FINE: Does = Does::Answers(200);
const BROKEN: Does = Does::Answers(502);

fn take(server: &Server, version: &str) -> Update {
    Update::Take { version: version.to_owned(), releases: server.url() }
}

#[test]
fn notes_which_apps_answer_before_it_takes_a_release() {
    let server = server();
    server.publish("1.4.0");
    let (does, answer): (Vec<_>, Vec<_>) = [
        ("page", FINE, true),
        ("moved", Does::Answers(308), true),
        ("signin", Does::Answers(401), true),
        ("missing", Does::Answers(404), true),
        ("failing", Does::Answers(500), false),
        ("down", BROKEN, false),
        ("asleep", Does::IsAsleep, false),
    ]
    .into_iter()
    .map(|(project, does, answers)| ((format!("{project}.test"), does), (project, answers)))
    .unzip();
    let router = Router::of(&does.iter().map(|(host, does)| (host.as_str(), *does)).collect::<Vec<_>>());
    let projects: Vec<&str> = answer.iter().map(|(project, _)| *project).collect();
    route(&server.data, &projects.iter().map(|project| (*project, "rev_1")).collect::<Vec<_>>());
    let agent = agent(&server.data, &router, &clock()).with_releases(server.releases());
    // As it is asked nothing of the release is here.
    let folder = server.data.path().join("releases/1.4.0");
    *router.then.lock().unwrap() = Box::new(move || assert!(!folder.exists()));

    assert!(agent.move_agent(&take(&server, "1.4.0")));

    assert!(note(&server.data).unwrap().is_of("1.4.0"));
    let answered: Vec<&str> =
        answer.iter().filter(|(_, answers)| *answers).map(|(project, _)| *project).collect();
    assert_eq!(noted(&server.data, &projects), answered);
    let key = std::fs::read_to_string(server.data.path().join(LOCAL_KEY_FILE)).unwrap();
    for asked in router.asked.lock().unwrap().iter() {
        assert_eq!((&*asked["user-agent"], &*asked[LOCAL_KEY_HEADER]), (UPTIME_USER_AGENT, key.trim()));
    }
    assert_eq!(router.asked().len(), projects.len());
}

#[test]
fn asks_eight_at_a_time_and_nobody_once_the_time_is_up() {
    let hosts: Vec<String> = (0..20).map(|n| format!("app{n}.test")).collect();
    let router =
        Router::of(&hosts.iter().map(|host| (host.as_str(), Does::AnswersTogether)).collect::<Vec<_>>());
    let data = TempDir::new("agent-asks");
    let agent = agent(&data, &router, &clock());
    let app = |host: &String| Served { project: host.clone(), revision: "rev_1".into(), host: host.clone() };
    let apps: Vec<Served> = hosts.iter().map(app).collect();
    // Time for one round: whoever asks for a second turn is given none.
    let turns = AtomicUsize::new(0);
    let limit = || (turns.fetch_add(1, Ordering::SeqCst) < AT_ONCE).then_some(Duration::from_secs(10));
    let seen = agent.ask(&apps, &limit);
    // The router answers nobody before all eight wait for it: asked one after another, the first is silent.
    assert!(seen.iter().all(|(_, saw, _)| *saw == Saw::Answers), "asked at once");
    assert_eq!(seen.len(), AT_ONCE, "the others are neither asked nor said to be silent");
    assert_eq!(turns.into_inner(), 2 * AT_ONCE, "eight ask, and each is told once that the time is up");
    // The limits the release is held up by.
    assert_eq!((ANSWER_LIMIT, AT_ONCE, HELD_UP), (Duration::from_secs(5), 8, Duration::from_secs(30)));
}

/// The router would answer: only the time its turn is given makes the app silent, however slow this machine is.
#[test]
fn an_app_that_takes_longer_than_its_turn_is_silent() {
    let router = both(FINE, FINE);
    let data = TempDir::new("agent-asks-briefly");
    let agent = agent(&data, &router, &clock());
    let shop = [Served { project: "shop".into(), revision: "rev_1".into(), host: "shop.test".into() }];
    let saw = |limit| agent.ask(&shop, &|| Some(limit)).first().map(|(_, saw, _)| *saw);
    assert_eq!(saw(Duration::from_nanos(1)), Some(Saw::Silent));
    assert_eq!(saw(MINUTE), Some(Saw::Answers));
}

#[test]
fn takes_the_release_all_the_same_when_the_note_cannot_be_written() {
    let server = server();
    server.publish("1.4.0");
    route(&server.data, &[("shop", "rev_1")]);
    // In the way of the file the note is first written to.
    std::fs::create_dir_all(server.data.path().join("releases/.answered.new/x")).unwrap();
    let agent = agent(&server.data, &both(FINE, FINE), &clock()).with_releases(server.releases());
    let (moved, events) = traced(|| agent.move_agent(&take(&server, "1.4.0")));
    assert!(moved);
    let error = events.iter().find(|event| event.level.as_str() == "ERROR").expect("said in its log");
    assert!(error.message().starts_with("cannot note which apps answer"), "{error:?}");
    assert_eq!(note(&server.data), None);
}

#[test]
fn a_release_it_cannot_take_leaves_the_note_of_the_one_it_runs() {
    let server = server();
    let router = both(FINE, FINE);
    route(&server.data, &[("shop", "rev_1")]);
    let agent = agent(&server.data, &router, &clock()).with_releases(server.releases());
    let of_this_one = Note::before(VERSION, 1, []);
    agent.answers.replace(Some(&of_this_one)).unwrap();
    assert!(!agent.move_agent(&take(&server, "1.4.0")), "nothing is published");
    assert_eq!(note(&server.data), Some(of_this_one));
    // Taken, the next release has a note of its own.
    server.publish("1.4.0");
    assert!(agent.move_agent(&take(&server, "1.4.0")));
    assert!(note(&server.data).unwrap().is_of("1.4.0"));
}

#[test]
fn the_note_is_gone_once_the_server_went_back() {
    let server = server();
    server.publish("1.4.0");
    route(&server.data, &[("shop", "rev_1")]);
    let router = both(FINE, FINE);
    let agent_now = || agent(&server.data, &router, &clock()).with_releases(server.releases());
    // As the control plane says, and by itself.
    let long_ago = Instant::now().checked_sub(crate::moving::TRIAL_REACH).unwrap();
    let ways: [&dyn Fn(&Agent) -> bool; 2] =
        [&|agent| agent.move_agent(&Update::GoBack), &|agent| agent.give_up_on_trial(long_ago)];
    for goes_back in ways {
        let agent = agent_now();
        assert!(agent.move_agent(&take(&server, "1.4.0")));
        assert!(note(&server.data).is_some());
        assert!(goes_back(&agent));
        assert_eq!(note(&server.data), None);
    }
    // Put back by what starts the agent: the one before starts, and finds the note of a release it is not.
    assert!(agent_now().move_agent(&take(&server, "1.4.0")));
    let _ = agent_now();
    assert_eq!(note(&server.data), None);
}

/// It was taken for none, or for one of another release: written over as a release was taken, removed as the agent
/// started or went back.
#[test]
fn a_note_that_cannot_be_read_is_neither_written_over_nor_removed_and_a_release_is_taken_all_the_same() {
    for cannot_be_read in [unreadable, there_and_unreadable] {
        let server = server();
        route(&server.data, &[("shop", "rev_1")]);
        let releases = server.data.path().join("releases");
        std::fs::create_dir_all(&releases).unwrap();
        let note = releases.join("answered");
        cannot_be_read(&note);
        let router = both(FINE, FINE);

        let start = || agent(&server.data, &router, &clock()).with_releases(server.releases());
        let (agent, events) = traced(start);
        assert!(note.is_symlink(), "removed as the agent started");
        assert_eq!(warned_of(&events, &note), 1, "{events:?}");

        assert!(!agent.move_agent(&take(&server, "1.4.0")), "nothing is published");
        assert!(note.is_symlink(), "gone after a release that was not taken");
        agent.answers.called_in(1);
        agent.look_at_answers(&NOT_STOPPING);
        assert_eq!(agent.client.hello().apps_silent, None);
        server.publish("1.4.0");
        assert!(agent.move_agent(&take(&server, "1.4.0")), "the release is taken");
        assert!(note.is_symlink(), "written over as a release was taken");
        assert!(agent.move_agent(&Update::GoBack));
        assert!(note.is_symlink(), "removed as the server went back");
    }
}

#[path = "after_release_looks_tests.rs"]
mod looks;
