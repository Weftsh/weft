//! The team of a deploy that waits for memory (decision 0257): due when its app has less set aside than its project says
//! now, on a server whose agent takes figures, and a deploy of it waits. Neither alone is a reason.

use weft_domain::{JobId, JobKind, Lease, MemoryFigure, MemoryFigures, RevisionId};

use super::*;

/// `shop`'s production has `aside_mb` set aside on srv_1, whose agent takes figures, and its project says `figure`.
fn has(r: &mut Read, aside_mb: u64, figure: &str) {
    r.fleet[0].takes_memory = true;
    r.placements[0].memory_mb = aside_mb;
    let production = MemoryFigure::parse(figure).unwrap();
    r.projects[0].memory = MemoryFigures { production, ..Default::default() };
}

fn deploy(project: &str, environment: EnvTarget) -> JobKind {
    JobKind::Build {
        project: ProjectId::parse(project).unwrap(),
        revision: RevisionId::parse("rev_1").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        branch: "main".to_owned(),
        environment,
        commit: None,
        root: None,
        pushed: false,
        again: None,
        ahead: false,
    }
}

fn waits(r: &mut Read, kind: JobKind) {
    r.waiting =
        vec![Job { id: JobId::parse("job_1").unwrap(), kind, lease: Lease::new(1, 10), created_at: NOW }];
}

/// `shop` has less than its project says, and a deploy of it waits.
fn short_and_waiting(r: &mut Read) {
    has(r, 512, "2048");
    waits(r, deploy("shop", EnvTarget::Production));
}

#[test]
fn an_app_with_less_than_its_project_says_and_a_deploy_that_waits() {
    due_alone(short_and_waiting, |r| has(r, 512, "2048"));
    due_alone(short_and_waiting, |r| waits(r, deploy("shop", EnvTarget::Production)));
}

#[test]
fn an_app_that_goes_back_to_the_default_needs_more_and_one_with_enough_does_not() {
    let waiting = |aside_mb, figure| {
        move |r: &mut Read| {
            short_and_waiting(r);
            has(r, aside_mb, figure);
        }
    };
    due_alone(waiting(128, "default"), waiting(512, "default"));
    due_alone(waiting(2_047, "2048"), waiting(2_048, "2048"));
    due_alone(waiting(512, "2048"), waiting(2_048, "512"));
}

#[test]
fn an_agent_that_takes_no_figures_is_no_reason() {
    due_alone(short_and_waiting, |r| (short_and_waiting(r), r.fleet[0].takes_memory = false).0);
    // Nor is another server's agent that does.
    due_alone(short_and_waiting, |r| (short_and_waiting(r), r.placements[0].server = server("srv_2")).0);
}

#[test]
fn only_a_deploy_of_that_app_is_a_reason() {
    let another = |kind: fn() -> JobKind| move |r: &mut Read| (short_and_waiting(r), waits(r, kind())).0;
    due_alone(short_and_waiting, another(|| deploy("docs", EnvTarget::Production)));
    due_alone(short_and_waiting, another(|| deploy("shop", EnvTarget::Preview)));
    // The same build made ahead on another server takes no memory where the app runs.
    due_alone(short_and_waiting, another(|| deploy("shop", EnvTarget::Production).ahead().unwrap()));
}

#[test]
fn it_needs_no_move_no_drain_and_no_spread() {
    let alone = |r: &mut Read| (short_and_waiting(r), r.moves.clear()).0;
    due_alone(alone, |r| r.moves.clear());
}
