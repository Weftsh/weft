use std::collections::BTreeMap;

use proptest::prelude::*;
use weft_domain::ConfigKind;

use super::*;

fn spec(services: &[(&str, ServiceKind)]) -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services = services
        .iter()
        .map(|(name, kind)| Service { name: (*name).to_owned(), command: format!("run {name}"), kind: *kind })
        .collect();
    spec
}

fn running(ids: &[&str]) -> Vec<(String, ProcessStatus)> {
    ids.iter().map(|id| ((*id).to_owned(), ProcessStatus::Running)).collect()
}

#[test]
fn wants_every_service_of_every_routed_revision_once() {
    let app = spec(&[("web", ServiceKind::Web), ("worker", ServiceKind::Worker)]);
    let site = spec(&[]);
    let wanted = wanted_processes(
        [
            ("prj_1", "rev_2", &app),
            ("prj_1", "rev_2", &app),
            ("prj_2", "rev_9", &site),
            ("prj_1", "rev_1", &app),
        ],
        |_, _| 1,
    );
    let ids: Vec<&str> = wanted.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, ["prj_1.rev_1.web", "prj_1.rev_1.worker", "prj_1.rev_2.web", "prj_1.rev_2.worker"]);
    assert!(wanted[0].is_web() && !wanted[1].is_web());
}

#[test]
fn runs_as_many_replicas_of_the_web_service_as_asked_and_one_of_every_worker() {
    let app = spec(&[("web", ServiceKind::Web), ("worker", ServiceKind::Worker)]);
    let wanted = wanted_processes([("prj_1", "rev_2", &app)], |_, _| 3);
    let ids: Vec<&str> = wanted.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, ["prj_1.rev_2.web", "prj_1.rev_2.web-2", "prj_1.rev_2.web-3", "prj_1.rev_2.worker"]);
    let none = wanted_processes([("prj_1", "rev_2", &app)], |_, _| 0);
    assert_eq!(none.len(), 2, "a routed app always runs one replica");
}

#[test]
fn starts_what_is_missing_or_exited_and_stops_what_nothing_routes_to() {
    let app = spec(&[("web", ServiceKind::Web)]);
    let wanted = wanted_processes([("prj_1", "rev_2", &app), ("prj_2", "rev_5", &app)], |_, _| 1);
    let mut actual = running(&["prj_1.rev_1.web", "prj_2.rev_5.web"]);
    actual.push((
        "prj_3.rev_7.web".to_owned(),
        ProcessStatus::Exited { code: Some(1), output_tail: "x".into() },
    ));
    let plan = plan_processes(&wanted, &actual);
    assert_eq!(plan.start, ["prj_1.rev_2.web"]);
    assert_eq!(plan.stop, ["prj_1.rev_1.web", "prj_3.rev_7.web"]);

    let crashed = vec![(
        "prj_1.rev_2.web".to_owned(),
        ProcessStatus::Exited { code: None, output_tail: String::new() },
    )];
    assert_eq!(plan_processes(&wanted, &crashed).start, ["prj_1.rev_2.web", "prj_2.rev_5.web"]);
}

#[test]
fn changes_nothing_when_the_server_already_runs_what_is_wanted() {
    let app = spec(&[("web", ServiceKind::Web)]);
    let wanted = wanted_processes([("prj_1", "rev_2", &app)], |_, _| 1);
    assert_eq!(plan_processes(&wanted, &running(&["prj_1.rev_2.web"])), ProcessPlan::default());
}

#[test]
fn restarts_at_once_then_backs_off_to_five_minutes() {
    let delays: Vec<u64> = (1..=8).map(|n| restart_delay(n).as_secs()).collect();
    assert_eq!(delays, [0, 10, 20, 40, 80, 160, 300, 300]);
    assert_eq!(restart_delay(u32::MAX).as_secs(), 300);
}

proptest! {
    /// Carrying out the plan leaves the server running exactly what is wanted, whatever it ran before.
    #[test]
    fn carrying_out_the_plan_runs_exactly_what_is_wanted(
        routed in proptest::collection::vec((0u8..3, 0u8..4, any::<bool>()), 0..6),
        before in proptest::collection::btree_map("prj_[0-2]\\.rev_[0-3]\\.(web|worker)", any::<bool>(), 0..8),
    ) {
        let specs: Vec<(String, String, DeploySpec)> = routed
            .iter()
            .map(|(p, r, worker)| {
                let mut services = vec![("web", ServiceKind::Web)];
                if *worker {
                    services.push(("worker", ServiceKind::Worker));
                }
                (format!("prj_{p}"), format!("rev_{r}"), spec(&services))
            })
            .collect();
        let wanted = wanted_processes(specs.iter().map(|(p, r, s)| (p.as_str(), r.as_str(), s)), |_, _| 1);
        let actual: Vec<(String, ProcessStatus)> = before
            .iter()
            .map(|(id, up)| {
                let status = if *up {
                    ProcessStatus::Running
                } else {
                    ProcessStatus::Exited { code: Some(1), output_tail: String::new() }
                };
                (id.clone(), status)
            })
            .collect();
        let plan = plan_processes(&wanted, &actual);
        let mut after: BTreeMap<String, ProcessStatus> = actual.into_iter().collect();
        for id in &plan.stop {
            after.remove(id);
        }
        for id in &plan.start {
            after.insert(id.clone(), ProcessStatus::Running);
        }
        let wanted_ids: Vec<&String> = wanted.iter().map(|w| &w.id).collect();
        prop_assert_eq!(after.keys().collect::<Vec<_>>(), wanted_ids);
        prop_assert!(after.values().all(|s| *s == ProcessStatus::Running));
        // Nothing already running and wanted is restarted.
        prop_assert!(plan.start.iter().all(|id| before.get(id) != Some(&true)));
    }
}
