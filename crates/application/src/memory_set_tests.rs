use weft_adapter_fakes::{FakeCloud, ManualClock, MemoryClouds, MemoryProjects, SequentialIds, TestSealer};
use weft_domain::{AgentReport, ScalingMode, Timestamp};
use weft_testkit::block_on;

use super::*;
use crate::projects::NewProject;

const TOKEN: &str = "provider-token";

fn figure(text: &str) -> MemoryFigure {
    MemoryFigure::parse(text).unwrap()
}

fn server(id: &str, memory_mb: Option<u64>, standing: Standing) -> ServerRecord {
    let (id, team) = (ServerId::parse(id).unwrap(), TeamId::first());
    let report = AgentReport::new("0.5.0", memory_mb);
    let store = weft_adapter_fakes::MemoryServers::default();
    let seen = weft_ports::ServerStore::seen(&store, &id, &team, &report, Timestamp::from_millis(5));
    block_on(seen).unwrap();
    let record = block_on(weft_ports::ServerStore::list(&store, &team)).unwrap().remove(0);
    ServerRecord { standing, ..record }
}

fn active(id: &str, memory_mb: u64) -> ServerRecord {
    server(id, Some(memory_mb), Standing::Active)
}

/// Why a team with `servers`, and an account treated so where it has one, is refused `asked`; and how often its provider
/// was asked. That lists 4096 MB for the size Weft picks to whoever holds `token`.
fn refused(
    asked: &[&str],
    servers: &[ServerRecord],
    account: Option<ScalingMode>,
    token: &str,
) -> (Option<String>, u32) {
    let (team, store, sealer) = (TeamId::first(), MemoryClouds::default(), TestSealer::default());
    let (ids, clock, cloud) = (SequentialIds::default(), ManualClock::at(5), FakeCloud::for_token(TOKEN));
    let clouds = Clouds { team: &team, store: &store, sealer: &sealer, ids: &ids, clock: &clock };
    if let Some(scaling) = account {
        block_on(clouds.connect(&cloud, CloudKind::Hetzner, "fra1", "3", TOKEN)).unwrap();
        block_on(clouds.set_scaling(CloudKind::Hetzner, scaling)).unwrap();
    }
    cloud.renew_token(token);
    let before = cloud.asked_for_sizes();
    let asked: Vec<MemoryFigure> = asked.iter().map(|text| figure(text)).collect();
    let why = block_on(clouds.too_much_memory(&asked, servers, |_| Some(&cloud))).unwrap();
    (why.map(|why| why.to_string()), cloud.asked_for_sizes() - before)
}

#[test]
fn refuses_more_than_the_largest_server_has_and_names_it() {
    let servers = [active("srv_1", 2048), active("srv_2", 3900), active("srv_3", 3900)];
    let words = "8192 MB is more than any of your servers has (the largest, srv_2, has 3900 MB)";
    for asked in [&["8192"][..], &["128", "8192"], &["8192", "4096"]] {
        assert_eq!(refused(asked, &servers, None, TOKEN), (Some(words.to_owned()), 0), "{asked:?}");
    }
    for asked in [&["3900"][..], &["128", "2048"], &["default"], &[]] {
        assert_eq!(refused(asked, &servers, None, TOKEN), (None, 0), "{asked:?}");
    }
}

#[test]
fn a_draining_server_counts_and_a_removed_one_does_not() {
    let largest = |standing| [active("srv_1", 2048), server("srv_2", Some(8192), standing)];
    assert_eq!(refused(&["8192"], &largest(Standing::Draining), None, TOKEN).0, None);
    let words = "8192 MB is more than any of your servers has (the largest, srv_1, has 2048 MB)";
    assert_eq!(refused(&["8192"], &largest(Standing::Retired), None, TOKEN).0.as_deref(), Some(words));
}

#[test]
fn refuses_nothing_where_the_largest_server_is_not_known() {
    assert_eq!(refused(&["65536"], &[], None, TOKEN).0, None, "no server yet");
    let removed = [server("srv_1", Some(2048), Standing::Retired)];
    assert_eq!(refused(&["65536"], &removed, None, TOKEN).0, None, "none left");
    let silent = [active("srv_1", 2048), server("srv_2", None, Standing::Active)];
    assert_eq!(refused(&["65536"], &silent, None, TOKEN).0, None, "one has not said its memory");
}

#[test]
fn the_server_weft_would_add_counts_too() {
    let small = [active("srv_1", 1024)];
    // Seven eighths of what the provider lists, as the autoscaler reckons before one has called in.
    assert_eq!(refused(&["3584"], &small, Some(ScalingMode::On), TOKEN), (None, 1));
    let words = "3585 MB is more than any of your servers has (the largest, srv_1, has 1024 MB), and the servers Weft makes \
                 in this account have about 3584 MB";
    assert_eq!(refused(&["3585"], &small, Some(ScalingMode::On), TOKEN), (Some(words.to_owned()), 1));
    assert_eq!(
        refused(&["1024"], &small, Some(ScalingMode::On), TOKEN),
        (None, 0),
        "a server there is could"
    );
    let words = "2048 MB is more than any of your servers has (the largest, srv_1, has 1024 MB)";
    assert_eq!(refused(&["2048"], &small, Some(ScalingMode::Off), TOKEN), (Some(words.to_owned()), 0));
}

#[test]
fn refuses_nothing_where_the_provider_does_not_answer() {
    let small = [active("srv_1", 1024)];
    assert_eq!(refused(&["65536"], &small, Some(ScalingMode::On), "another-token"), (None, 1));
}

#[test]
fn sets_one_figure_and_keeps_the_other_and_says_what_both_were() {
    let (store, ids, clock) = (MemoryProjects::default(), SequentialIds::default(), ManualClock::at(7));
    let (projects, team) = (Projects { store: &store, ids: &ids, clock: &clock }, TeamId::first());
    let shop = NewProject {
        name: "shop".to_owned(),
        repo: "acme/shop".to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    };
    block_on(projects.create(&team, &shop)).unwrap();
    let set = |previews: Option<&str>, production: Option<&str>| {
        let set = projects.set_memory(&team, "shop", previews.map(figure), production.map(figure));
        let (now, before) = block_on(set).unwrap();
        assert_eq!(block_on(projects.get(&team, "shop")).unwrap().memory, now.memory);
        (before, now.memory)
    };
    let of =
        |previews, production| MemoryFigures { previews: figure(previews), production: figure(production) };
    assert_eq!(set(None, Some("128")), (of("default", "default"), of("default", "128")));
    assert_eq!(set(Some("1024"), None), (of("default", "128"), of("1024", "128")));
    assert_eq!(set(Some("default"), Some("default")), (of("1024", "128"), of("default", "default")));
    let missing = block_on(projects.set_memory(&team, "nope", None, Some(figure("128"))));
    assert_eq!(missing.unwrap_err(), ProjectError::NotFound("nope".to_owned()));
}
