//! The command crons of a stopped project (decision 1829, choice 7): one that runs goes on to its end, and none starts.

use std::sync::Arc;

use serde_json::Value;
use weft_adapter_fakes::ScriptedRunner;
use weft_adapter_process::ShellRunner;
use weft_testkit::{TempDir, traced};

use super::tests::{Plane, numbers, stopped};
use crate::claimed::beside_a_job::{build, routing, soon, stays};
use crate::claimed::tests::agent_of;
use crate::kept_file::tests::{unreadable, warned_of};

/// Gives rev_1 a cron that runs `command` every minute.
fn cron(data: &TempDir, command: &str) {
    build(data, "rev_1");
    let path = data.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: weft_domain::DeploySpec = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let task = weft_domain::CronTask::Command(command.to_owned());
    spec.crons.push(weft_domain::Cron { task, schedule: "* * * * *".to_owned() });
    std::fs::write(path, serde_json::to_vec(&spec).unwrap()).unwrap();
}

/// `must-fail-cron`: the check of the crons began with a table from before the stop.
#[test]
fn no_command_cron_starts_once_the_latest_table_says_the_project_is_stopped() {
    let ran = |older: Vec<Value>, now: Value| {
        let data = TempDir::new("agent-stopped-cron");
        cron(&data, "npm run bill");
        let (plane, url) = Plane::with(stopped(1, None));
        let runner = Arc::new(ScriptedRunner::default());
        let mut agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::default());
        agent.runner = Arc::clone(&runner) as _;
        agent.sync().unwrap();
        plane.says(now);
        *plane.older.lock().unwrap() = older;
        agent.run_crons().into_iter().for_each(|cron| cron.join().unwrap());
        (runner.ran().len(), numbers(&agent))
    };
    assert_eq!(ran(vec![routing("rev_1", None)], stopped(1, None)), (0, vec![1]));
    assert_eq!(ran(Vec::new(), routing("rev_1", None)).0, 1, "started again meanwhile, it runs");
}

/// With plain processes a command outlives its agent (`KillMode=process`).
#[test]
fn an_agent_that_started_again_knows_of_the_command_cron_that_the_one_before_it_left() {
    let data = TempDir::new("agent-stopped-cron-left");
    let command = "touch ../../began; while [ ! -e ../../go ]; do sleep 0.05; done";
    cron(&data, command);
    let (plane, url) = Plane::with(routing("rev_1", None));
    let before = agent_of(&data, &url, ShellRunner, Arc::default());
    before.sync().unwrap();
    let runs = before.run_crons();
    soon("the cron never ran", || data.path().join("began").exists());
    // The one before is not asked again: this one has its folder, and nothing else of it.
    let after = agent_of(&data, &url, ShellRunner, Arc::default());
    plane.says(stopped(1, None));
    after.sync().unwrap();
    assert!(stays(|| numbers(&after).is_empty()), "it runs still");
    assert!(after.crons.running.take("prj_1", command).is_none(), "nor is it started a second time");
    std::fs::write(data.path().join("go"), "").unwrap();
    runs.into_iter().for_each(|run| run.join().unwrap());
    assert_eq!(numbers(&after), [1]);
    assert_eq!(std::fs::read_dir(data.path().join("cron-runs")).unwrap().count(), 0, "its record is gone");
}

/// It was forgotten for good, and the command started beside the one that still ran.
#[test]
fn a_command_crons_record_that_cannot_be_read_is_read_again_and_then_its_command_counts_as_running() {
    let data = TempDir::new("agent-stopped-cron-unread");
    let command = "touch ../../began; while [ ! -e ../../go ]; do sleep 0.05; done";
    cron(&data, command);
    let (_plane, url) = Plane::with(routing("rev_1", None));
    let before = agent_of(&data, &url, ShellRunner, Arc::default());
    before.sync().unwrap();
    let runs = before.run_crons();
    soon("the cron never ran", || data.path().join("began").exists());
    let records = data.path().join("cron-runs");
    let record = std::fs::read_dir(&records).unwrap().next().unwrap().unwrap().path();
    let aside = data.path().join("aside");
    std::fs::rename(&record, &aside).unwrap();
    unreadable(&record);
    // One of a run that ended.
    let ended = records.join("ended");
    unreadable(&ended);

    let (after, events) = traced(|| agent_of(&data, &url, ShellRunner, Arc::default()));
    for path in [&record, &ended] {
        assert_eq!(warned_of(&events, path), 1, "{events:?}");
    }
    let running = &after.crons.running;
    assert!(running.take("prj_1", command).is_some(), "whose it is cannot be known yet");
    assert!(record.is_symlink(), "a process carries it still");
    assert!(!ended.is_symlink(), "no process carries it");

    std::fs::rename(&aside, &record).unwrap();
    assert!(running.take("prj_1", command).is_none(), "it runs still");
    assert!(running.any_of("prj_1"));
    std::fs::write(data.path().join("go"), "").unwrap();
    runs.into_iter().for_each(|run| run.join().unwrap());
    assert!(running.take("prj_1", command).is_some(), "it ended");
}
