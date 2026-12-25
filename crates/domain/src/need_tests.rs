use super::*;
use crate::ids::ServerId;
use crate::placement::{MemoryFigure, NoPlacement, Work, place, place_new};

/// An online `prod` server with an agent that takes figures.
fn takes(id: &str, free_mb: u64) -> ServerCapacity {
    ServerCapacity {
        id: ServerId::parse(id).unwrap(),
        labels: ServerLabel::parse_set("prod").unwrap(),
        online: true,
        memory_total_mb: free_mb + 1000,
        memory_reserved_mb: 1000,
        takes_memory: true,
    }
}

/// The same with an agent from before figures.
fn older(id: &str, free_mb: u64) -> ServerCapacity {
    ServerCapacity { takes_memory: false, ..takes(id, free_mb) }
}

/// A production app whose project says `figure`.
fn app(figure: &str) -> Need {
    let production = MemoryFigure::parse(figure).unwrap();
    Need::by_figures(EnvTarget::Production, &MemoryFigures { production, ..MemoryFigures::default() })
}

fn goes_to(need: &Need, servers: &[ServerCapacity]) -> Option<String> {
    goes_to_beside(need, servers, |_| Work::Nothing)
}

fn goes_to_beside(need: &Need, servers: &[ServerCapacity], doing: impl Fn(&str) -> Work) -> Option<String> {
    place_new(need, servers, |id| doing(id.as_str())).ok().map(|id| id.to_string())
}

fn refusal(need: &Need, servers: &[ServerCapacity]) -> String {
    place(need, servers).unwrap_err().to_string()
}

#[test]
fn an_agent_that_takes_figures_is_asked_for_the_apps_own() {
    let server = [takes("s1", 200)];
    assert_eq!(goes_to(&app("128"), &server).as_deref(), Some("s1"));
    assert_eq!(goes_to(&app("512"), &server), None);
}

#[test]
fn an_older_agent_is_asked_for_what_it_holds_every_app_to() {
    assert_eq!(goes_to(&app("128"), &[older("s1", 200)]), None, "it sets 512 aside there");
    assert_eq!(goes_to(&app("128"), &[older("s1", 600)]).as_deref(), Some("s1"));
    assert_eq!(goes_to(&app("2048"), &[older("s1", 600)]).as_deref(), Some("s1"), "and has 512 there");
    let previews = MemoryFigures { previews: MemoryFigure::parse("2048").unwrap(), ..Default::default() };
    let preview = Need::by_figures(EnvTarget::Preview, &previews);
    assert_eq!((preview.memory_on(&takes("s1", 0)), preview.memory_on(&older("s1", 0))), (2048, 256));
}

#[test]
fn an_app_with_a_figure_of_its_own_goes_first_where_the_agent_takes_it() {
    let need = app("2048");
    assert_eq!(goes_to(&need, &[older("s1", 8000), takes("s2", 2100)]).as_deref(), Some("s2"));
    assert_eq!(goes_to(&need, &[older("s1", 8000), takes("s2", 2000)]).as_deref(), Some("s1"));
}

/// Decision 0247 comes first. With the agent asked before the job, the app could wait for ever behind a job that does
/// not end while the other server is free: `must-fail-busy` in `specs/tla/PlacementAtWorkMC.tla`.
#[test]
fn a_server_that_holds_a_job_comes_last_also_when_only_it_takes_figures() {
    let servers = [older("s1", 8000), takes("s2", 2100)];
    let s2_at_work = |id: &str| if id == "s2" { Work::HoldsJob } else { Work::Nothing };
    assert_eq!(goes_to_beside(&app("2048"), &servers, s2_at_work).as_deref(), Some("s1"));
    assert_eq!(goes_to_beside(&app("2048"), &servers, |_| Work::HoldsJob).as_deref(), Some("s2"));
}

#[test]
fn a_server_that_only_waits_for_a_prebuild_and_takes_figures_comes_before_a_free_older_one() {
    let servers = [older("s1", 8000), takes("s2", 2100)];
    let s2_waits = |id: &str| if id == "s2" { Work::AwaitsPrebuild } else { Work::Nothing };
    assert_eq!(goes_to_beside(&app("2048"), &servers, s2_waits).as_deref(), Some("s2"));
}

