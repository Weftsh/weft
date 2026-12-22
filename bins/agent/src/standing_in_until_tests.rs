//! What holds until production moves over: the crons called are those of what is served, and a build counts as one once
//! its processes answered, whichever agent finds it.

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

#[test]
fn a_build_its_agent_did_not_live_to_start_is_built_again_by_the_next_and_not_served() {
    let data = TempDir::new("agent-standing-in-next");
    let runtime = Arc::new(MemoryRuntime::default());
    // What the next agent here serves, and what it asks for, once production points at rev_2.
    let next = || {
        let (mut agent, control_plane) = shop(&data, &runtime);
        control_plane.names("rev_2");
        agent.sync().unwrap();
        let procfile = [("Procfile", "worker: node jobs.js v2\n")];
        agent.source = Box::new(FixtureSource::new("acme/shop", &procfile));
        let lacks = agent.missing(&agent.last_routes().unwrap()).into_iter().map(|build| build.revision);
        (served(&agent), lacks.collect::<Vec<_>>(), agent)
    };
    let waits = ("rev_1".to_owned(), vec!["rev_2".to_owned()]);
    let (serves, lacks, agent) = next();
    assert_eq!((serves, lacks), waits);
    let _ = agent.while_standing_in(("prj_1", "rev_2"), || {
        std::fs::write(agent.deploy_spec("prj_1", "rev_2"), "{}").unwrap();
        // The agent stops here, with the processes it started yet to answer, and the next finds what it left.
        let (serves, lacks, _) = next();
        assert_eq!((serves, lacks), waits);
        Ok(())
    });

    // One whose processes answered is a build to every agent.
    let (_, _, agent) = next();
    work(&agent).unwrap();
    let (serves, lacks, _) = next();
    assert_eq!((serves.as_str(), lacks), ("rev_2", Vec::new()));
}
