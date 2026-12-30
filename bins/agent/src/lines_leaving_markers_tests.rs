//! What customers' things say, each marked, in everything an agent does, and none of it in the lines it sends.

use weft_adapter_fakes::{FixtureSource, ManualClock};
use weft_adapter_process::{ProcessRuntime, ShellRunner};
use weft_domain::{Cron, CronTask, DeploySpec, Service, ServiceKind};

use super::*;
use crate::Config;

const MARKS: [&str; 12] = [
    "zvariable",
    "zappsaid",
    "zbuildsaid",
    "zwhyfailed",
    "zcommand",
    "zcommandsaid",
    "zcroncommand",
    "zowner",
    "zgonerepo",
    "zbranch",
    "zdomain",
    "zserverkey",
];

/// The jobs handed out, one a claim: a build that fails, one of a repository that is not there, and a run.
fn jobs() -> Vec<Value> {
    let build = |id: &str, repo: &str| {
        let work = json!({"kind": "build", "project": "prj_1", "revision": format!("rev_{id}"), "repo": repo,
            "branch": "zbranch", "production": true, "env": {"SECRET": "zvariable-hunter2"}});
        json!({"id": format!("job_{id}"), "work": work, "lease_seconds": 30})
    };
    let command = "echo zcommandsaid $SECRET; true zcommand";
    let run = json!({"kind": "run", "project": "prj_1", "revision": "rev_0", "command": command});
    vec![
        build("1", "zowner/shop"),
        build("2", "zowner/zgonerepo"),
        json!({"id": "job_3", "work": run, "lease_seconds": 30}),
    ]
}

/// A live build in `data` whose worker says something and dies, with a cron that runs a command.
fn live_build(data: &TempDir) {
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_0")).unwrap();
    let mut spec = DeploySpec::empty(weft_domain::ConfigKind::Procfile);
    let command = "echo zappsaid $SECRET; exit 1".to_owned();
    spec.services.push(Service { name: "worker".to_owned(), command, kind: ServiceKind::Worker });
    let task = CronTask::Command("echo zcroncommand".to_owned());
    spec.crons.push(Cron { task, schedule: "* * * * *".to_owned() });
    std::fs::write(builds.join("rev_0.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    std::fs::write(builds.join("rev_0.env.json"), r#"{"SECRET":"zvariable-hunter2"}"#).unwrap();
}

#[test]
fn nothing_a_customers_things_say_is_in_a_line_that_is_sent() {
    let data = TempDir::new("agent-lines-markers");
    live_build(&data);
    // Everything that went between the two but the lines, and the lines.
    let (rest, sent) = (Arc::new(Mutex::new(String::new())), Took::default());
    let (keeps, takes, left) = (Arc::clone(&rest), Arc::clone(&sent), Mutex::new(jobs()));
    let route = |host: &str, environment: &str| json!({"host": host, "project": "prj_1", "revision": "rev_0", "environment": environment});
    // The second is of an environment this release does not know, which it says of the domain.
    let table = json!({"routes": [route("shop.weft.test", "production"), route("www.zdomain.com", "later")]});
    let url = answering(move |first, body| {
        if first.contains("/weft-lines ") {
            takes.lock().unwrap().push(serde_json::from_str(body).unwrap());
            return (200, r#"{"lines_from":"info"}"#.to_owned());
        }
        let answer = if first.contains("/claim ") {
            let mut left = left.lock().unwrap();
            let job = (!left.is_empty()).then(|| left.remove(0));
            json!({"job": job, "lines_from": "info"})
        } else {
            table.clone()
        };
        keeps.lock().unwrap().push_str(&format!("{first}{body}\n{answer}\n"));
        (200, answer.to_string())
    });
    let config = Config::from_env(|key| match key {
        "WEFT_CONTROL_PLANE" => Some(url.clone()),
        "WEFT_AGENT_TOKEN" => Some("zserverkey".to_owned()),
        "WEFT_SERVER_ID" => Some("srv_1".to_owned()),
        "WEFT_RUNTIME" => Some("processes".to_owned()),
        "WEFT_ROUTER_URL" => Some("http://127.0.0.1:1".to_owned()),
        "WEFT_DATA_DIR" => Some(data.path().display().to_string()),
        _ => None,
    });
    let procfile = "release: echo zbuildsaid; echo zwhyfailed $SECRET >&2; exit 3\nworker: true\n";
    let source = FixtureSource::new("zowner/shop", &[("Procfile", procfile)]);
    let runtime = ProcessRuntime::new(data.path().join("run")).unwrap();
    let clock = Arc::new(ManualClock::at(1_800_000_000_000));
    let lines = LinesLeaving::default();
    // For the threads beside a job and those of crons too: each test is a process of its own.
    tracing::subscriber::set_global_default(subscriber(lines.clone())).unwrap();
    let agent = Agent::new(config.unwrap(), Box::new(source), Box::new(ShellRunner), Box::new(runtime))
        .unwrap()
        .with_clock(Arc::clone(&clock))
        .with_disk(|_| None);
    agent.lines.set(lines.clone()).unwrap();

    // On from the first claim's answer: the jobs, the app's crashes, and a cron that runs and one that cannot.
    let outcomes: Vec<_> = (0..3).map(|_| agent.run_once().unwrap().unwrap().outcome).collect();
    agent.run_crons().into_iter().for_each(|cron| cron.join().unwrap());
    for _ in 0..2 {
        agent.run_once().unwrap();
        agent.keep_house();
    }
    std::fs::remove_dir_all(data.path().join("runs")).unwrap();
    std::fs::write(data.path().join("runs"), "not a folder").unwrap();
    clock.advance(Duration::from_secs(60));
    agent.run_crons().into_iter().for_each(|cron| cron.join().unwrap());
    let mut lost = Lost::default();
    while !lines.held().waiting.is_empty() {
        lines.send_next(&agent.client, LinesOf::Agent, &mut lost, Duration::ZERO);
    }

    let sent = sent.lock().unwrap().clone();
    let all: Vec<&Value> = sent.iter().flat_map(|batch| batch["lines"].as_array().unwrap()).collect();
    let text = |line: &Value| line.to_string();
    for job in ["job_1", "job_2", "job_3"] {
        for message in ["taken", if job == "job_3" { "succeeded" } else { "failed" }] {
            let said = |line: &&Value| line["message"] == message && text(line).contains(job);
            assert_eq!(
                all.iter().filter(|line| said(line)).count(),
                1,
                "{job} {message}: {all:?}\n{outcomes:?}"
            );
        }
    }
    for message in ["cannot run a cron", "this agent does not know a host's environment"] {
        assert!(all.iter().any(|line| text(line).contains(message)), "{message}: {all:?}");
    }
    let (rest, sent) = (rest.lock().unwrap().clone(), json!(sent).to_string());
    for mark in MARKS {
        assert!(rest.contains(mark) || mark == "zserverkey", "{mark} was nowhere: {rest}");
        assert!(!sent.contains(mark), "{mark} was sent: {sent}");
    }
    assert!(!sent.contains("hunter2"), "{sent}");
}