#[test]
fn an_app_that_needs_the_same_everywhere_goes_to_the_most_free_memory_whatever_the_agent() {
    let moved = Need::set_aside(EnvTarget::Production, 2048);
    for need in [app("default"), app("512"), Need::for_environment(EnvTarget::Production), moved] {
        assert_eq!(
            goes_to(&need, &[takes("s1", 3000), older("s2", 4000)]).as_deref(),
            Some("s2"),
            "{need:?}"
        );
        assert_eq!(
            goes_to(&need, &[older("s1", 3000), takes("s2", 4000)]).as_deref(),
            Some("s2"),
            "{need:?}"
        );
    }
}

#[test]
fn a_refusal_names_the_apps_figure_where_no_agent_is_older() {
    let away = ServerCapacity { online: false, ..older("s3", 100) };
    let previews = ServerCapacity { labels: ServerLabel::parse_set("preview").unwrap(), ..older("s4", 100) };
    assert_eq!(
        refusal(&app("2048"), &[takes("s1", 700), takes("s2", 300), away, previews]),
        "no server labelled `prod` has 2048 MB free (the most free is 700 MB)",
        "one that is offline or takes no production does not count"
    );
}

#[test]
fn a_refusal_of_an_app_that_needs_the_same_everywhere_counts_every_server() {
    for need in [app("default"), app("512")] {
        assert_eq!(
            refusal(&need, &[takes("s1", 100), older("s2", 200)]),
            "no server labelled `prod` has 512 MB free (the most free is 200 MB)"
        );
    }
    assert_eq!(
        refusal(&Need::set_aside(EnvTarget::Production, 2048), &[takes("s1", 100), older("s2", 700)]),
        "no server labelled `prod` has 2048 MB free (the most free is 700 MB)"
    );
}

#[test]
fn a_refusal_names_what_an_older_agent_needs_where_all_are_older() {
    let away = ServerCapacity { online: false, ..takes("s3", 100) };
    assert_eq!(
        refusal(&app("128"), &[older("s1", 200), older("s2", 100), away]),
        "no server labelled `prod` has 512 MB free (the most free is 200 MB), which is what an app needs on an agent \
         from before memory settings"
    );
}

#[test]
fn a_refusal_names_both_amounts_where_some_agents_are_older() {
    let servers = [takes("s1", 700), older("s2", 300), takes("s3", 600), older("s4", 200)];
    assert_eq!(
        refusal(&app("2048"), &servers),
        "no server labelled `prod` has 2048 MB free (the most free is 700 MB), and none whose agent is from before \
         memory settings has the 512 MB it needs there (the most free is 300 MB)"
    );
    assert!(!matches!(place(&app("2048"), &servers), Err(NoPlacement::NotEnoughMemory { .. })));
}

#[test]
fn an_app_that_runs_needs_what_it_has_where_the_agent_takes_figures() {
    let needs = |environment, memory_mb| {
        let need = Need::running_with(environment, memory_mb);
        (need.memory_on(&takes("s1", 0)), need.memory_on(&older("s2", 0)))
    };
    assert_eq!(needs(EnvTarget::Production, 128), (128, 512));
    assert_eq!(needs(EnvTarget::Production, 2048), (2048, 512));
    assert_eq!(needs(EnvTarget::Preview, 2048), (2048, 256));
}

#[test]
fn an_app_moved_to_even_out_the_load_never_gets_less_than_it_has() {
    let never_less = |environment, memory_mb| {
        let need = Need::running_with(environment, memory_mb);
        (need.never_less(true), need.never_less(false))
    };
    assert_eq!(never_less(EnvTarget::Production, 128), (Some(128), Some(512)));
    assert_eq!(never_less(EnvTarget::Production, 512), (Some(512), Some(512)));
    assert_eq!(never_less(EnvTarget::Production, 513), (Some(513), None));
    assert_eq!(never_less(EnvTarget::Preview, 256), (Some(256), Some(256)));
    assert_eq!(never_less(EnvTarget::Preview, 512), (Some(512), None));
}
