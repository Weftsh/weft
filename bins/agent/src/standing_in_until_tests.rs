//! What holds until production moves over: the crons called are those of what is served.

use weft_domain::{Cron, CronTask};

use super::*;

/// The crons called this minute, by revision and path: each call leaves its line in the project's logs.
fn called(agent: &Agent, data: &TempDir) -> Vec<(String, String)> {
    // Asked afresh: a minute's crons are called once.
    let _ = std::fs::remove_file(data.path().join("crons.json"));
    agent.run_crons().into_iter().for_each(|call| call.join().unwrap());
    let lines = std::mem::take(&mut *agent.apps.notes().lock().unwrap());
    let path = |text: &str| text.split(' ').nth(1).unwrap().to_owned();
    lines.into_iter().map(|line| (line.revision, path(&line.text))).collect()
}

#[test]
fn the_crons_called_are_those_of_what_is_served_until_production_moves_over() {
    let data = TempDir::new("agent-standing-in-crons");
    let (mut agent, control_plane) = shop(&data, &Arc::new(MemoryRuntime::default()));
    let mut spec = agent.apps.spec("prj_1", "rev_1").unwrap();
    spec.crons.push(Cron { task: CronTask::Path("/old".to_owned()), schedule: "* * * * *".to_owned() });
    std::fs::write(agent.deploy_spec("prj_1", "rev_1"), serde_json::to_vec(&spec).unwrap()).unwrap();
    let of = |revision: &str, path: &str| vec![(revision.to_owned(), path.to_owned())];
    control_plane.names("rev_2");
    agent.sync().unwrap();
    assert_eq!(called(&agent, &data), of("rev_1", "/old"));

    // Built, and its job's end still on its way to the control plane: the router sends every visitor to rev_1.
    let crons = r#"{"crons": [{"path": "/new", "schedule": "* * * * *"}]}"#;
    agent.source =
        Box::new(FixtureSource::new("acme/shop", &[("vercel.json", crons), ("index.html", "new")]));
    work(&agent).unwrap();
    assert_eq!((served(&agent).as_str(), called(&agent, &data)), ("rev_1", of("rev_1", "/old")));
    agent.sync().unwrap();
    assert_eq!((served(&agent).as_str(), called(&agent, &data)), ("rev_2", of("rev_2", "/new")));

    // Rolled back to a build that is here, which this server has yet to read, as while it works on another's job.
    control_plane.names("rev_1");
    assert_eq!((served(&agent).as_str(), called(&agent, &data)), ("rev_2", of("rev_2", "/new")));
    agent.sync().unwrap();
    assert_eq!((served(&agent).as_str(), called(&agent, &data)), ("rev_1", of("rev_1", "/old")));
}
