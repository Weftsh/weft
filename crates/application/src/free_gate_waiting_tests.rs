//! Several of a team's deploys wait as a server asks for work: the team's plan is asked for once, and each of them is
//! answered as if it had waited alone.

use weft_domain::{BranchApp, NeedsPlan};

use super::*;
use crate::builds::BuildError;

const GOES_ON: (RevisionStatus, Option<String>) = (RevisionStatus::Building, None);

impl Team {
    /// Two pushes to shop, a preview of it, and blog, each accepted as the plan stood then, in that order.
    fn four_wait(&self) -> [(Project, RevisionId); 4] {
        let (shop, blog) = (self.world.project("prj_1", "shop"), self.world.project("prj_2", "blog"));
        [(&shop, "main"), (&shop, "main"), (&shop, "feature/login"), (&blog, "main")]
            .map(|(project, branch)| (project.clone(), self.deploys(project, branch)))
    }

    fn pays(&self) {
        self.world.checkout().unwrap();
        self.world.pay();
    }

    fn stand(&self, of: &[(Project, RevisionId)]) -> Vec<(RevisionStatus, Option<String>)> {
        of.iter().map(|(project, id)| self.status(project, id)).collect()
    }

    /// What the gate says of `apps` asked together, which is what it says of each asked alone.
    fn held(&self, apps: &[(&str, &str)]) -> Vec<(String, NeedsPlan)> {
        let of = |(project, branch): &(&str, &str)| BranchApp {
            project: ProjectId::parse(project).unwrap(),
            branch: (*branch).to_owned(),
        };
        let (plan, apps) = (self.world.plan(), apps.iter().map(of).collect::<Vec<_>>());
        let together = block_on(plan.held_among(&self.world.team, &apps)).unwrap().into_iter();
        let together: Vec<_> = together.map(|(app, why)| (app, why.expect("every row reads"))).collect();
        let alone = apps.iter().filter_map(|app| Some((app.clone(), block_on(plan.held(app)).unwrap()?)));
        assert_eq!(together, alone.collect::<Vec<_>>());
        together.into_iter().map(|(app, why)| (format!("{} {}", app.project, app.branch), why)).collect()
    }
}

const APPS: [(&str, &str); 3] = [("prj_1", "main"), ("prj_1", "feature/login"), ("prj_2", "main")];

#[test]
fn with_a_plan_that_is_on_or_past_due_all_that_wait_go_on() {
    for status in ["active", "past_due"] {
        let team = Team::new();
        team.pays();
        let four = team.four_wait();
        team.reports(&team.taken(), BuildEnd::Ready);
        team.world.stripe_moves(status);
        assert_eq!(team.asks("srv_a").ended, Ended::default(), "{status}");
        assert_eq!(team.stand(&four), [LIVE, GOES_ON, GOES_ON, GOES_ON], "{status}");
        assert_eq!(team.held(&APPS), [], "{status}");
    }
}

#[test]
fn with_no_plan_and_nothing_live_all_that_wait_go_on() {
    let team = Team::new();
    let four = team.four_wait();
    assert_eq!(team.asks("srv_a").ended, Ended::default());
    assert_eq!(team.stand(&four), [GOES_ON, GOES_ON, GOES_ON, GOES_ON]);
    assert_eq!(team.held(&APPS), []);
}

#[test]
fn with_no_plan_and_one_app_live_only_its_deploys_go_on() {
    let team = Team::new();
    let four = team.four_wait();
    team.reports(&team.taken(), BuildEnd::Ready);
    assert_eq!(team.asks("srv_a").ended.0.len(), 2);
    assert_eq!(team.stand(&four), [LIVE, GOES_ON, wants_a_card(), wants_a_card()]);
    let why = NeedsPlan::FirstAppLive;
    assert_eq!(team.held(&APPS), [("prj_1 feature/login".to_owned(), why), ("prj_2 main".to_owned(), why)]);
}

#[test]
fn with_a_plan_that_lapsed_only_deploys_of_live_apps_go_on() {
    let team = Team::new();
    team.pays();
    let four = team.four_wait();
    team.reports(&team.taken(), BuildEnd::Ready);
    team.world.stripe_moves("canceled");
    assert_eq!(team.asks("srv_a").ended.0.len(), 2);
    let lapsed = (RevisionStatus::Failed, Some(NeedsPlan::Lapsed.to_string()));
    assert_eq!(team.stand(&four), [LIVE, GOES_ON, lapsed.clone(), lapsed]);
    let why = NeedsPlan::Lapsed;
    assert_eq!(team.held(&APPS), [("prj_1 feature/login".to_owned(), why), ("prj_2 main".to_owned(), why)]);
}

/// Blog is deleted after the server's claim has read the team's projects: nothing more comes of its deploy, and nobody is
/// told that it waits for a card.
#[test]
fn a_deploy_whose_project_was_deleted_meanwhile_is_not_held_back() {
    let team = Team::new();
    let four = team.four_wait();
    team.reports(&team.taken(), BuildEnd::Ready);
    let (before, server) = (team.projects(), ServerId::parse("srv_a").unwrap());
    team.world.projects.forget_project(&team.world.team, &four[3].0.name).expect("it was there");
    assert_eq!(team.held(&APPS), [("prj_1 feature/login".to_owned(), NeedsPlan::FirstAppLive)]);
    let claim = block_on(team.builds().claim_for(&server, &team.world.team, true, &before, true)).unwrap();
    assert_eq!(claim.ended.0.len(), 1);
    assert_eq!(team.stand(&four), [LIVE, GOES_ON, wants_a_card(), GOES_ON]);
    assert_eq!(team.world.logged(), ["held back a deploy of feature/login of shop"]);
}

#[test]
fn while_the_plan_cannot_be_read_no_deploy_is_handed_out_or_ended() {
    let team = Team::new();
    let four = team.four_wait();
    let server = ServerId::parse("srv_a").unwrap();
    team.world.store.fail(&team.world.team, true);
    let asked = block_on(team.builds().claim_for(&server, &team.world.team, true, &team.projects(), true));
    assert!(matches!(&asked, Err(failed) if matches!(failed.error, BuildError::Deploy(_))), "{asked:?}");
    assert_eq!(team.stand(&four), [GOES_ON, GOES_ON, GOES_ON, GOES_ON]);
    team.world.store.fail(&team.world.team, false);
    assert_eq!(team.taken().1.kind.revision(), &four[0].1);
}

/// A server asks every few seconds, mostly for nothing: the plan is read for deploys alone, so here it may be unreadable.
#[test]
fn a_claim_with_no_deploy_waiting_reads_no_plan() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    let commit = Some("abc1230000000000000000000000000000000000".to_owned());
    let id = block_on(team.builds().deploy(&shop, "main", commit)).unwrap().0.id;
    let taken = team.taken();
    team.reports(&taken, BuildEnd::Ready);
    team.world.store.fail(&team.world.team, true);
    assert_eq!(team.asks(taken.0), Claim::default(), "nothing waits");
    let on = ServerId::parse(taken.0).unwrap();
    block_on(team.builds().rebuild(&team.projects(), &shop, &id, &on, "folder", false))
        .unwrap()
        .expect("a rebuild is queued");
    assert_eq!(team.asks(taken.0).job.map(|job| job.kind.name()), Some("rebuild"));
}
